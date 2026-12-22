"""Measure whitespace controls only for the digest-pinned integer corpus."""

import argparse
from pathlib import Path
import re
import sys
import tempfile
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parent))
import installed as tool
from installed import c, live, review, require, read, encode


def horizontal(source):
    # The only literal in these fixtures is Thera's '${answer}', without
    # spaces. Never apply this to arbitrary programs, strings or comments.
    lines = [re.sub(rb"(?<!\w) +| +(?!\w)", b"", line) for line in source.splitlines()]
    return b"\n".join(line for line in lines if line) + b"\n"


def inputs(pair):
    header, body = tool.draft(pair["spx"]).split(b"\n", 1)
    return header + b"\n" + horizontal(body), horizontal(pair["thera"])


def measure(pair, enc):
    raw, other = inputs(pair)
    return {
        k: c.measure(v, enc)
        for k, v in {
            "draft": raw,
            "request": tool.wire(tool.CREATE, raw),
            "thera": other,
            "reply": pair["spx"],
        }.items()
    }


def run(args):
    tools = {
        "compiler": args.compiler,
        "runtime": args.thera / "runtime/target/release/thera-rt",
        "frontend": args.frontend,
    }
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values())
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute paths required",
    )

    def pins():
        live.inventory(args.thera, args.frontend)
        return {k: review._file_digest(p) for k, p in tools.items()} | {
            "sdk": live.SDK,
            "drivers": live.local_pins()
            | {
                str(p.relative_to(c.ROOT)): review._file_digest(p)
                for p in (Path(__file__), c.HERE / "installed.py", c.HERE / "drafts.py")
            },
        }

    identities = pins()
    cases = live.sources()
    enc = c.encoders()
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        for key, value, pair in cases:
            if "thera" not in pair:
                continue
            work = Path(dest) / key
            work.mkdir()
            raw, other = inputs(pair)
            result = tool.invoke(args.compiler, work, tool.CREATE, raw)
            require(
                result == pair["spx"] and not list(work.iterdir()),
                f"SEMAPRAX drift for {key}",
            )
            f = work / "probe.thera"
            f.write_bytes(other)
            require(
                live.invoke(work, tools, "run", f) == (0, f"{value}\n".encode(), b"")
                and read(f, 4096) == other,
                f"Thera outcome drift for {key}",
            )
            status, _, err = live.invoke(work, tools, "fmt", f)
            require(
                status == 0 and not err and read(f, 4096) == pair["thera"],
                f"Thera formatting drift for {key}",
            )
            rows[key] = measure(pair, enc)
    require(identities == pins() and cases == live.sources(), "tool or source drift")
    return {
        "schema": "semaprax.thera.compact.v1",
        "tools": identities,
        "cases": rows,
        "totals": tool.totals(rows),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args))
        if args.verify:
            require(report == read(args.verify, 1 << 20), "receipt drift")
        sys.stdout.buffer.write(report)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"compact comparison refused: {err}")
