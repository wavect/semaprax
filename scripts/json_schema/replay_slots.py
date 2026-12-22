"""Replay one prepared slot packet against the exact saved handshake and frame."""

import argparse
import io
import os
from pathlib import Path
import re
import stat
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from admission import Refusal, expect  # noqa: E402
import build_runtime  # noqa: E402
import diagnostic_batch  # noqa: E402
import diagnostics  # noqa: E402
import generate  # noqa: E402
import re2_compiler  # noqa: E402
import runtime_plan  # noqa: E402
import validate_batch as batch  # noqa: E402


def line(raw):
    """Use the same LF framing as the live protocol; reject trailing lines."""
    expect(type(raw) is bytes, "request")
    stream = io.BytesIO(raw)
    item = batch._line(stream)
    expect(item is not None and not stream.read(1), "request")
    return item


def prepare(setup, ready, confirmation, pin, compiler=None):
    expect(type(pin) is str and re.fullmatch(r"sha256:[0-9a-f]{64}", pin), "engine-pin")
    schemas = batch._prepared_schemas(line(setup))
    sources = build_runtime.identities()
    reports = []
    for schema in schemas:
        plan, errors = runtime_plan.lower(schema, compiler)
        reports.append(runtime_plan.bind(schema, plan, errors, pin, sources, compiler))
    bindings = [report["binding"] for report in reports]
    expect(len(set(bindings)) == len(bindings), "duplicate-binding")
    expect(batch._json_object(line(ready)) == {"ready": bindings}, "stale")
    expect(batch._json_object(line(confirmation)) == {"use": bindings}, "stale")
    return sources, dict(zip(schemas, reports, strict=True))


def expand_frame(lookup, frame, packet):
    rows = batch._slot_rows(line(frame), tuple(lookup))
    inputs = [
        (lookup[schema], lookup[schema]["binding"], document)
        for schema, document in rows
    ]
    return diagnostic_batch.expand_mixed(packet, inputs)


def check_inputs(sources, compiler):
    if compiler is not None:
        compiler.check()
    expect(build_runtime.identities() == sources, "dependency-drift")


def expand(setup, ready, confirmation, frame, packet, pin, compiler=None):
    sources, lookup = prepare(setup, ready, confirmation, pin, compiler)
    output = expand_frame(lookup, frame, packet)
    check_inputs(sources, compiler)
    return output


def read_file(path, limit):
    expect(path.is_absolute(), "paths")
    # O_NONBLOCK + fstat prevents a substituted FIFO from hanging before refusal.
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NONBLOCK), "rb") as stream:
        expect(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), "paths")
        data = stream.read(limit + 1)
    expect(len(data) <= limit, "request-size")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    re2_compiler.add_arguments(parser)
    parser.add_argument("--engine-pin", required=True)
    for name in ("setup", "ready", "use", "frame"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        saved = [
            read_file(getattr(args, name), batch.REQUEST_LIMIT + 1)
            for name in ("setup", "ready", "use", "frame")
        ]
        packet = sys.stdin.buffer.read(diagnostics.LIMIT + 1)
        output = expand(
            *saved, packet, args.engine_pin, re2_compiler.from_arguments(args)
        )
    except Refusal as error:
        sys.stderr.buffer.write(
            generate.encode(dict(error=error.code, path=error.path))
        )
        return 2
    except (OSError, ValueError, TypeError, KeyError, RuntimeError):
        sys.stderr.buffer.write(generate.encode(dict(error="validation-unavailable")))
        return 2
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
