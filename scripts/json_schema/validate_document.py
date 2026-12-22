"""Compile a schema privately and validate one JSON document from stdin."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import diagnostics  # noqa: E402
import generate  # noqa: E402
from admission import Refusal, expect  # noqa: E402


def validate(schema, document, compiler, scratch, *, packet=False):
    # Never bind an oversize stdin prefix as if it were the entire document.
    expect(type(document) is bytes and len(document) <= 4096, "document-size")
    expect(
        compiler.is_absolute() and compiler.is_file() and scratch.is_absolute(), "paths"
    )
    # Pin both the repository helpers and their private copies across every run.
    originals = {"exact.spx": generate.EXACT.read_bytes()}
    originals.update(
        {name: (generate.HERE / name).read_bytes() for name in generate.SUPPORT}
    )
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        work = Path(directory)
        source, report = generate.compile_module(
            schema, compiler, work, diagnostics=True
        )
        src = work / "app" / "src"
        pins = {"validator.spx": source, **originals}
        manifest = (work / "app" / "semaprax.toml").read_bytes()
        entry = (src / "app.spx").read_bytes()

        def check_pins():
            expect(
                all((src / name).read_bytes() == data for name, data in pins.items()),
                "dependency-drift",
            )
            expect(
                (work / "app" / "semaprax.toml").read_bytes() == manifest
                and (src / "app.spx").read_bytes() == entry,
                "dependency-drift",
            )
            expect(
                generate.EXACT.read_bytes() == originals["exact.spx"],
                "dependency-drift",
            )
            expect(
                all(
                    (generate.HERE / name).read_bytes() == originals[name]
                    for name in generate.SUPPORT
                ),
                "dependency-drift",
            )
            expect(
                generate.digest(source) == report["source"]
                and generate.digest(originals["exact.spx"]) == report["integer"],
                "dependency-drift",
            )
            expect(
                all(
                    generate.digest(originals[name]) == report["support"][name]
                    for name in generate.SUPPORT
                ),
                "dependency-drift",
            )

        check_pins()
        data = ", ".join(f"{byte}u8" for byte in document) if document else "0u8; 0"
        words = []
        for index in range(65):
            app_source = (
                """module schema.app;
use function @id("schema.generated.diagnose") from schema.generated as diagnose;

@id("schema.app.main")
fn main() -> i64
{
"""
                + f"    let data = [{data}];\n    let input = array_as_slice(data);\n    diagnose(input, {index})\n"
                + "}\n"
            )
            entry = app_source.encode("utf-8")
            (src / "app.spx").write_bytes(entry)
            check_pins()
            run = subprocess.run(
                [compiler, "run", work / "app"],
                cwd=work,
                timeout=60,
                capture_output=True,
                env={"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"},
            )
            check_pins()
            expect(
                run.returncode == 0
                and not run.stderr
                and re.fullmatch(rb"(?:0|[1-9][0-9]*)\n", run.stdout) is not None,
                "compiler-run",
            )
            expect(len(run.stdout) <= 21, "compiler-run")
            word = int(run.stdout)
            words.append(word)
            if word == 0:
                break
        raw = diagnostics.packet(report, document, words)
        expanded = diagnostics.expand(raw, report, report["binding"], document)
        check_pins()
        return (raw if packet else expanded), words[0] != 0


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--schema", type=Path, required=True)
    parser.add_argument("--packet", action="store_true")
    args = parser.parse_args()
    try:
        expect(args.schema.is_absolute(), "paths")
        with args.schema.open("rb") as file:
            schema = file.read(generate.EXTENDED_BYTES + 1)
        document = sys.stdin.buffer.read(4097)
        output, failed = validate(
            schema, document, args.compiler, args.scratch, packet=args.packet
        )
    except Refusal as error:
        sys.stderr.buffer.write(
            generate.encode(dict(error=error.code, path=error.path))
        )
        return 2
    except (OSError, subprocess.SubprocessError, ValueError, KeyError):
        sys.stderr.buffer.write(generate.encode(dict(error="validation-unavailable")))
        return 2
    sys.stdout.buffer.write(output)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
