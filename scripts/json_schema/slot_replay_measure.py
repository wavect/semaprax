"""Write comparable ordinary and prepared-slot request fixtures for local measurement."""

import argparse
import base64
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_runtime  # noqa: E402
import generate  # noqa: E402
import replay_slots  # noqa: E402
import runtime_plan  # noqa: E402
import validate_batch as batch  # noqa: E402
from admission import Refusal, expect  # noqa: E402


def b64(raw):
    return base64.b64encode(raw).decode("ascii")


def fixtures(pin):
    schemas = [b'{"type":"integer"}', b'{"type":"string"}']
    docs = [b"17", b'"ok"']
    sources = build_runtime.identities()
    reports = []
    for schema in schemas:
        plan, errors = runtime_plan.lower(schema)
        reports.append(runtime_plan.bind(schema, plan, errors, pin, sources))
    bindings = [r["binding"] for r in reports]
    setup = generate.encode({"schemas": [b64(s) for s in schemas]})
    ready = generate.encode({"ready": bindings})
    use = generate.encode({"use": bindings})
    slot = generate.encode({"rows": [[0, docs[0].decode()], [1, docs[1].decode()]]})
    ordinary = generate.encode(
        {
            "schemas": [b64(s) for s in schemas],
            "documents": [
                {"schema": i, "document": b64(doc)} for i, doc in enumerate(docs)
            ],
        }
    )
    expect(
        batch._slot_rows(replay_slots.line(slot), schemas)
        == batch.parse_request(ordinary),
        "fixture-drift",
    )
    expect(build_runtime.identities() == sources, "dependency-drift")
    return dict(setup=setup, ready=ready, use=use, slot=slot, ordinary=ordinary)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--engine-pin", required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--frames", type=int, default=128)
    args = parser.parse_args()
    try:
        import re

        expect(
            re.fullmatch(r"sha256:[0-9a-f]{64}", args.engine_pin) is not None,
            "engine-pin",
        )
        expect(
            args.output_dir.is_absolute()
            and args.output_dir.parent.is_dir()
            and not args.output_dir.exists()
            and 1 <= args.frames <= 128,
            "paths",
        )
        items = fixtures(args.engine_pin)
        args.output_dir.mkdir(mode=0o700)
        for name, raw in items.items():
            (args.output_dir / (name + ".jsonl")).write_bytes(raw)
        n = args.frames
        cost = {
            "schema": "semaprax.slot-measure.v1",
            "frames": n,
            "per_frame_bytes": {k: len(v) for k, v in items.items()},
            "ordinary_request_bytes": n * len(items["ordinary"]),
            "prepared_request_and_handshake_bytes": len(items["setup"])
            + len(items["ready"])
            + len(items["use"])
            + n * len(items["slot"]),
        }
    except Refusal as error:
        sys.stderr.buffer.write(
            generate.encode(dict(error=error.code, path=error.path))
        )
        return 2
    except (OSError, ValueError, TypeError, KeyError, RuntimeError):
        sys.stderr.buffer.write(generate.encode(dict(error="measurement-unavailable")))
        return 2
    sys.stdout.buffer.write(generate.encode(cost))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
