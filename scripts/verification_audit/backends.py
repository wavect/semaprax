"""Opt-in comparison of one checked entry point across three local backends."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import check  # noqa: E402
from check import regression, require, review  # noqa: E402

RUNNER = HERE.parents[1] / "proofs/rattle-list/wasm_runner.mjs"
TEXT_RUNNER = HERE / "wasm_text_runner.mjs"
LANES = ("interpreter", "native", "wasm")
ENTRY = "app.main"


def scalar(value):
    require(
        type(value) is str
        and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", value)
        and -(2**63) <= int(value) < 2**63,
        "invalid i64",
    )
    return {"returned": value}


def contract(code):
    require(type(code) is int and code in (1, 2), "unsupported status")
    return {"failure": "requires" if code == 1 else "ensures"}


def interpreted(detail):
    if detail.get("kind") == "returned":
        require(
            set(detail) == {"kind", "type", "value"} and detail["type"] == "i64",
            "invalid interpreter result",
        )
        return scalar(detail["value"])
    code = detail["status"]["code"]
    status = contract(code)
    expected = {
        **regression.POST,
        "status": {**regression.POST["status"], "code": code},
    }
    require(review.encode(detail) == review.encode(expected), "unsupported failure")
    return status


def native(rc, out, err):
    if rc == 0:
        require(not err and out.endswith(b"\n"), "invalid native result")
        return scalar(out[:-1].decode("ascii"))
    match = re.match(
        rb"SEMAPRAX contract failure\n  contract: (requires|ensures) ", err
    )
    require(rc == 70 and not out and match, "unknown native failure")
    return {"failure": match[1].decode("ascii")}


def wasm(rc, out, err):
    require(rc == 0 and not err and out.endswith(b"\n"), "Wasm runner failed")
    row = check.parse_json(out.decode("utf8"))
    require(type(row) is dict, "malformed Wasm result")
    meta = {"memory_bytes", "depth_flag_exported", "status"}
    require(
        type(row["depth_flag_exported"]) is bool
        and (
            row["memory_bytes"] is None
            or type(row["memory_bytes"]) is int
            and row["memory_bytes"] >= 0
        ),
        "invalid Wasm metadata",
    )
    if row["status"] == "returned":
        require(
            set(row) == meta | {"values", "elapsed_ns"}
            and type(row["values"]) is list
            and len(row["values"]) == 1
            and type(row["elapsed_ns"]) is list
            and len(row["elapsed_ns"]) == 1
            and type(row["elapsed_ns"][0]) is int
            and row["elapsed_ns"][0] >= 0,
            "invalid Wasm return",
        )
        return scalar(row["values"][0])
    require(
        set(row) == meta | {"code", "message"}
        and row["status"] == "contract_fail"
        and row["message"] == f"spx_contract_fail {row['code']}",
        "unknown Wasm failure",
    )
    return contract(row["code"])


def decision(lanes):
    if set(lanes) != set(LANES) or any(
        row["status"] != "observed" for row in lanes.values()
    ):
        return "incomplete"
    outcomes = [lanes[key]["outcome"] for key in LANES]
    if not outcomes[0] == outcomes[1] == outcomes[2]:
        return "disagreement"
    return "agreed_failure" if "failure" in outcomes[0] else "agreed_return"


def execute(lane, compiler, host, work):
    return _execute(lane, compiler, host, work, classify=False)


def execute_sample(lane, compiler, host, work, *, text_runtime=False):
    """Build and execute one trusted probe, classifying non-observations.

    Callers bind and recheck source and tool identities as in audit(). Artifact
    drift raises ValueError rather than releasing an observation.
    """
    require(lane in ("native", "wasm"), "unsupported backend lane")
    compiler, host, work = Path(compiler), Path(host), Path(work)
    if not all(p.is_file() and os.access(p, os.X_OK) for p in (compiler, host)):
        return {"status": "tool_unavailable"}
    if lane == "wasm" and not (TEXT_RUNNER if text_runtime else RUNNER).is_file():
        return {"status": "tool_unavailable"}
    return _execute(
        lane, compiler, host, work, classify=True, text_runtime=text_runtime
    )


def _execute(lane, compiler, host, work, *, classify, text_runtime=False):
    artifact = work / ("app" if lane == "native" else "pkg/app.wasm")
    env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"}
    if lane == "native":
        # The production driver resolves clang by name. Keep the lookup
        # directory private, with only the caller's selected clang in it.
        (work / "bin").mkdir()
        (work / "bin/clang").symlink_to(host)
        env["PATH"] = str(work / "bin") + os.pathsep + env["PATH"]
    try:
        code, stdout, stderr = check.run_command(
            [
                compiler,
                "build",
                "probe.spx",
                "--target",
                lane,
                "-o",
                "app" if lane == "native" else "pkg",
            ],
            work,
            env=env,
        )
    except subprocess.TimeoutExpired:
        if not classify:
            raise
        return {"status": "timeout"}
    except ValueError as error:
        if not classify:
            raise
        return {
            "status": "timeout" if str(error) == "compiler timeout" else "malformed"
        }
    except OSError:
        if not classify:
            raise
        return {"status": "tool_unavailable"}
    if code != 0:
        return {
            "status": "build_refused",
            "stage": "build",
            "tool": "compiler_and_clang" if lane == "native" else "compiler",
            "hint": (
                "Check the selected --compiler and --clang with the platform SDK. "
                "On macOS try --clang /usr/bin/clang explicitly."
                if lane == "native"
                else "Check Core Wasm support in the selected --compiler. Node runs only after a successful build."
            ),
            "exit": code,
            "stdout": review.digest(stdout),
            "stderr": review.digest(stderr),
        }
    require(
        artifact.is_file()
        and not artifact.is_symlink()
        and artifact.resolve().is_relative_to(work)
        and 0 < artifact.stat().st_size <= 64 << 20,
        "invalid build artifact",
    )
    before = regression.file_digest(artifact)
    args = (
        [artifact]
        if lane == "native"
        else [host, "--disable-wasm-trap-handler", RUNNER, artifact, "1"]
    )
    binding = {"artifact": before}
    if lane == "wasm" and text_runtime:
        runtime = artifact.with_name("semaprax.js")
        require(
            runtime.is_file()
            and not runtime.is_symlink()
            and runtime.resolve().is_relative_to(work.resolve())
            and 0 < runtime.stat().st_size <= 1 << 20,
            "invalid Web runtime",
        )
        loader = review.read(runtime, 1 << 20)
        marker = f'const SPX_WASM_SHA256 = "{before[7:]}";'.encode()
        require(loader.count(marker) == 1, "Web runtime module mismatch")
        binding["runtime"] = review.digest(loader)
        args = [
            host,
            "--disable-wasm-trap-handler",
            "--permission",
            *[f"--allow-fs-read={path}" for path in (TEXT_RUNNER, artifact, runtime)],
            TEXT_RUNNER,
            artifact,
            before,
            runtime,
            binding["runtime"],
        ]
    try:
        try:
            rc, out, err = check.run_command(args, work, regression.LIMIT)
        except subprocess.TimeoutExpired:
            if not classify:
                raise
            return {"status": "timeout", **binding}
        except ValueError as error:
            if not classify:
                raise
            return {
                "status": "timeout"
                if str(error) == "compiler timeout"
                else "malformed",
                **binding,
            }
        except OSError:
            if not classify:
                raise
            return {"status": "process_failure", **binding}
        try:
            outcome = (native if lane == "native" else wasm)(rc, out, err)
        except (ValueError, KeyError, TypeError, UnicodeError, RecursionError):
            if not classify:
                raise
            if lane == "wasm" and rc == 0 and not err:
                try:
                    row = check.parse_json(out.decode("utf8"))
                    if type(row) is dict and row.get("status") == "unadmitted_imports":
                        return {"status": "unadmitted_imports", **binding}
                    if type(row) is dict and row.get("status") == "call_depth_exceeded":
                        return {"status": "call_depth_exceeded", **binding}
                    if type(row) is dict and row.get("status") == "trap":
                        return {"status": "trap", **binding}
                except (ValueError, TypeError, UnicodeError, RecursionError):
                    pass
            return {
                "status": "process_failure" if rc != 0 else "malformed",
                **binding,
            }
        return {"status": "observed", **binding, "outcome": outcome}
    finally:
        if "runtime" in binding:
            require(
                runtime.is_file()
                and not runtime.is_symlink()
                and runtime.resolve().is_relative_to(work.resolve())
                and review.read(runtime, 1 << 20) == loader,
                "Web runtime drift",
            )
        require(
            artifact.is_file()
            and not artifact.is_symlink()
            and artifact.resolve().is_relative_to(work.resolve())
            and before == regression.file_digest(artifact),
            "artifact drift",
        )


def audit(compiler, source_path, scratch, clang, node):
    require(
        all(p.is_absolute() for p in (compiler, source_path, scratch, clang, node))
        and scratch.is_dir()
        and os.pathsep not in str(scratch.resolve()),
        "invalid paths",
    )
    source = review.read(source_path, review.MAX_SOURCE)
    paths = {
        "compiler": compiler,
        "runner": RUNNER,
        "audit": Path(__file__).resolve(),
        **{
            m.__name__: Path(m.__file__).resolve()
            for m in (
                check,
                review,
                regression,
                check.policy,
                check.impact,
                check.run_impacted,
            )
        },
    }
    hosts = {"native": clang, "wasm": node}
    paths.update(
        {
            lane: path
            for lane, path in hosts.items()
            if path.is_file() and os.access(path, os.X_OK)
        }
    )
    tools = {name: regression.file_digest(p) for name, p in paths.items()}
    with tempfile.TemporaryDirectory(dir=scratch.resolve()) as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(source)

        def unchanged():
            require(
                review.read(source_path, review.MAX_SOURCE) == source
                and review.read(probe, review.MAX_SOURCE) == source
                and all(
                    regression.file_digest(p) == tools[k] for k, p in paths.items()
                ),
                "source or tool drift",
            )

        accepted = check.check_output(
            *check.run_command([compiler, "check", "probe.spx", "--json"], work), source
        )
        require(accepted["status"] == "accepted", "compiler refused source")
        rc, data, err = check.run_command(
            [compiler, "graph", "probe.spx"], work, review.MAX_GRAPH
        )
        require(rc == 0 and not err, "graph refused")
        revision = accepted["revision"]
        inv, nodes = check.inventory(data, source, tools["compiler"], revision)
        unchanged()
        lanes = {lane: {"status": "unsupported"} for lane in LANES}
        if (
            inv["status"] == "complete"
            and check.run_impacted.eligible(nodes, ENTRY) is None
            and nodes[ENTRY]["name"] == "main"
            and nodes[ENTRY]["return_type_id"] == "i64"
            and check.parse_json(data.decode())["schema"]
            in ("semaprax.graph.v10", "semaprax.graph.v15")
        ):
            evidence = review.review(data, source, tools["compiler"], ENTRY)
            require(
                evidence["revision"] == revision and evidence["graph"] == inv["graph"],
                "graph drift",
            )
            for lane in LANES:
                unchanged()
                try:
                    if lane == "interpreter":
                        result = check.evaluate(
                            compiler, work, source, revision, nodes[ENTRY]
                        )
                        lanes[lane] = {
                            "status": "observed",
                            "receipt": result["interpreter"],
                            "outcome": interpreted(result["detail"]),
                        }
                    elif lane not in tools:
                        lanes[lane] = {"status": "unavailable"}
                    else:
                        lanes[lane] = execute(lane, compiler, hosts[lane], work)
                except (
                    ValueError,
                    KeyError,
                    TypeError,
                    OSError,
                    subprocess.TimeoutExpired,
                    RecursionError,
                ):
                    lanes[lane] = {"status": "invalid_or_failed"}
                unchanged()
        unchanged()
    return {
        "schema": "semaprax.concrete-backends.v1",
        "authority": "none",
        "source": review.digest(source),
        "graph": review.digest(data),
        "revision": revision,
        "tools": tools,
        "entry": ENTRY,
        "lanes": lanes,
        "decision": decision(lanes),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    try:
        report = audit(args.compiler, args.source, args.scratch, args.clang, args.node)
        sys.stdout.buffer.write(review.encode(report))
        return int(
            report["decision"] == "disagreement"
            or args.strict
            and report["decision"] != "agreed_return"
        )
    except (
        ValueError,
        OSError,
        TypeError,
        KeyError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"backend audit refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
