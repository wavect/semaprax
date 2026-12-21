"""Compare fresh CLI processes with a single prebuilt SEMAPRAX schema engine."""

import argparse
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import measure as m  # noqa: E402
import variants  # noqa: E402
import pattern_probe  # noqa: E402
import runtime_plan  # noqa: E402
import build_runtime  # noqa: E402
import diagnostic_batch  # noqa: E402
import replay_packet  # noqa: E402


def inputs(cases, pin, compiler=None):
    schemas = list(dict.fromkeys(schema for _, schema, _, _ in cases))
    sources = build_runtime.identities()
    tables = []
    for schema in schemas:
        data, rows = runtime_plan.lower(schema, compiler)
        tables.append(runtime_plan.bind(schema, data, rows, pin, sources, compiler))
    docs = []
    refs = []
    for _, schema, doc, _ in cases:
        index = schemas.index(schema)
        docs.append(dict(schema=index, document=m.b64(doc)))
        report = tables[index]
        refs.append((report, report["binding"], doc))
    schemas = [m.b64(s) for s in schemas]
    pins = [t["binding"] for t in tables]
    request = m.encode(dict(schemas=schemas, documents=docs))
    setup = m.encode(dict(schemas=schemas))
    frames = setup + m.encode(dict(bindings=pins, documents=docs)) * 128
    return request, frames, m.encode(dict(ready=pins)), refs


def run(cmd, payload):
    start = time.monotonic()
    proc = subprocess.run(cmd, input=payload, capture_output=True, timeout=180)
    seconds = time.monotonic() - start
    assert proc.returncode == 0 and not proc.stderr, proc.stderr
    return seconds, proc.stdout


def measure(a, scratch):
    base = [
        sys.executable,
        "-I",
        "-B",
        m.SC / "validate_batch.py",
        "--scratch",
        scratch,
    ]
    engine = base + ["--engine", a.engine, "--engine-pin", a.engine_pin]
    specialized = base + [
        "--compiler",
        a.compiler,
        "--emitter",
        a.emitter,
        "--cc",
        a.cc,
    ]
    controls = [
        ("empty", m.SCHEMA, b"", False),
        ("raw", variants.OBJECT, b"\xff", False),
        ("duplicate", variants.OBJECT, b'{"a":0,"a":1}', False),
        ("escaped", variants.OBJECT, b'{"name":"\\ud83d\\ude80"}', False),
    ]
    paired = m.CASES + variants.CASES + controls
    payload, _, _, _ = inputs(paired, a.engine_pin)
    old_seconds, expected = run(specialized, payload)
    new_seconds, actual = run(engine, payload)
    assert expected == actual, (expected, actual)
    assert len(actual.splitlines()) == len(paired)
    evidence = dict(
        engine=a.engine_pin,
        parity=dict(
            documents=len(paired),
            responses=m.digest(actual),
            specialized_seconds=old_seconds,
            runtime_seconds=new_seconds,
        ),
    )
    for label, cases, observations in (
        ("primary", m.CASES, m.EXPECTED),
        ("variants", variants.CASES, variants.EXPECTED),
        ("patterns", pattern_probe.CASES, pattern_probe.EXPECTED),
    ):
        request, frames, ready, refs = inputs(cases, a.engine_pin)
        times = []
        for _ in range(3):
            elapsed, raw = run(engine, request)
            times.append(elapsed)
            reports = list(map(json.loads, raw.splitlines()))
            assert list(map(m.observation, reports)) == observations
        _, packet = run(engine + ["--packet"], request)
        assert diagnostic_batch.expand_mixed(packet, refs) == raw
        offline = replay_packet.expand(request, packet, a.engine_pin)
        assert offline == raw
        row = dict(
            samples=times,
            median=statistics.median(times),
            documents=len(cases),
            request=m.digest(request),
            request_cost=m.cost(request),
            offline_replay=m.digest(offline),
            responses=m.digest(raw),
            expanded=m.cost(raw),
            packet=m.cost(packet),
            tables=m.cost(
                b"".join(m.pack(t) for t in {pin: r for r, pin, _ in refs}.values())
            ),
        )
        if label == "primary":
            samples = []
            for _ in range(3):
                elapsed, out = run(engine + ["--session", "--prepared"], frames)
                assert out == ready + m.encode(reports) * 128
                samples.append(elapsed)
            row.update(
                repeated_samples=samples, repeated_median=statistics.median(samples)
            )
        evidence[label] = row
    assert not any(scratch.iterdir())
    return evidence


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    p = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("scratch", "compiler", "emitter", "cc", "engine"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--engine-pin", required=True)
    args = p.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        print(json.dumps(measure(args, Path(root)), sort_keys=True, indent=2))
