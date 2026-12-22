"""Measure the compact formatter on the pinned paired integer corpus."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare
import compact
from compare import c, require, read, digest, review, encode

COMPACT_RECEIPT = (
    "sha256:d8aa6929962a3b054e02b143df6da68aab2bda96d98c28553fc58baa7dafd01c"
)
ID = re.compile(rb'@id\("([^"\n]+)"\)')


def ids(source):
    found = ID.findall(source)
    require(found and len(found) == len(set(found)), "missing or duplicate identities")
    return sorted(x.decode() for x in found)


def totals(rows):
    return {
        phase: {
            kind: {
                unit: sum(
                    row[kind][unit]
                    for name, row in rows.items()
                    if name.endswith("-edited") == (phase == "edited")
                )
                for unit in ("bytes", *c.VOCAB)
            }
            for kind in ("canonical", "compact", "thera", "thera_compact")
        }
        for phase in ("original", "edited")
    }


def run(args):
    require(
        args.compiler.is_absolute()
        and args.compiler.is_file()
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute paths required",
    )
    compiler_pin = review._file_digest(args.compiler)
    receipt_bytes = read(c.HERE / "compact.json", 1 << 20)
    require(digest(receipt_bytes) == COMPACT_RECEIPT, "Thera control receipt drift")
    receipt = json.loads(receipt_bytes)
    cases = compare.sources()
    enc = c.encoders()
    drivers = {
        p.name: review._file_digest(p)
        for p in (
            Path(__file__),
            Path(c.__file__),
            Path(compare.__file__),
            Path(compact.__file__),
        )
    }
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        for name, value, pair in cases:
            if "thera" not in pair:
                continue
            file = work / "probe.spx"
            source = pair["spx"]
            file.write_bytes(source)

            def cmd(*args):
                return compare.check.run_command(
                    [str(args_compiler), *map(str, args)], work
                )

            args_compiler = args.compiler
            require(
                cmd("fmt", file, "--check") == (0, b"", b""), "original not canonical"
            )
            require(
                cmd("fmt", "--compact", file) == (0, b"", b""),
                "compact formatting failed",
            )
            dense = read(file, 4096)
            require(ids(source) == ids(dense), "identity drift")
            require(
                cmd("fmt", "--compact", file, "--check") == (0, b"", b""),
                "compact check failed",
            )
            require(read(file, 4096) == dense, "compact check wrote source")
            result = cmd("run", file)
            require(
                result == (0, f"{value}\n".encode(), b""),
                f"run mismatch: {name}: {result}",
            )
            require(read(file, 4096) == dense, "run wrote source")
            require(cmd("fmt", file) == (0, b"", b""), "canonical formatting failed")
            require(read(file, 4096) == source, "roundtrip drift")
            thera_compact = compact.horizontal(pair["thera"])
            control = c.measure(thera_compact, enc)
            require(control == receipt["cases"][name]["thera"], "Thera control drift")
            rows[name] = dict(
                canonical=c.measure(source, enc),
                compact=c.measure(dense, enc),
                thera=c.measure(pair["thera"], enc),
                thera_compact=control,
                ids=ids(source),
                expected=c.expected(value),
                run_exit=result[0],
            )
            file.unlink()
        require(not list(work.iterdir()), "unexpected artifacts")
    require(len(rows) == 12 and cases == compare.sources(), "corpus drift")
    require(
        review._file_digest(args.compiler) == compiler_pin
        and read(c.HERE / "compact.json", 1 << 20) == receipt_bytes,
        "input drift",
    )
    require(
        drivers
        == {
            p.name: review._file_digest(p)
            for p in (
                Path(__file__),
                Path(c.__file__),
                Path(compare.__file__),
                Path(compact.__file__),
            )
        },
        "driver drift",
    )
    return dict(
        schema="semaprax.thera.canonical.v1",
        compiler=compiler_pin,
        thera_revision=c.THERA,
        thera_control=COMPACT_RECEIPT,
        drivers=drivers,
        cases=rows,
        totals=totals(rows),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(encode(run(args)))
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"canonical comparison refused: {err}")
