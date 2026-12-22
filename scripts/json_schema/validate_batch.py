"""Validate a bounded mixed-schema request in private native sessions."""

import argparse
import base64
import binascii
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

from admission import Refusal, expect, unique  # noqa: E402
import diagnostic_batch  # noqa: E402
import generate  # noqa: E402
import native_session  # noqa: E402

# Covers the maximum encoded payload plus bounded JSON structure.
REQUEST_LIMIT = 900000


def _decode(value, limit):
    expect(type(value) is str and len(value) <= 4 * ((limit + 2) // 3), "base64")
    try:
        data = base64.b64decode(value, validate=True)
    except (ValueError, binascii.Error):
        raise Refusal("base64") from None
    expect(
        len(data) <= limit and base64.b64encode(data).decode("ascii") == value, "base64"
    )
    return data


def _documents(schemas, documents):
    expect(type(documents) is list and 1 <= len(documents) <= 32, "batch-size")
    rows, used = [], set()
    for item in documents:
        expect(type(item) is dict and set(item) == {"schema", "document"}, "request")
        index = item["schema"]
        expect(type(index) is int and 0 <= index < len(schemas), "schema-reference")
        used.add(index)
        rows.append((schemas[index], _decode(item["document"], 4096)))
    expect(len(used) == len(schemas), "unused-schema")
    return rows


def parse_request(raw):
    request = _json_object(raw)
    expect(set(request) == {"schemas", "documents"}, "request")
    schemas = request["schemas"]
    expect(type(schemas) is list and 1 <= len(schemas) <= 8, "schema-count")
    return _documents([_decode(item, 65536) for item in schemas], request["documents"])


def _validate_rows(rows):
    expect(type(rows) is list and 1 <= len(rows) <= 32, "batch-size")
    for row in rows:
        expect(type(row) is tuple and len(row) == 2, "request")
        schema, document = row
        expect(type(schema) is bytes and len(schema) <= 65536, "schema-size")
        expect(type(document) is bytes and len(document) <= 4096, "document-size")
    expect(len({schema for schema, _ in rows}) <= 8, "schema-count")


def _specialize(compiler, emitter, cc, scratch):
    expect(
        all(
            isinstance(p, Path) and p.is_absolute()
            for p in (compiler, emitter, cc, scratch)
        ),
        "paths",
    )
    expect(
        all(p.is_file() for p in (compiler, emitter, cc)) and scratch.is_dir(), "paths"
    )

    return lambda schema, work: native_session.prepare(
        schema, compiler, emitter, cc, work
    )


def _process(rows, prepare, root, sessions, packet):
    _validate_rows(rows)
    expect(len(set(sessions) | {schema for schema, _ in rows}) <= 8, "schema-count")
    for session in sessions.values():
        session.check()
    groups = {}
    for index, (schema, document) in enumerate(rows):
        if schema not in sessions:
            work = root / str(len(sessions))
            work.mkdir(mode=0o700)
            sessions[schema] = prepare(schema, work)
        groups.setdefault(schema, []).append((index, document))
    results = [None] * len(rows)
    for schema, group in groups.items():
        words = sessions[schema].run([doc for _, doc in group])
        expect(type(words) is list and len(words) == len(group), "batch-size")
        for (index, _), result in zip(group, words):
            results[index] = result
    inputs = [
        (sessions[schema].report, sessions[schema].report["binding"], document)
        for schema, document in rows
    ]
    raw = diagnostic_batch.mixed_packet(inputs, results)
    expanded = diagnostic_batch.expand_mixed(raw, inputs)
    for session in sessions.values():
        session.check()
    return raw if packet else expanded


def validate(rows, compiler, emitter, cc, scratch, *, packet=False):
    prepare = _specialize(compiler, emitter, cc, scratch)
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        return _process(rows, prepare, Path(directory), {}, packet)


def run_session(stream, output, compiler, emitter, cc, scratch, *, packet=False):
    prepare = _specialize(compiler, emitter, cc, scratch)
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        _frames(stream, output, prepare, Path(directory), {}, packet)


def run_prepared(stream, output, compiler, emitter, cc, scratch, *, packet=False):
    prepare = _specialize(compiler, emitter, cc, scratch)
    with tempfile.TemporaryDirectory(dir=scratch) as directory:
        _handshake(stream, output, prepare, Path(directory), packet)


def _json_object(raw):
    expect(type(raw) is bytes and 0 < len(raw) <= REQUEST_LIMIT, "request-size")
    try:
        obj = json.loads(
            raw.decode("utf-8"),
            object_pairs_hook=unique,
            parse_constant=lambda _: (_ for _ in ()).throw(Refusal("request")),
        )
        expect(type(obj) is dict, "request")
        return obj
    except Refusal:
        raise
    except (ValueError, UnicodeError, RecursionError, TypeError):
        raise Refusal("request") from None


def _line(stream):
    line = stream.readline(REQUEST_LIMIT + 2)
    if not line:
        return None
    expect(line.endswith(b"\n") and len(line) <= REQUEST_LIMIT + 1, "request-size")
    return line[:-1]


def _slot_rows(raw, schemas):
    """Keep lexical JSON and malformed bytes intact, in caller order."""
    groups = _json_object(raw)
    expect(set(groups) == {"rows"}, "request")
    groups = groups["rows"]
    expect(type(groups) is list and 1 <= len(groups) <= 32, "batch-size")
    rows = []
    for group in groups:
        expect(type(group) is list and len(group) >= 2, "request")
        index = group[0]
        expect(type(index) is int and 0 <= index < len(schemas), "schema-reference")
        expect(len(rows) + len(group) - 1 <= 32, "batch-size")
        for item in group[1:]:
            if type(item) is str:
                try:
                    doc = item.encode("utf-8")
                except UnicodeEncodeError:
                    raise Refusal("document-encoding") from None
                expect(len(doc) <= 4096, "document-size")
            else:
                expect(type(item) is dict and set(item) == {"b64"}, "request")
                doc = _decode(item["b64"], 4096)
            rows.append((schemas[index], doc))
    return rows


def _prepared_schemas(line):
    """Admit exactly the same ordered schemas in live and offline sessions."""
    initial = _json_object(line)
    expect(
        set(initial) == {"schemas"}
        and type(initial["schemas"]) is list
        and 1 <= len(initial["schemas"]) <= 8,
        "schema-count",
    )
    schemas = [_decode(item, 65536) for item in initial["schemas"]]
    expect(len(set(schemas)) == len(schemas), "duplicate-schema")
    return schemas


def _handshake(stream, output, prepare, root, packet, *, slots=False):
    line = _line(stream)
    expect(line is not None, "request")
    schemas = _prepared_schemas(line)
    sessions, bindings = {}, []
    for schema in schemas:
        work = root / str(len(sessions))
        work.mkdir(mode=0o700)
        session = prepare(schema, work)
        sessions[schema] = session
        bindings.append(session.report["binding"])
    expect(len(set(bindings)) == len(bindings), "duplicate-binding")
    for session in sessions.values():
        session.check()
    output.write(generate.encode({"ready": bindings}))
    output.flush()
    if slots:
        # A slot number is meaningful only in this exact ordered handshake.
        confirm = _line(stream)
        expect(
            confirm is not None and _json_object(confirm) == {"use": bindings}, "stale"
        )
    _frames(
        stream,
        output,
        prepare,
        root,
        sessions,
        packet,
        dict(zip(bindings, schemas)),
        slots=slots,
    )


def expanded_frame(result):
    """One LF-terminated array per live frame, including offline replay."""
    return generate.encode([json.loads(item) for item in result.splitlines()])


def _frames(
    stream, output, prepare, root, sessions, packet, mapping=None, *, slots=False
):
    for _ in range(128):
        line = _line(stream)
        if line is None:
            return
        if slots:
            rows = _slot_rows(line, tuple(mapping.values()))
        elif mapping is None:
            rows = parse_request(line)
        else:
            request = _json_object(line)
            expect(set(request) == {"bindings", "documents"}, "request")
            pins = request["bindings"]
            expect(
                type(pins) is list
                and 1 <= len(pins) <= 8
                and all(type(pin) is str for pin in pins),
                "binding",
            )
            expect(len(set(pins)) == len(pins), "duplicate-binding")
            expect(all(pin in mapping for pin in pins), "stale")
            rows = _documents([mapping[pin] for pin in pins], request["documents"])
        result = _process(rows, prepare, root, sessions, packet)
        if not packet:
            result = expanded_frame(result)
        output.write(result)
        output.flush()
    expect(not stream.read(1), "session-size")


def main():
    import re2_compiler

    parser = argparse.ArgumentParser(allow_abbrev=False)
    re2_compiler.add_arguments(parser)
    for name in ("compiler", "emitter", "cc", "engine"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--engine-pin")
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--packet", action="store_true")
    parser.add_argument("--session", action="store_true")
    parser.add_argument("--prepared", action="store_true")
    parser.add_argument(
        "--slots",
        action="store_true",
        help="confirm ordered bindings once, then send compact document groups",
    )
    args = parser.parse_args()
    if args.slots and not args.prepared:
        parser.error("--slots requires --prepared")
    if args.prepared and not args.session:
        parser.error("--prepared requires --session")
    tools = (args.compiler, args.emitter, args.cc)
    if args.engine is None:
        if args.re2_compiler is not None or args.re2_pin is not None:
            parser.error("--re2-compiler and --re2-pin require --engine")
        if not all(tools) or args.engine_pin is not None:
            parser.error(
                "supply --compiler, --emitter and --cc or --engine and --engine-pin"
            )
    elif not args.engine_pin or any(tools):
        parser.error("--engine requires --engine-pin and excludes compiler tools")
    try:
        from contextlib import nullcontext

        expect(args.scratch.is_absolute() and args.scratch.is_dir(), "paths")
        with tempfile.TemporaryDirectory(dir=args.scratch) as directory:
            root = Path(directory)
            if args.engine:
                from runtime_session import engine_factory

                factory = engine_factory(
                    args.engine,
                    args.engine_pin,
                    root,
                    re2_compiler.from_arguments(args),
                )
            else:
                factory = nullcontext(_specialize(*tools, args.scratch))
            with factory as prepare:
                if args.prepared:
                    _handshake(
                        sys.stdin.buffer,
                        sys.stdout.buffer,
                        prepare,
                        root,
                        args.packet,
                        slots=args.slots,
                    )
                    return 0
                if args.session:
                    _frames(
                        sys.stdin.buffer,
                        sys.stdout.buffer,
                        prepare,
                        root,
                        {},
                        args.packet,
                    )
                    return 0
                rows = parse_request(sys.stdin.buffer.read(REQUEST_LIMIT + 1))
                output = _process(rows, prepare, root, {}, args.packet)
    except Refusal as error:
        sys.stderr.buffer.write(
            generate.encode(dict(error=error.code, path=error.path))
        )
        return 2
    except (
        OSError,
        subprocess.SubprocessError,
        ValueError,
        KeyError,
        TypeError,
        RuntimeError,
    ):
        sys.stderr.buffer.write(generate.encode(dict(error="validation-unavailable")))
        return 2
    sys.stdout.buffer.write(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
