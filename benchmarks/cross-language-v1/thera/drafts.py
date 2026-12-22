"""Measure complete new-module drafts and optionally regenerate every source."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as live
import corpus as c
from compare import encode, require, review, read
import new_module


def draft(source):
    lines = source.splitlines(keepends=True)
    require(lines[0:2] == [b"module probe;\n", b"\n"], "unexpected header")
    # Preserve body, spacing, blank lines, argument types and function names.
    return b"probe app\n" + b"".join(
        line for line in lines[2:] if not line.startswith(b"@id(")
    )


def pins():
    paths = [
        Path(__file__),
        Path(new_module.__file__),
        c.ROOT / "scripts/graph_review/capability_paths.py",
    ]
    return {str(p.relative_to(c.ROOT)): review._file_digest(p) for p in paths}


def measure(enc, compiler=None, scratch=None):
    rows = {}
    for key, _, pair in live.sources():
        if "thera" not in pair:
            continue
        source = pair["spx"]
        raw = draft(source)
        if compiler is not None:
            require(
                new_module.create(compiler, scratch, raw) == source,
                "canonical regeneration failed",
            )
        rows[key] = {"draft": c.measure(raw, enc), "canonical": c.digest(source)}
    totals = {
        phase: {
            k: sum(rows[name + suffix]["draft"][k] for name in c.PAIRS)
            for k in ("bytes", *c.VOCAB)
        }
        for phase, suffix in [("original", ""), ("edited", "-edited")]
    }
    return {"cases": rows, "totals": totals, "tools": pins()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + key, type=Path, required=key != "verify")
    args = parser.parse_args()
    try:
        before = pins()
        compiler = review._file_digest(args.compiler)
        result = measure(c.encoders(), args.compiler, args.scratch)
        require(
            compiler == review._file_digest(args.compiler)
            and before == result["tools"],
            "tool drift",
        )
        data = encode(
            {"schema": "semaprax.thera.draft.v1", "compiler": compiler, **result}
        )
        if args.verify:
            require(read(args.verify, 1 << 20) == data, "draft evidence drift")
        sys.stdout.buffer.write(data)
    except (ValueError, TypeError, OSError, KeyError, IndexError) as err:
        sys.exit(f"drafts refused: {err}")
