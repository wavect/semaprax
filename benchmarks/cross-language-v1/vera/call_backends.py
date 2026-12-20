"""Run paired local call controls across the production backends."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
AUDIT = ROOT / "scripts/verification_audit/backends.py"
CASES = {"good": {"returned": "1"}, "bad_argument": {"failure": "requires"}}
LANES = ("interpreter", "native", "wasm")
HASH = re.compile(r"sha256:[0-9a-f]{64}\Z")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def encode(value):
    return (
        json.dumps(
            value,
            sort_keys=True,
            separators=(",", ":"),
            ensure_ascii=False,
            allow_nan=False,
        )
        + "\n"
    ).encode()


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate JSON key")
        result[key] = value
    return result


def validate(raw, source, expected, audit_digest):
    require(len(raw) <= 1 << 20, "audit output too large")
    report = json.loads(
        raw,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid JSON")),
    )
    require(
        type(report) is dict
        and report.get("schema") == "semaprax.concrete-backends.v1"
        and report.get("authority") == "none"
        and report.get("entry") == "app.main",
        "invalid audit report",
    )
    require(
        report.get("source") == digest(source)
        and all(
            type(report.get(k)) is str and HASH.fullmatch(report[k])
            for k in ("graph", "revision")
        ),
        "invalid source or graph binding",
    )
    tools = report.get("tools")
    required = {
        "compiler",
        "runner",
        "audit",
        "check",
        "review",
        "regression",
        "policy",
        "impact",
        "run_impacted",
        "native",
        "wasm",
    }
    require(
        type(tools) is dict
        and set(tools) == required
        and all(type(v) is str and HASH.fullmatch(v) for v in tools.values())
        and tools["audit"] == audit_digest,
        "invalid tool binding",
    )
    lanes = report.get("lanes")
    require(type(lanes) is dict and set(lanes) == set(LANES), "invalid lanes")
    observations = {}
    for lane in LANES:
        row = lanes[lane]
        key = "receipt" if lane == "interpreter" else "artifact"
        require(
            type(row) is dict
            and row.get("status") == "observed"
            and row.get("outcome") == expected
            and type(row.get(key)) is str
            and HASH.fullmatch(row[key]),
            "unexpected backend observation",
        )
        observations[lane] = {"outcome": expected.copy(), key: row[key]}
    require(
        report.get("decision")
        == ("agreed_return" if "returned" in expected else "agreed_failure"),
        "unexpected backend decision",
    )
    return {
        "source": report["source"],
        "graph": report["graph"],
        "revision": report["revision"],
        "tools": dict(tools),
        "lanes": observations,
    }


def run(compiler, scratch, clang, node):
    require(
        all(p.is_absolute() for p in (compiler, scratch, clang, node))
        and scratch.is_dir(),
        "absolute paths and scratch directory required",
    )
    audit_bytes = AUDIT.read_bytes()
    audit_digest = digest(audit_bytes)
    results = {}
    for case, expected in CASES.items():
        source = HERE / "calls" / (case + ".spx")
        contents = source.read_bytes()
        require(0 < len(contents) <= 1 << 20, "invalid fixture")
        command = [
            sys.executable,
            str(AUDIT),
            "--compiler",
            str(compiler),
            "--source",
            str(source),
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
        require(result.returncode == 0 and not result.stderr, "backend audit failed")
        results[case] = validate(result.stdout, contents, expected, audit_digest)
        require(
            source.read_bytes() == contents and AUDIT.read_bytes() == audit_bytes,
            "fixture or audit drift",
        )
    require(
        results["good"]["tools"] == results["bad_argument"]["tools"],
        "tool drift between controls",
    )
    return {
        "schema": "semaprax.call-backends-control.v1",
        "authority": "none",
        "cases": results,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "clang", "node"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument(
        "--strict",
        action="store_true",
        help="require both expected outcomes (also the default)",
    )
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            encode(run(args.compiler, args.scratch, args.clang, args.node))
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
        print(f"call backend control refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
