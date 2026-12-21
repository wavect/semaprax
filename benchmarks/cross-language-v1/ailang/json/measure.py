"""Measure JSON decoding and field access in sunholo-data/ailang v1.2.0."""

import argparse
from decimal import Decimal
import importlib.util
import json
from pathlib import Path
import re
import sys
import tempfile

import tiktoken

ROOT = Path(__file__).resolve().parent
# Share the pinned release runner, including its macOS sandbox and environment.
spec = importlib.util.spec_from_file_location(
    "integers", ROOT.parent / "integers/measure.py"
)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
require, pin, costs = runner.require, runner.pin, runner.costs
DRIVERS = ("measure.py", "../integers/measure.py", "../integers/run.sb")
PINS = {
    "std/json.ail": "292abc6b9d11e846f5dfe7c8a14c748d1a721a207dfd49d02d1f3132abc008c7",
    "internal/eval/json_decode_core.go": "ba2d305513264561f0a51063e36909b5df7b129b8d01412720dda01b7e4cde0f",
    "internal/builtins/json_decode.go": "ee625593a800614d06259847e1e927fe693e3b6ec1adfe4c179efadde39735f8",
    "internal/vm/builtins_json.go": "88aae6e0d9d3f44857bb3433b733b3b711fdeb295280f74ac4ebb36215720eae",
    "design_docs/planned/v1_2_0/m-std-jsonschema.md": "8ebde69c923886cd867d822fa8694635b02f3bcc9a7a22ffbe2f9f33d9f5de22",
}
MODES = {
    "default": (),
    "bytecode": ("--bytecode",),
    "strict": ("--bytecode", "--strict-bytecode"),
}
IMPORTS = {
    "std/json": """module probe
import std/json (jn, getInt)
import std/option (Option)
export pure func main() -> Option[int] = getInt(jn(), "n")
""",
    "std/jsonschema": """module probe
import std/json (jn)
import std/jsonschema (validate)
export pure func main() -> bool =
  match validate(jn(), jn()) {
    Ok(_) => true,
    Err(_) => false
  }
""",
}
NUMBERS = (
    "0",
    "-0",
    "-0.0",
    "30.0",
    "3e1",
    "1187.5",
    "-0.5",
    "1.0000000000000001",
    "0.99999999999999999",
    "9007199254740992.5",
    "9007199254740991",
    "9007199254740992",
    "9007199254740993",
    "9007199254740993.0",
    "9007199254740993e0",
    "-9007199254740993e0",
    "-9223372036854775809",
    "-9223372036854775808",
    "-9223372036854775808.0",
    "-9223372036854775807",
    "9223372036854775806",
    "9223372036854775807",
    "9223372036854775807.0",
    "9223372036854775808",
    "1e400",
)


def reference(token):
    """The mathematical signed integer value, independent of the float decoder."""
    n = Decimal(token)
    if -(1 << 63) <= n < 1 << 63 and n == n.to_integral_value():
        return f"Some({int(n)})"
    return "None"


def fixtures():
    for token in NUMBERS:
        yield token, '{"n":' + token + "}", "getInt"
    for tag, raw in (
        ("missing", "{}"),
        ("string", '{"n":"42"}'),
        ("duplicate", '{"n":1,"n":2}'),
        ("escaped", r'{"n":1,"\u006e":2}'),
        ("reverse", r'{"\u006e":2,"n":1}'),
        ("malformed", '{"n":}'),
        ("leading-zero", '{"n":01}'),
        ("trailing", '{"n":1}  {}'),
        ("trailing-text", '{"n":1}x'),
        ("whitespace", ' {"n":1}  '),
    ):
        yield tag, raw, "getInt"
    yield "nested", '{"o":{"n":1,"n":2},"n":3}', "nested"
    yield "nested-escaped", r'{"o":{"n":1,"\u006e":2},"n":3}', "nested"
    yield "nested-parent", r'{"o":{"n":1},"\u006f":{"n":2}}', "nested"
    for tag, value in (
        ("raw-scalar", "😀"),
        ("pair", r"\uD83D\uDE00"),
        ("high", r"\uD83D"),
        ("low", r"\uDE00"),
        ("replacement", r"\uFFFD"),
        ("bad-escape", r"\uZZZZ"),
    ):
        yield tag, '{"n":"' + value + '"}', "getString"


def source(raw, accessor):
    result = "string" if accessor == "getString" else "int"
    imports = accessor
    call = f'{accessor}(j, "n")'
    if accessor == "nested":
        imports = "getObject, getInt"
        call = 'match getObject(j, "o") { Some(o) => getInt(o, "n"), None => None }'
    return f"""module probe
import std/json (decode, Json, {imports})
import std/option (Option)
export pure func main() -> Result[(Json, Option[{result}]), string] =
  match decode({json.dumps(raw, ensure_ascii=False)}) {{
    Ok(j) => Ok((j, {call})),
    Err(e) => Err(e)
  }}
"""


def validate_check(name, row):
    data = json.loads(row["stdout"])
    good = name == "std/json"
    require(
        name in IMPORTS
        and data["file"] == "probe.ail"
        and data["passed"] is good
        and data["error_count"] == len(data["errors"]) == int(not good)
        and row["exit"] == int(not good)
        and not row["stderr"],
        (name, row),
    )
    if not good:
        diag = data["errors"][0]
        require(
            diag["file"] == "probe.ail"
            and diag["code"] == "ERROR"
            and diag["message"].startswith(
                "module loading error: failed to load std/jsonschema: stdlib module not found: std/jsonschema\n"
                "stdlib root: the copy built into this binary\n"
            )
            and diag["message"].endswith(" (52 modules)\n"),
            diag,
        )
        modules = (
            diag["message"]
            .split("available: ")[-1]
            .removesuffix(" (52 modules)\n")
            .split(", ")
        )
        require(
            len(set(modules)) == len(modules) == 52
            and "std/json" in modules
            and "std/jsonschema" not in modules,
            diag,
        )


def observe(row):
    """Read only the two outer constructors and the simple fixture values."""
    text = row["stdout"]
    require(row["exit"] == 0 and not row["stderr"], row)
    if re.fullmatch(r'Err\(".+"\)\n', text):
        return dict(decode="Err", access=None)
    parts = re.fullmatch(
        r'Ok\(\((JObject\(.*\)), (None|Some\((?:-?[0-9]+|"[^"]*")\))\)\)\n', text
    )
    require(parts, text)
    return dict(decode="Ok", access=parts[2])


def collect(args):
    def pins():
        require(pin(args.ailang) == runner.BINARY, "wrong executable")
        require(
            all(pin(args.upstream / p) == h for p, h in PINS.items()), "wrong source"
        )
        require(
            not (args.upstream / "std/jsonschema.ail").exists(),
            "unexpected schema module",
        )
        return {p: pin(ROOT / p) for p in DRIVERS}

    drivers = pins()
    enc = {k: tiktoken.get_encoding(k) for k in runner.ENCODINGS}

    def invoke(folder, *argv):
        row = runner.run(args.ailang, folder, *argv)
        row["responseCost"] = costs(row["stdout"], enc)
        return row

    def probe(text, *argv):
        with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
            path = Path(dest) / "probe.ail"
            path.write_bytes(text.encode())
            row = invoke(path.parent, *argv, path.name)
            require(path.read_bytes() == text.encode(), "source changed")
            return row

    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        version = invoke(Path(dest), "version")
        require(
            version["exit"] == 0
            and version["stdout"].startswith("AILANG v1.2.0\n")
            and runner.RELEASE in version["stdout"],
            version,
        )
    imports = {}
    for name, text in IMPORTS.items():
        row = probe(text, "check", "--json")
        validate_check(name, row)
        imports[name] = dict(source=text, sourceCost=costs(text, enc), result=row)

    cases = {}
    for tag, raw, accessor in fixtures():
        text = source(raw, accessor)
        record = dict(input=raw, source=text, sourceCost=costs(text, enc), runs={})
        if tag in NUMBERS:
            record["exactInt"] = reference(tag)
        for mode, flags in MODES.items():
            row = probe(text, "run", *flags, "--entry", "main")
            row.update(observe(row))
            if tag in NUMBERS:
                row["matchesExactInt"] = (
                    row["access"] == record["exactInt"]
                    if row["decode"] == "Ok"
                    else None
                )
            record["runs"][mode] = row
        cases[tag] = record
    require(pins() == drivers, "input drift")
    return dict(
        schema="semaprax.ailang-json.v1",
        binary=runner.BINARY,
        revision=runner.RELEASE,
        drivers=drivers,
        sourcePins=PINS,
        version=version,
        tokenizer=tiktoken.__version__,
        imports=imports,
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
