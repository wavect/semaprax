"""Observe recursive call controls and the interpreter's depth boundary."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import call_backends as controls  # noqa: E402

HERE = Path(__file__).resolve().parent
CASES = {
    "good": {"returned": "0"},
    "reset": {"returned": "0"},
    "bad_base": {"failure": "ensures"},
}


def framed(domain, data):
    return controls.digest(domain + b"\0" + len(data).to_bytes(8, "little") + data)


def interpret_result(raw, code, source, revision, argument):
    controls.require(
        len(raw) <= 1 << 20 and raw.endswith(b"\n"), "invalid interpreter output"
    )
    envelope = json.loads(
        raw,
        object_pairs_hook=controls.unique,
        parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid JSON")),
    )
    _, sep, payload = raw[:-2].partition(b'"payload":')
    controls.require(
        sep
        and envelope["schema"] == "semaprax.interpret.v1"
        and type(envelope["bytes"]) is int
        and envelope["bytes"] == len(payload)
        and envelope["digest"] == framed(b"semaprax.interpret.payload.v1", payload),
        "invalid interpreter envelope",
    )
    body = envelope["payload"]
    controls.require(
        body["source"]["revision"] == revision
        and body["source"]["sha256"] == framed(b"semaprax.interpret.source.v1", source)
        and body["function"] == {"stable_id": "lib.down", "name": "down"}
        and body["arguments"]
        == [{"index": 0, "name": "x", "type": "i64", "value": str(argument)}],
        "interpreter binding drift",
    )
    expected = (
        {"kind": "returned", "type": "i64", "value": "0"}
        if argument == 3
        else {"kind": "call_depth_exceeded"}
    )
    controls.require(
        code == (0 if argument == 3 else 1) and body["outcome"] == expected,
        "unexpected interpreter depth outcome",
    )
    return {
        "argument": str(argument),
        "outcome": expected,
        "receipt": controls.digest(raw),
    }


def run(compiler, scratch, clang, node):
    controls.require(
        all(p.is_absolute() for p in (compiler, scratch, clang, node))
        and scratch.is_dir(),
        "absolute paths and scratch directory required",
    )
    driver_bytes = Path(__file__).read_bytes()
    helper_bytes = Path(controls.__file__).read_bytes()
    audit_bytes = controls.AUDIT.read_bytes()
    audit_digest = controls.digest(audit_bytes)
    identities = {
        name: controls.digest(path.read_bytes())
        for name, path in {"compiler": compiler, "native": clang, "wasm": node}.items()
    }
    sources = {
        case: (HERE / "recursion" / (case + ".spx")).read_bytes() for case in CASES
    }
    controls.require(
        all(0 < len(s) <= 1 << 20 for s in sources.values()), "invalid fixture"
    )
    results = {}
    for case, expected in CASES.items():
        path = HERE / "recursion" / (case + ".spx")
        command = [
            sys.executable,
            str(controls.AUDIT),
            "--compiler",
            str(compiler),
            "--source",
            str(path),
            "--scratch",
            str(scratch),
            "--clang",
            str(clang),
            "--node",
            str(node),
        ]
        result = subprocess.run(
            command,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=600,
            check=False,
        )
        controls.require(
            result.returncode == 0 and not result.stderr, "backend audit failed"
        )
        results[case] = controls.validate(
            result.stdout, sources[case], expected, audit_digest
        )
        controls.require(
            all(results[case]["tools"][k] == v for k, v in identities.items()),
            "tool identity mismatch",
        )
    controls.require(
        all(r["tools"] == results["good"]["tools"] for r in results.values()),
        "tool drift between controls",
    )
    path = HERE / "recursion" / "good.spx"
    depths = []
    for argument in (3, 300):
        result = subprocess.run(
            [
                str(compiler),
                "interpret",
                str(path),
                "--function",
                "lib.down",
                "--arg",
                str(argument),
            ],
            cwd=scratch,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=60,
            check=False,
        )
        controls.require(not result.stderr, "interpreter failed")
        depths.append(
            interpret_result(
                result.stdout,
                result.returncode,
                sources["good"],
                results["good"]["revision"],
                argument,
            )
        )
    controls.require(
        all(
            (HERE / "recursion" / (case + ".spx")).read_bytes() == value
            for case, value in sources.items()
        )
        and controls.AUDIT.read_bytes() == audit_bytes
        and Path(__file__).read_bytes() == driver_bytes
        and Path(controls.__file__).read_bytes() == helper_bytes
        and all(
            controls.digest(path.read_bytes()) == identities[name]
            for name, path in {
                "compiler": compiler,
                "native": clang,
                "wasm": node,
            }.items()
        ),
        "source or tool drift",
    )
    return {
        "schema": "semaprax.induction-controls.v1",
        "authority": "none",
        "driver": controls.digest(driver_bytes),
        "helper": controls.digest(helper_bytes),
        "cases": results,
        "interpreter_depth": depths,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument(
        "--strict",
        action="store_true",
        help="require all expected observations (also the default)",
    )
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            controls.encode(run(args.compiler, args.scratch, args.clang, args.node))
        )
        return 0
    except (
        ValueError,
        OSError,
        TypeError,
        KeyError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"induction controls refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
