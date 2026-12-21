"""Expand a bound mixed diagnostic packet without executing an engine."""

import argparse
import os
from pathlib import Path
import re
import stat
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from admission import Refusal, expect
import build_runtime
import diagnostic_batch
import diagnostics
import generate
import runtime_plan
import re2_compiler
import validate_batch


def expand(request: bytes, packet: bytes, pin: str, compiler=None) -> bytes:
    expect(type(pin) is str and re.fullmatch(r"sha256:[0-9a-f]{64}", pin), "engine-pin")
    rows = validate_batch.parse_request(request)
    sources = build_runtime.identities()
    reports = {}
    inputs = []
    for schema, document in rows:
        if schema not in reports:
            plan, errors = runtime_plan.lower(schema, compiler)
            reports[schema] = runtime_plan.bind(
                schema, plan, errors, pin, sources, compiler
            )
        report = reports[schema]
        inputs.append((report, report["binding"], document))
    output = diagnostic_batch.expand_mixed(packet, inputs)
    if compiler is not None:
        compiler.check()
    expect(build_runtime.identities() == sources, "dependency-drift")
    return output


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    re2_compiler.add_arguments(parser)
    parser.add_argument("--engine-pin", required=True)
    parser.add_argument("--request", type=Path, required=True)
    args = parser.parse_args()
    try:
        expect(args.request.is_absolute() and args.request.is_file(), "paths")
        # A concurrent replacement with a FIFO must not block before fstat.
        with os.fdopen(
            os.open(args.request, os.O_RDONLY | os.O_NONBLOCK), "rb"
        ) as stream:
            expect(stat.S_ISREG(os.fstat(stream.fileno()).st_mode), "paths")
            request = stream.read(validate_batch.REQUEST_LIMIT + 1)
        packet = sys.stdin.buffer.read(diagnostics.LIMIT + 1)
        output = expand(
            request, packet, args.engine_pin, re2_compiler.from_arguments(args)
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
