"""Replay derived Json equality on sunholo-data/ailang v1.2.0."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import sys
import tempfile
from unittest.mock import patch

import tiktoken

ROOT = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


fixtures = module("equality_fixtures", "fixtures.py")
decoder = module("json_release", "../json/measure.py")
runner, MODES = decoder.runner, decoder.MODES
require, pin, costs = runner.require, runner.pin, runner.costs
DRIVERS = (
    "fixtures.py",
    "measure.py",
    "../json/measure.py",
    "../integers/measure.py",
    "../integers/run.sb",
)
PINS = {
    **decoder.PINS,
    "internal/eval/eval_equality.go": "22a6e13f328d1f86f89dc79d93a8bcb19e6cdfcb7cf04ce5f5c40321585c6e10",
    "internal/pipeline/derived_eq.go": "083b2b64d7c70e81eb5c75f45bfb0295529572b5383f86479e70e7d4a2da0e8c",
    "internal/vm/vm_arith.go": "752bd1191f687b8f924c3bcf3a8169a036a39ae641609186a598e6a9cd1213d8",
    "internal/types/float_eq.go": "43299d2c19366df97cdc5881edad60c7a18b6a190ca57976fc9e9f1edf76d191",
}


def encodings():
    with patch("tiktoken.load.read_file", side_effect=RuntimeError("cache required")):
        return {k: tiktoken.get_encoding(k) for k in runner.ENCODINGS}


def observe(row):
    require(type(row["exit"]) is int and row["exit"] == 0 and row["stderr"] == "", row)
    # The release prints constructor values rather than JSON. Preserve their
    # exact rendering and read only the tuple's leading boolean or error side.
    text = row["stdout"]
    success = re.fullmatch(r"Ok\(\((true|false), J.+, J.+\)\)\n", text)
    if success:
        return dict(equal=success[1] == "true", decodeError=None)
    error = re.fullmatch(r'Err\(\("(left|right)", (".+")\)\)\n', text)
    require(error and type(json.loads(error[2])) is str, row)
    return dict(equal=None, decodeError=error[1])


def summary(cases, mode):
    valid = [case for case in cases if case["expected"] is not None]
    controls = [case for case in cases if case["expected"] is None]
    decisions = [case["runs"][mode]["equal"] for case in valid]
    return dict(
        equal=decisions.count(True),
        unequal=decisions.count(False),
        decodeErrors=decisions.count(None),
        disagreements=[
            case["name"]
            for case, result in zip(valid, decisions, strict=True)
            if result is not None and result is not case["expected"]
        ],
        controlsDecoded=sum(c["runs"][mode]["equal"] is not None for c in controls),
    )


def collect(args):
    def pins():
        require(pin(args.ailang) == runner.BINARY, "wrong executable")
        for path, digest in PINS.items():
            require(pin(args.upstream / path) == digest, path)
        return {p: pin(ROOT / p) for p in DRIVERS}

    drivers = pins()
    enc = encodings()

    def invoke(program, *argv):
        with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
            folder = Path(dest)
            if program is not None:
                path = folder / "probe.ail"
                path.write_bytes(program.encode())
                argv = ("run", *argv, "--entry", "main", path.name)
            row = runner.run(args.ailang, folder, *argv)
            if program is not None:
                require(path.read_bytes() == program.encode(), "source changed")
                row.update(observe(row))
            row["responseCost"] = costs(row["stdout"], enc)
            return row

    version = invoke(None, "version")
    require(
        version["exit"] == 0
        and not version["stderr"]
        and version["stdout"].startswith("AILANG v1.2.0\n")
        and runner.RELEASE in version["stdout"],
        version,
    )
    cases = []
    for name, left, right, expected in fixtures.CASES:
        require(fixtures.reference(left, right) is expected, name)
        program = fixtures.source(left, right)
        cases.append(
            dict(
                name=name,
                left=left,
                right=right,
                expected=expected,
                source=program,
                sourceCost=costs(program, enc),
                runs={mode: invoke(program, *flags) for mode, flags in MODES.items()},
            )
        )
    require(pins() == drivers, "input drift")
    return dict(
        schema="semaprax.ailang-equality.v1",
        binary=runner.BINARY,
        revision=runner.RELEASE,
        drivers=drivers,
        sourcePins=PINS,
        version=version,
        tokenizer=tiktoken.__version__,
        summary={mode: summary(cases, mode) for mode in MODES},
        cases=cases,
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
    require(len(raw) <= 131072, "oversized receipt")
    if args.verify:
        require(raw == args.verify.read_bytes(), "receipt differs")
    sys.stdout.buffer.write(raw)
