"""Measure std/regex.compile and isMatch in sunholo-data/ailang v1.2.0."""

import argparse
import importlib.util
import json
from pathlib import Path
import sys
import tempfile

import tiktoken

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "integers", ROOT.parent / "integers/measure.py"
)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
require, pin, costs = runner.require, runner.pin, runner.costs
DRIVERS = ("measure.py", "../integers/measure.py", "../integers/run.sb")
PINS = {
    "internal/lexer/lexer.go": "4fb48c59ce996b2979f8d2e4c4bff7c3720ee58fbd9ebc360d7a7e5538fa45e1",
    "internal/lexer/normalize.go": "5b2835b1776816f1961cf3c7d8b8c16a9e5f33ddc1bd44019d2d2142333f4da9",
    "internal/lexer/lexer_strings.go": "b8de9929587a0ba7346ddd10dd6b1c3d9e6b99673361c5c2af2c62582faf7727",
    "std/regex.ail": "48889a75944ab85e7399bfe0fab4ce18998b28ca0bcd64fc046a67a7795d677e",
    "internal/builtins/regex.go": "acfbbe0b7e211ef1f65845622d3b066e21d18bdc5fed6623c0baec94006e1ce7",
    "internal/bytecode/builtin_names.go": "b68c2d3750561c772bc1a9562d219756899517f40aa8fddc8224d59b42ba690e",
    "internal/bytecode/builtin_adapt.go": "f661b7f12fb95c6ce37aaae4eaded3d38f5ab30cd4924ebe415d39d6acda4a88",
    "internal/vm/builtins_adapted.go": "21e2aa1b4f093b028777945552b997c439f2a87b529c3437249d8246dae439e1",
}
MODES = {
    "default": (),
    "bytecode": ("--bytecode",),
    "strict": ("--bytecode", "--strict-bytecode"),
}
# Hand-authored expectations. None denotes a compile error before isMatch.
CASES = (
    ("cat", "scatter", True),
    ("cat", "dog", False),
    ("^cat$", "cat", True),
    ("^cat$", "scatter", False),
    ("^cat$", "cat\n", False),
    ("", "", True),
    ("", "cat", True),
    ("^$", "", True),
    ("^$", "\n", False),
    ("^(cat|dog)$", "cat", True),
    ("^(cat|dog)$", "dog", True),
    ("^(cat|dog)$", "cats", False),
    ("^[0-9]{2,3}$", "9", False),
    ("^[0-9]{2,3}$", "09", True),
    ("^[0-9]{2,3}$", "123", True),
    ("^[0-9]{2,3}$", "1234", False),
    ("^[0-9]{2,3}$", "９０", False),
    (r"^\d+$", "09", True),
    (r"^\d+$", "９０", False),
    (r"^a\.b$", "a.b", True),
    (r"^a\.b$", "a!b", False),
    ("^.$", "😀", True),
    ("^.$", "\n", False),
    ("^.$", "e\u0301", False),
    ("café", "☕ café!", True),
    ("café", "cafe\u0301", False),
    ("^[α-γ]$", "β", True),
    ("^[α-γ]$", "δ", False),
    (r"^\p{L}+$", "caféΩ", True),
    (r"^\p{L}+$", "abc1", False),
    ("(?=cat)", "cat", None),
    ("(?<=c)at", "cat", None),
    (r"(a)\1", "aa", None),
    ("[a", "a", None),
    ("a{3,2}", "aa", None),
)


def source(pattern, text, *, escaped=False):
    return f"""module probe
import std/regex (compile, isMatch)
export pure func main() -> Result[bool, string] =
  match compile({json.dumps(pattern, ensure_ascii=False)}) {{
    Ok(re) => Ok(isMatch(re, {json.dumps(text, ensure_ascii=escaped)})),
    Err(e) => Err(e)
  }}
"""


def observe(row):
    require(row["exit"] == 0 and not row["stderr"], row)
    raw = row["stdout"]
    if raw in ("Ok(true)\n", "Ok(false)\n"):
        return dict(compile="Ok", matched=raw == "Ok(true)\n")
    require(raw.startswith('Err("error parsing regexp: ') and raw.endswith('")\n'), row)
    error = json.loads(raw[4:-2])
    require(raw == f"Err({json.dumps(error)})\n", row)
    return dict(compile="Err", matched=None)


def summary(cases, mode):
    values = [case["runs"][mode]["matched"] for case in cases]
    return dict(
        matches=values.count(True),
        nonmatches=values.count(False),
        rejected=values.count(None),
        disagreements=sum(
            v is not c["expected"] for c, v in zip(cases, values, strict=True)
        ),
    )


def collect(args):
    def pins():
        require(pin(args.ailang) == runner.BINARY, "wrong executable")
        for path, digest in PINS.items():
            require(pin(args.upstream / path) == digest, path)
        return {p: pin(ROOT / p) for p in DRIVERS}

    drivers = pins()
    enc = {k: tiktoken.get_encoding(k) for k in runner.ENCODINGS}

    def invoke(folder, *argv):
        row = runner.run(args.ailang, folder, *argv)
        row["responseCost"] = costs(row["stdout"], enc)
        return row

    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        version = invoke(Path(dest), "version")
        require(
            version["exit"] == 0
            and not version["stderr"]
            and version["stdout"].startswith("AILANG v1.2.0\n")
            and runner.RELEASE in version["stdout"],
            version,
        )

    def probe(pattern, text, expected, *, escaped=False):
        program = source(pattern, text, escaped=escaped)
        runs = {}
        for mode, flags in MODES.items():
            with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
                path = Path(dest) / "probe.ail"
                path.write_bytes(program.encode())
                row = invoke(path.parent, "run", *flags, "--entry", "main", path.name)
                require(path.read_bytes() == program.encode(), "source changed")
                row.update(observe(row))
                runs[mode] = row
        return dict(
            pattern=pattern,
            text=text,
            expected=expected,
            source=program,
            sourceCost=costs(program, enc),
            runs=runs,
        )

    cases = [probe(*case) for case in CASES]
    # The lexer normalizes raw source before decoding escapes. Isolate that
    # step by feeding the same combining mark through an escape instead.
    controls = [probe(*case, escaped=True) for case in CASES if "\u0301" in case[1]]
    require(pins() == drivers, "input drift")
    return dict(
        schema="semaprax.ailang-regex.v1",
        binary=runner.BINARY,
        revision=runner.RELEASE,
        drivers=drivers,
        sourcePins=PINS,
        version=version,
        tokenizer=tiktoken.__version__,
        summary={mode: summary(cases, mode) for mode in MODES},
        cases=cases,
        controls=controls,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("ailang", "upstream", "scratch", "verify"):
        parser.add_argument("--" + k, type=Path, required=k != "verify")
    args = parser.parse_args()
    require(
        all(v is None or v.is_absolute() for v in vars(args).values()),
        "absolute paths required",
    )
    raw = runner.encode(collect(args))
    require(len(raw) <= 65536, "oversized receipt")
    if args.verify:
        require(raw == args.verify.read_bytes(), "receipt differs")
    sys.stdout.buffer.write(raw)
