#!/usr/bin/env python3
"""Run the narrow future admission gate for a matched checked-u32 route.

This is not a LAW-16 task result. It records whether one pinned SEMAPRAX
image checks all sources, computes both boundary successors and reports
checked addition overflow on the fixed maximum-plus-one source. Each task
still needs its own equal-spec, proof and runtime controls.
"""
import argparse
import hashlib
import json
import math
import pathlib
import re
import subprocess
import time

SCHEMA = "semaprax.bend2-law-benchmark.checked-u32-admission.v2"
ROOT = pathlib.Path(__file__).parent
SUCCESS = ROOT / "fixtures" / "semaprax-checked-u32-success-v1.spx"
OVERFLOW = ROOT / "fixtures" / "semaprax-checked-u32-overflow-v1.spx"


BOUNDARY = ROOT / "fixtures" / "semaprax-checked-u32-boundary-v2.spx"
PROBES = {
    "success": (SUCCESS, "348dbde02c2f1956f982700ee0af57af577800800d2157230de1f4556f840a38"),
    "boundary": (BOUNDARY, "4425fc6dbe957712ee578c5dcee6a8f0fb3dd8d7962c5d67302c0158b238396d"),
    "overflow": (OVERFLOW, "513e6e823f2a3f41dfd531a5f22741978a00ce35a483c8c1e8bf46104f83d427"),
}


def sha256(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_reference(path, root=None):
    data = path.read_bytes()
    return {
        "path": str(path.relative_to(root)) if root else str(path.resolve()),
        "bytes": len(data),
        "sha256": sha256(data),
    }


def command(value, label):
    try:
        row = json.loads(value)
    except json.JSONDecodeError as error:
        raise ValueError(f"{label} must be a JSON command array: {error}") from error
    if not isinstance(row, list) or not row or any(not isinstance(part, str) or not part for part in row):
        raise ValueError(f"{label} must be a nonempty JSON array of nonempty strings")
    if "{source}" not in row:
        raise ValueError(f"{label} must include the exact {{source}} placeholder")
    return row


def template(executable, mode, supplied):
    expected = [str(executable), mode, "{source}", "--json"]
    if supplied is not None and command(supplied, mode) != expected:
        raise ValueError(f"expected exactly {json.dumps(expected)}")
    return expected


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def digest(kind, data):
    domain = f"semaprax.interpret.{kind}.v1\0".encode()
    return sha256(domain + len(data).to_bytes(8, "little") + data)


def verified(source, stdout):
    revision = json.loads(stdout)["revision"]
    if not isinstance(revision, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", revision):
        return None
    expected = {"status": "verified", "path": str(source.resolve()), "revision": revision}
    return revision if stdout == encode(expected) + b"\n" else None


def executed(name, source, revision, stdout):
    # Reconstruct the complete canonical envelope. Extra rows, duplicate keys,
    # non-integral codes and contradictions in the status or fuel all fail.
    steps = json.loads(stdout)["payload"]["fuel"]["steps_used"]
    budget = 160_000_000
    if type(steps) is not int or not 0 < steps <= budget:
        return False
    if name == "overflow":
        outcome = {"kind": "failed", "status": {
            "schema": "semaprax.status.v1", "domain_id": "semaprax.arithmetic.v1",
            "code": 1, "class": "arithmetic", "retryable": False,
        }}
    else:
        value = {"success": "0", "boundary": "4294967295"}[name]
        outcome = {"kind": "returned", "type": "i64", "value": value}
    schema = "semaprax.interpret.v1"
    payload = {
        "schema": schema,
        "source": {"path": str(source.resolve()), "revision": revision,
                   "sha256": digest("source", source.read_bytes())},
        "function": {"stable_id": f"law16.checked_u32_{name}.main", "name": "main"},
        "arguments": [],
        "limits": {"max_bytes": 65536, "max_steps": budget},
        "fuel": {"steps_used": steps, "budget": budget, "exhausted": False},
        "outcome": outcome,
        "nonclaims": ["no_jit_aot_or_cranelift", "no_incremental_persistence",
                      "no_hot_reload", "no_debugger_mapping", "no_target_execution",
                      "read_only_evaluation_only"],
    }
    raw = encode(payload)
    expected = {"schema": schema, "digest": digest("payload", raw),
                "bytes": len(raw), "payload": payload}
    return stdout == encode(expected) + b"\n"


def git_head(root):
    return subprocess.check_output(
        ["git", "-C", str(root), "rev-parse", "HEAD"], text=True, stderr=subprocess.DEVNULL
    ).strip()


def invoke(template, source, raw_root, label, timeout):
    argv = [*template[:2], str(source.resolve()), template[3]]
    started = time.monotonic_ns()
    try:
        process = subprocess.run(argv, capture_output=True, timeout=timeout)
        exit_code, timed_out = process.returncode, False
        stdout, stderr = process.stdout, process.stderr
    except OSError:
        exit_code, timed_out, stdout, stderr = None, False, b"", b""
    except subprocess.TimeoutExpired as error:
        exit_code, timed_out = None, True
        stdout, stderr = error.stdout or b"", error.stderr or b""
    stdout_path, stderr_path = raw_root / f"{label}.stdout", raw_root / f"{label}.stderr"
    stdout_path.write_bytes(stdout)
    stderr_path.write_bytes(stderr)
    return stdout, stderr, {
        "argv": argv,
        "command_sha256": sha256(json.dumps(argv, separators=(",", ":")).encode()),
        "elapsed_ns": time.monotonic_ns() - started,
        "exit_code": exit_code,
        "timed_out": timed_out,
        "stdout": file_reference(stdout_path, raw_root),
        "stderr": file_reference(stderr_path, raw_root),
    }


def observe(check, run, raw, timeout):
    records, revisions = {}, {}
    for mode, argv in (("check", check), ("run", run)):
        if mode == "run" and len(revisions) != len(PROBES):
            return False, records
        for name, (source, _) in PROBES.items():
            label = f"{mode}-{name}"
            out, err, row = invoke(argv, source, raw, label, timeout)
            records[label] = row
            row["matched"] = False
            if row["timed_out"] or err or row["exit_code"] != int(label == "run-overflow"):
                continue
            try:
                if mode == "check":
                    revision = verified(source, out)
                    if revision:
                        revisions[name] = revision
                        row["matched"] = True
                else:
                    row["matched"] = executed(name, source, revisions[name], out)
            except (ValueError, KeyError, TypeError, RecursionError):
                pass
    return all(row["matched"] for row in records.values()), records


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--semaprax-root", required=True, type=pathlib.Path)
    parser.add_argument("--semaprax-commit", required=True)
    parser.add_argument("--semaprax", required=True, type=pathlib.Path)
    parser.add_argument("--success-command")
    parser.add_argument("--overflow-command")
    parser.add_argument("--raw-artifact-dir", required=True, type=pathlib.Path)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--timeout-seconds", type=float, default=30)
    args = parser.parse_args(argv)
    if args.output.exists() or args.raw_artifact_dir.exists():
        parser.error("--output and --raw-artifact-dir must be new")
    if not args.semaprax.is_file() or not args.semaprax_root.is_dir():
        parser.error("--semaprax must be a file and --semaprax-root must be a directory")
    if not math.isfinite(args.timeout_seconds) or args.timeout_seconds <= 0:
        parser.error("timeout must be finite and positive")
    compiler = args.semaprax.resolve()
    try:
        check = template(compiler, "check", args.success_command)
        run = template(compiler, "run", args.overflow_command)
        observed_commit = git_head(args.semaprax_root)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    if observed_commit != args.semaprax_commit:
        parser.error("--semaprax-root does not have --semaprax-commit checked out")
    executable = file_reference(compiler)
    sources = {name: file_reference(path) for name, (path, _) in PROBES.items()}
    for name, (_, expected) in PROBES.items():
        if sources[name]["sha256"] != "sha256:" + expected:
            parser.error(f"{name} probe bytes changed")
    args.raw_artifact_dir.mkdir(parents=True)
    admitted, records = observe(check, run, args.raw_artifact_dir, args.timeout_seconds)
    if (file_reference(compiler) != executable or git_head(args.semaprax_root) != observed_commit
            or any(file_reference(p) != sources[k] for k, (p, _) in PROBES.items())):
        parser.error("compiler, checkout or probe changed during observation")
    document = {
        "schema": SCHEMA,
        "status": "admitted" if admitted else "not_admitted",
        "numeric_domain": "u32 checked",
        "semaprax": {
            "commit": observed_commit,
            "executable": executable,
        },
        "sources": sources,
        "checks": records,
        "raw_artifact_dir": str(args.raw_artifact_dir.resolve()),
        "nonclaims": [
            "not a task proof or runtime benchmark",
            "not an equal-spec control result",
            "not evidence of SMT or Lean checked-u32 support",
            "not evidence of all-u32 overflow behavior beyond the fixed probe",
        ],
    }
    args.output.write_text(json.dumps(document, indent=2, sort_keys=True) + "\n")
    return 0 if admitted else 1


if __name__ == "__main__":
    raise SystemExit(main())
