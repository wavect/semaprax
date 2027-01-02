#!/usr/bin/env python3
"""Opt-in current-compiler check of the bundled collection application."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import re
import signal
import selectors
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
PROJECT = ROOT / "benchmarks/cross-language-v1/ailang/pipeline/bundled"
LIBRARY = ROOT / "std/list/src/list.spx"
NODE_PROBE = """import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"""


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_digest(path):
    with path.open("rb") as binary:
        return "sha256:" + hashlib.file_digest(binary, "sha256").hexdigest()


def workload(manifest):
    if manifest is None:
        files = {
            str(f.relative_to(PROJECT)): file_digest(f)
            for f in sorted(PROJECT.rglob("*"))
            if f.is_file()
        }
        return PROJECT, "first-party bundled collection pipeline", files, 262668
    if (
        not manifest.is_absolute()
        or manifest.is_symlink()
        or manifest.stat().st_size > 65536
    ):
        raise ValueError("use an absolute, regular workload manifest up to 64 KiB")
    spec = json.loads(manifest.read_bytes())
    if not isinstance(spec, dict) or set(spec) != {"files", "name", "expected"}:
        raise ValueError("expected files, name and expected")
    files, label, expected = spec["files"], spec["name"], spec["expected"]
    if (
        not isinstance(files, dict)
        or not 1 <= len(files) <= 256
        or "semaprax.toml" not in files
    ):
        raise ValueError("pin the manifest and up to 255 additional files")
    if (
        not isinstance(expected, int)
        or isinstance(expected, bool)
        or not -(2**63) <= expected < 2**63
        or not isinstance(label, str)
        or not re.fullmatch(r"[a-zA-Z0-9._-]{1,80}", label)
    ):
        raise ValueError("invalid workload name or expected i64")
    return manifest.resolve().parent, label, files, expected


def stage(root, files, project):
    total = 0
    project.mkdir(mode=0o700)
    for name, pin in files.items():
        path = Path(name)
        if (
            path.is_absolute()
            or ".." in path.parts
            or path.as_posix() != name
            or not path.parts
            or path.parts[0]
            in {"site", "probe.mjs", "invalid.spx", "edit.spx", "stale.spatch"}
        ):
            raise ValueError("unsupported source path")
        source = root / path
        if source.resolve(strict=True) != source or not source.is_file():
            raise ValueError("symlink or non-file input")
        total += source.stat().st_size
        if total > 16777216:
            raise ValueError("source budget exceeded")
        data = source.read_bytes()
        if digest(data) != pin:
            raise ValueError("workload input drift")
        target = project / path
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as out:
            out.write(data)


def run(command, cwd, timeout):
    start = time.monotonic_ns()
    process = subprocess.Popen(
        command,
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        start_new_session=True,
    )
    buffers = [bytearray(), bytearray()]
    limit = 1024 * 1024
    end = time.monotonic() + timeout
    with selectors.DefaultSelector() as streams:
        try:
            for index, stream in enumerate((process.stdout, process.stderr)):
                streams.register(stream, selectors.EVENT_READ, index)
            while streams.get_map():
                remaining = end - time.monotonic()
                if remaining <= 0:
                    raise subprocess.TimeoutExpired(command, timeout)
                for key, _ in streams.select(remaining):
                    chunk = os.read(key.fd, 65536)
                    if not chunk:
                        streams.unregister(key.fileobj)
                        continue
                    target = buffers[key.data]
                    if len(target) + len(chunk) > limit:
                        raise ValueError("command output exceeds bound")
                    target.extend(chunk)
            status = process.wait(timeout=max(0, end - time.monotonic()))
        except subprocess.TimeoutExpired:
            status = "timeout"
        finally:
            if process.returncode is None:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.wait(timeout=5)
            process.stdout.close()
            process.stderr.close()
    out, err = map(bytes, buffers)
    rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    if sys.platform == "darwin":
        rss = (rss + 1023) // 1024
    return (
        {
            "exit": status,
            "stdout_sha256": digest(out),
            "stderr_sha256": digest(err),
            "elapsed_ns": time.monotonic_ns() - start,
            "children_cumulative_peak_kib": rss,
        },
        out,
        err,
    )


def classify(status, output, expected):
    if status == "timeout":
        return "timeout"
    if status < 0:
        return "crash"
    if status > 0:
        return "refusal"
    if output != expected:
        return "wrong_value"
    return "matched"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--revision", required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--node", type=Path)
    p.add_argument("--workload", type=Path)
    p.add_argument(
        "--execute", action="store_true", help="authorize isolated local execution"
    )
    args = p.parse_args()
    if (
        not args.execute
        or len(args.revision) != 40
        or any(c not in "0123456789abcdef" for c in args.revision)
    ):
        raise ValueError("explicit execution authority and full revision required")
    compiler = args.compiler.resolve(strict=True)
    scratch = args.scratch.resolve(strict=True)
    if not scratch.is_dir() or any(scratch.iterdir()):
        raise ValueError("scratch must be an empty directory")
    root, label, inputs, answer = workload(args.workload)
    expected_bytes = f"{answer}\n".encode()
    pins = {"compiler": file_digest(compiler)}
    if args.workload is None:
        pins["library"] = file_digest(LIBRARY)
    rows = []
    with tempfile.TemporaryDirectory(prefix="app-check-", dir=scratch) as name:
        work = Path(name)
        stage(root, inputs, work / "project")
        project = work / "project"

        def measure(label, command, expected=None, timeout=120):
            row, out, err = run(command, project, timeout)
            row["case"] = label
            if label in ("interpreter", "native", "wasm"):
                row["observation"] = classify(row["exit"], out, expected_bytes)
            codes = re.findall(rb"SPX-[A-Z][0-9]{3}", err)
            if codes:
                row["diagnostics"] = sorted(set(code.decode() for code in codes))[:16]
            row["result"] = (
                "passed"
                if expected is not None and expected(row, out, err)
                else "failed"
            )
            rows.append(row)
            return row, out, err

        measure(
            "format",
            [str(compiler), "fmt", "."],
            lambda r, o, e: (
                r["exit"] == 0
                and all(file_digest(project / f) == h for f, h in inputs.items())
            ),
        )
        measure(
            "canonical_roundtrip",
            [str(compiler), "fmt", ".", "--check"],
            lambda r, o, e: r["exit"] == 0,
        )
        measure(
            "interpreter",
            [str(compiler), "run", "."],
            lambda r, o, e: r["exit"] == 0 and o == expected_bytes,
        )
        measure(
            "native",
            [str(compiler), "run", ".", "--native"],
            lambda r, o, e: r["exit"] == 0 and o == expected_bytes,
        )
        if args.node is None:
            rows.append(
                {"case": "wasm", "result": "unmeasured", "reason": "node not supplied"}
            )
        else:
            node = args.node.resolve(strict=True)
            pins["node"] = file_digest(node)
            row, _, err = measure(
                "wasm_build",
                [str(compiler), "build", ".", "--target", "web", "-o", "site"],
                lambda r, o, e: r["exit"] == 0,
            )
            if row["result"] == "passed":
                (project / "probe.mjs").write_text(NODE_PROBE)
                measure(
                    "wasm",
                    [str(node), "probe.mjs"],
                    lambda r, o, e: r["exit"] == 0 and o == expected_bytes,
                )
            else:
                rows.append(
                    {
                        "case": "wasm",
                        "result": "unmeasured",
                        "reason": "build refused or failed",
                    }
                )
        bad = project / "invalid.spx"
        bad.write_text('module invalid; @id("app.main") fn main()->i64 { true }\n')
        measure(
            "invalid_source",
            [str(compiler), "check", str(bad)],
            lambda r, o, e: r["exit"] == 1 and b"SPX-T" in e,
        )
        # Bind the patch to an actual earlier graph revision, then drift the input.
        source = project / "edit.spx"
        source.write_text(
            'module edit; @id("edit.answer") fn answer()->i64 { 1 } @id("app.main") fn main()->i64 { answer() }\n'
        )
        graph_row, wire, _ = measure(
            "edit_graph",
            [str(compiler), "graph", str(source)],
            lambda r, o, e: r["exit"] == 0,
        )
        if graph_row["result"] == "passed":
            revision = json.loads(wire)["revision"]
            patch = project / "stale.spatch"
            patch.write_text(
                f"base {revision}\nrename edit.answer to renamed\nrequire no-new-effects\n"
            )
            source.write_text(source.read_text().replace("{ 1 }", "{ 2 }"))
            changed = source.read_bytes()
            measure(
                "stale_edit",
                [str(compiler), "patch", str(source), str(patch)],
                lambda r, o, e: (
                    r["exit"] == 1
                    and b"SPX-G409" in e
                    and source.read_bytes() == changed
                ),
            )
        else:
            rows.append(
                {
                    "case": "stale_edit",
                    "result": "unmeasured",
                    "reason": "graph unavailable",
                }
            )
        # Harness controls exercise classification only, not the compiler.
        for control, script, expected, deadline in (
            ("control_wrong_value", "print(1)", b"2\n", 5),
            (
                "control_crash",
                "import os,signal;os.kill(os.getpid(),signal.SIGKILL)",
                b"",
                5,
            ),
            ("control_timeout", "import time;time.sleep(10)", b"", 1),
        ):
            row, out, _ = run([sys.executable, "-IB", "-c", script], project, deadline)
            observation = classify(row["exit"], out, expected)
            row.update(
                case=control,
                observation=observation,
                result="passed"
                if observation == control.removeprefix("control_")
                else "failed",
            )
            rows.append(row)
        rows.append(
            {
                "case": "control_unavailable_target",
                "result": "unmeasured",
                "reason": "deliberately unavailable target",
            }
        )
        if any(
            file_digest(project / f) != h or file_digest(root / f) != h
            for f, h in inputs.items()
        ):
            raise ValueError("workload source drift")
    if (
        file_digest(compiler) != pins["compiler"]
        or ("library" in pins and file_digest(LIBRARY) != pins["library"])
        or ("node" in pins and file_digest(node) != pins["node"])
    ):
        raise ValueError("compiler or dependency drift")
    print(
        json.dumps(
            {
                "schema": "semaprax.application-workload.v1",
                "authority": "explicit-local-execution",
                "revision": args.revision,
                "revision_attestation": "caller supplied",
                "workload": label,
                "expected": answer,
                "sources": inputs,
                "tools": pins,
                "cases": rows,
                "memory": "cumulative peak child RSS, not per-command or process tree sum",
            },
            sort_keys=True,
            separators=(",", ":"),
        )
    )

    return int(any(r["result"] == "failed" for r in rows))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"workload check refused: {type(error).__name__}", file=sys.stderr)
        sys.exit(2)
