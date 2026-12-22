"""Measure ordered slot groups against ordinary prepared frames on one engine."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import measure as m  # noqa: E402
from measure_runtime import inputs  # noqa: E402
import repeated_probe  # noqa: E402
import re2_compiler  # noqa: E402
import replay_packet  # noqa: E402
import validate_batch  # noqa: E402


def require(condition, error):
    if not condition:
        raise ValueError(error)


def group_rows(rows, schemas):
    groups = []
    for schema, raw in rows:
        slot = schemas.index(schema)
        if not groups or groups[-1][0] != slot:
            groups.append([slot])
        try:
            item = raw.decode("utf-8")
        except UnicodeDecodeError:
            item = dict(b64=m.b64(raw))
        groups[-1].append(item)
    return m.encode(dict(rows=groups))


def trial(args, scratch, cases, count, compiler):
    request, frames, ready, _ = inputs(cases, args.engine_pin, compiler)
    setup, ordinary = frames.splitlines(keepends=True)[:2]
    confirm = m.encode(dict(use=json.loads(ready)["ready"]))
    rows = validate_batch.parse_request(request)
    schemas = list(dict.fromkeys(schema for schema, _ in rows))
    slots = group_rows(rows, schemas)
    require(validate_batch._slot_rows(slots, schemas) == rows, "input changed")
    old, new = setup + ordinary * count, setup + confirm + slots * count
    cmd = [
        sys.executable,
        "-I",
        "-B",
        validate_batch.__file__,
        "--engine",
        args.engine,
        "--engine-pin",
        args.engine_pin,
        "--re2-compiler",
        args.re2_compiler,
        "--re2-pin",
        args.re2_pin,
        "--scratch",
        scratch,
        "--session",
        "--prepared",
    ]

    def invoke(payload, *options, status=0):
        proc = subprocess.run(
            [*cmd, *options],
            input=payload,
            capture_output=True,
            cwd=scratch,
            timeout=90,
        )
        require(
            proc.returncode == status and not any(scratch.iterdir()),
            (proc.returncode, proc.stderr[:250]),
        )
        if status:
            require(
                json.loads(proc.stderr)["error"] == "stale", "confirmation diagnostic"
            )
        else:
            require(not proc.stderr, "unexpected stderr")
        return proc.stdout

    def match(*options):
        expected = invoke(old, *options)
        actual = invoke(new, "--slots", *options)
        require(actual == expected and actual.startswith(ready), "session drift")
        frames = actual[len(ready) :].splitlines(keepends=True)
        require(len(frames) == count and len(set(frames)) == 1, "frame drift")
        return frames[0]

    expanded = match()
    outcomes = [m.observation(report) for report in json.loads(expanded)]
    require(
        [value == "valid" for value in outcomes] == [case[3] for case in cases],
        ("unexpected verdicts", outcomes),
    )
    if cases is repeated_probe.CASES:
        require(outcomes == repeated_probe.EXPECTED, "pattern diagnostic order")
    packet = match("--packet")
    offline = replay_packet.expand(request, packet, args.engine_pin, compiler)
    require(
        m.encode([json.loads(r) for r in offline.splitlines()]) == expanded,
        "offline mismatch",
    )
    require(
        invoke(setup + b'{"use":[]}\n' + slots, "--slots", status=2) == ready,
        "stale frame published",
    )

    # Tokenizers may merge across newlines. Charge each flushed frame separately.
    def cost(prefix, frame):
        initial, per = m.cost(prefix), m.cost(frame)
        return {key: initial[key] + count * per[key] for key in per}

    return dict(
        frames=count,
        documents=len(rows) * count,
        outcomes=outcomes,
        original=m.digest(request),
        response=m.digest(expanded),
        packet=m.digest(packet),
        prepared_requests=cost(setup, ordinary),
        slot_requests={
            key: n + m.cost(confirm)[key] for key, n in cost(setup, slots).items()
        },
        expanded_replies=cost(ready, expanded),
        packet_replies=cost(ready, packet),
        prepared_frame=m.cost(ordinary),
        slot_frame=m.cost(slots),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("engine", "scratch", "re2-compiler"):
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ("engine-pin", "re2-pin"):
        parser.add_argument("--" + name, required=True)
    args = parser.parse_args()
    require(
        __debug__ and m.tiktoken.__version__ == "0.12.0",
        "enable assertions and use tiktoken 0.12.0",
    )
    require(args.scratch.is_absolute(), "absolute scratch required")
    compiler = re2_compiler.from_arguments(args)
    mixed = [
        ("object", b'{"type":"object"}', b'{"x":0,"x":1}', False),
        ("empty", b"true", b"", False),
        ("invalid", b"true", b"\xff", False),
        ("object2", b'{"type":"object"}', b' {"z":"\\u0061"} ', True),
    ]
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        result = dict(
            schema="semaprax.schema-slot-trial.v1",
            engine=args.engine_pin,
            re2=args.re2_pin,
            tokenizer=m.tiktoken.__version__,
            driver=m.digest(Path(__file__).read_bytes()),
            validator=m.digest(Path(validate_batch.__file__).read_bytes()),
            repeated=trial(args, work, repeated_probe.CASES, 128, compiler),
            mixed=trial(args, work, mixed, 1, compiler),
        )
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
