"""Paired SEMAPRAX measurements. Run serially on one host with trusted tools."""

import argparse
import base64
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

import tiktoken

HERE = Path(__file__).resolve().parent
SC = HERE.parents[3] / "scripts/json_schema"
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(SC))
from corpus import CASES, EXPECTED, SCHEMA  # noqa: E402
from admission import Refusal  # noqa: E402
import diagnostic_batch  # noqa: E402
import generate  # noqa: E402
import native_session  # noqa: E402
import validate_document  # noqa: E402
from table import encode, digest, pack  # noqa: E402


def cost(raw):
    assert tiktoken.__version__ == "0.12.0"
    return dict(
        bytes=len(raw),
        **{
            name: len(tiktoken.get_encoding(name).encode_ordinary(raw.decode()))
            for name in ("cl100k_base", "o200k_base")
        },
    )


def observation(report):
    assert not report["truncated"]
    errors = report["errors"]
    if not errors:
        return "valid"
    return "invalid:" + ",".join(e["instancePath"] + "=" + e["keyword"] for e in errors)


def b64(data):
    return base64.b64encode(data).decode("ascii")


def binary_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def measure(a, scratch):
    tools = a.compiler, a.emitter, a.cc
    docs = [doc for _, _, doc, _ in CASES]
    assert all(schema == SCHEMA for _, schema, _, _ in CASES)
    try:
        generate.compile_module(
            b'{"unknownKeyword":true}', a.compiler, scratch, diagnostics=True
        )
    except Refusal as error:
        refusal = error.code
        assert error.path == "/unknownKeyword", error
    else:
        raise AssertionError("unknown keyword accepted")

    baseline = []
    start = time.monotonic()
    for _, schema, doc, valid in CASES:
        reply, failed = validate_document.validate(schema, doc, a.compiler, scratch)
        assert failed != valid
        baseline.append(reply)
    interpreter = time.monotonic() - start
    expanded = b"".join(baseline)
    reports = list(map(json.loads, baseline))
    assert list(map(observation, reports)) == EXPECTED

    with tempfile.TemporaryDirectory(dir=scratch) as root:
        start = time.monotonic()
        session = native_session.prepare(SCHEMA, *tools, Path(root))
        prepare = time.monotonic() - start
        inputs = [(session.report, session.binding, d) for d in docs]
        samples = []
        for _ in range(9):
            start = time.monotonic()
            words = session.run(docs)
            packet = diagnostic_batch.mixed_packet(inputs, words)
            reply = diagnostic_batch.expand_mixed(packet, inputs)
            session.check()
            samples.append(time.monotonic() - start)
            assert reply == expanded
        binding = session.binding
        table = pack(session.report)

    cmd = [
        sys.executable,
        "-I",
        "-B",
        SC / "validate_batch.py",
        "--compiler",
        a.compiler,
        "--emitter",
        a.emitter,
        "--cc",
        a.cc,
        "--scratch",
        scratch,
    ]
    rows = [dict(schema=0, document=b64(d)) for d in docs]
    full = encode(dict(schemas=[b64(SCHEMA)], documents=rows))
    setup = encode(dict(schemas=[b64(SCHEMA)]))
    ready = encode(dict(ready=[binding]))
    frame = encode(dict(bindings=[binding], documents=rows))

    def run(options, payload, expected):
        start = time.monotonic()
        result = subprocess.run(
            cmd + options, input=payload, capture_output=True, timeout=180
        )
        elapsed = time.monotonic() - start
        assert result.returncode == 0 and not result.stderr, result.stderr
        assert result.stdout == expected
        return elapsed

    one = run([], full, expanded)
    many = run(
        ["--session", "--prepared"], setup + frame * 128, ready + encode(reports) * 128
    )
    assert not any(scratch.iterdir())
    return dict(
        schema=digest(SCHEMA),
        request=digest(full),
        responses=digest(expanded),
        observations=EXPECTED,
        unknown_keyword=refusal,
        binary_sha256={
            k: binary_hash(getattr(a, k)) for k in ("compiler", "emitter", "cc")
        },
        seconds=dict(
            interpreter=interpreter,
            native_prepare=prepare,
            prepared_first=samples[0],
            prepared_samples=samples,
            prepared_median=statistics.median(samples),
            cli_5=one,
            prepared_cli_640_including_setup=many,
        ),
        cost={
            k: cost(v)
            for k, v in dict(
                request=full,
                setup=setup,
                ready=ready,
                frame=frame,
                expanded=expanded,
                packet=packet,
                table=table,
            ).items()
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("compiler", "emitter", "cc", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        print(json.dumps(measure(args, Path(root)), indent=2, sort_keys=True))
