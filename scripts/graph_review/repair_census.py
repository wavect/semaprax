"""Exercise each admitted standalone repair shape with the live compiler."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review
import repair_check as rc
from regression import require, file_digest

PREFIX = 'module demo;\n@id("app.main") fn main() -> i64 '
CASES = {
    "SPX-P001": (
        'module demo;\n# 📚 comment\n@id("app.main") fn main() -> i64 { 0 }\n',
        'module demo;\n// 📚 comment\n@id("app.main") fn main() -> i64 { 0 }\n',
    ),
    "SPX-P106": (PREFIX + "= { 0 }\n", PREFIX + " { 0 }\n"),
    "SPX-P003": (PREFIX + "{ 42i64 }\n", PREFIX + "{ 42 }\n"),
    "SPX-T232": (
        PREFIX + "{ let a: u8 = 255; 0 }\n",
        PREFIX + "{ let a: u8 = 255u8; 0 }\n",
    ),
    "SPX-T215": (
        'module demo;\n@id("demo.point") record Point { @id("demo.point.x") x: u8, }\n@id("app.main") fn main() -> i64 { let p = Point { x: 1 }; 0 }\n',
        'module demo;\n@id("demo.point") record Point { @id("demo.point.x") x: u8, }\n@id("app.main") fn main() -> i64 { let p = Point { x: 1u8 }; 0 }\n',
    ),
    "SPX-T250": (
        PREFIX + '{ let a = "a+b" + "# 3i64"; 0 }\n',
        PREFIX + '{ let a = string_concat("a+b", "# 3i64"); 0 }\n',
    ),
}


EXPECTED = {
    "SPX-P001": (13, 14, [13, 14, "//", "SPX-P001"]),
    "SPX-P003": (48, 50, [50, 53, "", "SPX-P003"]),
    "SPX-P106": (46, 47, [46, 47, "", "SPX-P106"]),
    "SPX-T215": (129, 130, [130, 130, "u8", "SPX-T215"]),
    "SPX-T232": (60, 63, [63, 63, "u8", "SPX-T232"]),
    "SPX-T250": (56, 72, [56, 72, 'string_concat("a+b", "# 3i64")', "SPX-T250"]),
}


def run(compiler):
    tool = file_digest(compiler)
    files = {
        p.name: file_digest(p)
        for p in (
            Path(__file__).resolve(),
            Path(rc.__file__).resolve(),
            Path(review.__file__).resolve(),
            Path(rc.regression.__file__).resolve(),
        )
    }
    rows = {}
    for code, (original, expected) in CASES.items():
        source, target = original.encode(), expected.encode()
        original_check = rc.check(compiler, source)
        matching = [
            d
            for d in original_check["diagnostics"]
            if d["code"] == code and d["severity"] == "error"
        ]
        require(matching, "missing diagnostic " + code)
        suggest = rc.invoke(compiler, source, "suggest", "65536")
        require(
            suggest["status"] == "rejected" and suggest["outcome"] == "checked",
            "suggestion refused",
        )
        edits = suggest["edits"]
        require(
            type(edits) is list and edits and any(e[3] == code for e in edits),
            "missing edit",
        )
        start_expected, end_expected, edit_expected = EXPECTED[code]
        require(
            [(row["start"], row["end"]) for row in matching]
            == [(start_expected, end_expected)]
            and edits == [edit_expected],
            "repair span or edits changed",
        )
        rebuilt, last = source, len(source) + 1
        for start, end, text, edit_code in reversed(edits):
            require(
                type(start) is int
                and type(end) is int
                and type(text) is str
                and type(edit_code) is str
                and 0 <= start <= end < last <= len(source) + 1,
                "invalid edits",
            )
            source[:start].decode("utf-8")
            source[:end].decode("utf-8")
            rebuilt = rebuilt[:start] + text.encode() + rebuilt[end:]
            last = start
        require(
            rebuilt == target and suggest["candidate_sha256"] == review.digest(target),
            "candidate mismatch",
        )
        preview = rc.invoke(
            compiler, source, "preview", review.digest(source), review.digest(target)
        )
        require(
            preview["source"].encode() == target
            and preview["status"] == "valid"
            and preview["candidate_sha256"] == review.digest(target),
            "preview mismatch",
        )
        checked = rc.check(compiler, target)
        require(checked["status"] == "valid", "candidate rejected")
        rows[code] = {
            "source": review.digest(source),
            "candidate": review.digest(target),
            "diagnostics": matching,
            "edits": edits,
            "warnings": checked["diagnostics"],
        }
    require(
        file_digest(compiler) == tool
        and all(
            file_digest(Path(__file__).resolve().parent / name) == digest
            for name, digest in files.items()
        ),
        "tool drift",
    )
    return {
        "schema": "semaprax.repair-census.v1",
        "authority": "none",
        "compiler": tool,
        "tools": files,
        "coverage": rows,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    try:
        prior = review.read(args.verify, rc.OUTPUT) if args.verify else None
        wire = review.encode(run(args.compiler))
        require(len(wire) <= rc.OUTPUT, "report limit")
        require(
            prior is None or prior == wire == review.read(args.verify, rc.OUTPUT),
            "stale evidence",
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        subprocess.SubprocessError,
    ) as e:
        print("Repair census refused:", e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
