"""Compare standalone diagnostic codes using the selected live compiler."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review
import regression
from regression import require, file_digest

LIMIT = 262144
OUTPUT = 16 * 1024 * 1024


def invoke(compiler, source, *args):
    require(len(source) <= LIMIT, "source exceeds limit")
    source.decode("utf-8")
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        proc = subprocess.run(
            [str(compiler), "editor-buffer", *args],
            input=source,
            stdout=out,
            stderr=err,
            timeout=60,
            env={"LC_ALL": "C"},
        )
        out.seek(0)
        wire = out.read(OUTPUT + 1)
        err.seek(0)
        stderr = err.read(1)
    require(
        proc.returncode == 0 and not stderr and len(wire) <= OUTPUT, "compiler refused"
    )

    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, "duplicate compiler field")
            result[key] = value
        return result

    doc = json.loads(
        wire,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(ValueError("invalid number")),
    )
    require(
        doc["schema"] == "semaprax.editor-buffer.v1"
        and doc["operation"] == args[0]
        and doc["source_sha256"] == review.digest(source),
        "compiler envelope mismatch",
    )
    return doc["projection"]


def boundary(source, offset):
    return offset == len(source) or source[offset] & 0xC0 != 0x80


def check(compiler, source):
    p = invoke(compiler, source, "check")
    rows = p["diagnostics"]
    require(
        type(rows) is list and p["status"] in ("valid", "rejected"), "invalid check"
    )
    for r in rows:
        require(
            type(r["code"]) is str
            and r["severity"] in ("error", "warning")
            and type(r["start"]) is int
            and type(r["end"]) is int
            and 0 <= r["start"] <= r["end"] <= len(source),
            "invalid diagnostic",
        )
        require(
            boundary(source, r["start"]) and boundary(source, r["end"]),
            "invalid UTF-8 boundaries",
        )
    require(
        (p["status"] == "rejected") == any(r["severity"] == "error" for r in rows),
        "inconsistent status",
    )
    return p


def compare(compiler, before, after):
    a, b = check(compiler, before), check(compiler, after)
    old = {r["code"] for r in a["diagnostics"] if r["severity"] == "error"}
    new = {r["code"] for r in b["diagnostics"] if r["severity"] == "error"}
    return {
        "before": a,
        "after": b,
        "cleared": sorted(old - new),
        "persisting": sorted(old & new),
        "new": sorted(new - old),
    }


def run(compiler, before, after, target=None):
    if target is not None:
        require(re.fullmatch(r"SPX-[A-Z][0-9]{3}", target), "invalid target code")
    tool = file_digest(compiler)
    paths = [
        Path(m.__file__).resolve() for m in (sys.modules[__name__], review, regression)
    ]
    tools = {p.name: file_digest(p) for p in paths}
    left, right = review.read(before, LIMIT), review.read(after, LIMIT)
    result = compare(compiler, left, right)
    if target is not None:
        if target not in result["cleared"] and target not in result["persisting"]:
            decision = "absent"
        elif result["after"]["status"] != "valid":
            decision = "invalid"
        else:
            decision = "cleared"
        result.update(target=target, decision=decision)
    require(
        review.read(before, LIMIT) == left
        and review.read(after, LIMIT) == right
        and file_digest(compiler) == tool
        and all(file_digest(p) == tools[p.name] for p in paths),
        "input drift",
    )
    return {
        "schema": "semaprax.repair-check.v1",
        "authority": "none",
        "compiler": tool,
        "tools": tools,
        "before_source": review.digest(left),
        "after_source": review.digest(right),
        **result,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument(
        "--require-cleared",
        metavar="CODE",
        help="require an original error and a valid candidate",
    )
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, OUTPUT) if args.verify else None
        result = run(args.compiler, args.before, args.after, args.require_cleared)
        wire = review.encode(result)
        require(len(wire) <= OUTPUT, "report limit")
        require(
            prior is None or prior == wire == review.read(args.verify, OUTPUT),
            "stale evidence",
        )
        sys.stdout.buffer.write(wire)
        return {None: 0, "cleared": 0, "absent": 4, "invalid": 3}[
            result.get("decision")
        ]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        subprocess.SubprocessError,
    ) as e:
        print("Repair check refused:", e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
