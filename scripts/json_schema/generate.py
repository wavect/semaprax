"""Generate and check one pure SEMAPRAX schema module in a private project."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from admission import EXTENDED_BYTES, MAX_BYTES, Schema, Refusal, expect  # noqa: E402
from emit import Generator  # noqa: E402
from table import digest, encode, pack, unpack  # noqa: E402

EXACT = HERE.parents[1] / "examples/json-integer/src/exact.spx"
MANIFEST = """schema = "semaprax.manifest.v1"

[package]
name = "schema-validation"
version = "0.1.0"
profile = "owned-data-api.v1"

[modules]
entry = "schema.app"
sources = ["src/app.spx", "src/exact.spx", "src/tests.spx", "src/validator.spx"]
tests = ["schema.tests"]

[exports]
web = []

[dependencies]
std.data.json.query = "^0.1.0"
std.data.json.scan = "^0.1.0"
"""
PREAMBLE = """module schema.app;
use function @id("schema.generated.validate") from schema.generated as validate;

"""
SMOKE = (
    PREAMBLE
    + """@id("schema.app.main")
fn main() -> i64
{
    let data = [48u8];
    let input = array_as_slice(data);
    validate(input)
}
"""
)


SUPPORT = ("decimal_value.spx", "equality.spx")


def compile_module(
    raw,
    compiler,
    work,
    *,
    extended=False,
    structural=False,
    annotations=False,
    diagnostics=False,
):
    profile = Schema(
        raw,
        extended=extended,
        structural=structural,
        annotations=annotations,
        diagnostics=diagnostics,
    )
    structural = profile.structural
    generator = Generator(profile)
    source = generator.source()
    expect(
        compiler.is_absolute() and compiler.is_file() and work.is_absolute(), "paths"
    )
    app = work / "app"
    src = app / "src"
    src.mkdir(parents=True)
    manifest = MANIFEST
    support = {}
    if structural:
        manifest = manifest.replace(
            '"src/exact.spx"',
            '"src/decimal_value.spx", "src/equality.spx", "src/exact.spx"',
        )
        for name in SUPPORT:
            data = (HERE / name).read_bytes()
            (src / name).write_bytes(data)
            support[name] = digest(data)
    if generator.schema.patterns:
        manifest += 'std.data.json.utf8 = "^0.1.0"\n'
    (app / "semaprax.toml").write_text(manifest, encoding="utf-8")
    (src / "app.spx").write_text(SMOKE, encoding="utf-8")
    (src / "tests.spx").write_text(
        """module schema.tests;
use function @id("schema.generated.validate") from schema.generated as validate;

@id("schema.tests.main")
fn main() -> i64
{
    let data = [123u8];
    let input = array_as_slice(data);
    if validate(input) == 1 { 0 } else { 1 }
}
""",
        encoding="utf-8",
    )
    exact = EXACT.read_bytes()
    (src / "exact.spx").write_bytes(exact)
    module = src / "validator.spx"
    module.write_bytes(source)
    for args in (["fmt", app], ["fmt", app, "--check"], ["check", app]):
        outcome = subprocess.run(
            [compiler, *args],
            cwd=work,
            timeout=60,
            capture_output=True,
            env={"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"},
        )
        expect(outcome.returncode == 0, "compiler-" + args[0])
    generated = module.read_bytes()
    expect(len(generated) <= generator.limit, "output-limit")
    expect((src / "exact.spx").read_bytes() == exact, "dependency-drift")
    evidence = dict(
        protocol="semaprax.schema.v2" if extended else "semaprax.schema.v1",
        schema=digest(raw),
        source=digest(generated),
        integer=digest(exact),
        errors=generator.rows,
    )
    if structural:
        expect(
            all(
                digest((src / name).read_bytes()) == pin
                for name, pin in support.items()
            ),
            "dependency-drift",
        )
        evidence.update(
            protocol="semaprax.schema.v5"
            if diagnostics
            else "semaprax.schema.v4"
            if annotations
            else "semaprax.schema.v3",
            support=support,
        )
    return generated, dict(**evidence, binding=digest(encode(evidence)))


def explain(report, binding, code):
    expect(binding == report["binding"], "stale")
    expect(type(code) is int and 0 <= code < len(report["errors"]), "unknown-code")
    name, path = report["errors"][code]
    return dict(code=code, rule=name, path=path)


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    profile = parser.add_mutually_exclusive_group()
    profile.add_argument("--extended", action="store_true")
    profile.add_argument("--structural", action="store_true")
    profile.add_argument("--annotations", action="store_true")
    profile.add_argument("--diagnostics", action="store_true")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--table", action="store_true")
    mode.add_argument("--source", action="store_true")
    mode.add_argument("--explain", nargs=2, metavar=("BINDING", "CODE"))
    args = parser.parse_args()
    try:
        raw = sys.stdin.buffer.read(
            (
                EXTENDED_BYTES
                if args.extended
                or args.structural
                or args.annotations
                or args.diagnostics
                else MAX_BYTES
            )
            + 1
        )
        expect(args.scratch.is_absolute() and args.scratch.is_dir(), "paths")
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            source, report = compile_module(
                raw,
                args.compiler,
                Path(root),
                extended=args.extended,
                structural=args.structural,
                annotations=args.annotations,
                diagnostics=args.diagnostics,
            )
        if args.explain:
            binding, code = args.explain
            expect(
                code.isascii() and code.isdecimal() and len(code) <= 5, "unknown-code"
            )
            report = explain(report, binding, int(code))
        if args.table:
            data = pack(report)
            expect(unpack(data, report["binding"]) == report, "table")
        else:
            data = source if args.source else encode(report)
    except Refusal as e:
        sys.stderr.buffer.write(encode(dict(error=e.code, path=e.path)))
        return 1
    except (OSError, subprocess.TimeoutExpired):
        sys.stderr.buffer.write(encode(dict(error="tool", path="")))
        return 1
    sys.stdout.buffer.write(data)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
