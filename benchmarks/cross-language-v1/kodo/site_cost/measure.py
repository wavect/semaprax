"""Measure exact checked editor symbol-index and single-hit response wires."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import sys

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
sys.path.insert(0, str(PARENT))
from audit_pairs import decode, identical  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import file_sha, require, sha  # noqa: E402

SIZES = (1, 16, 128)
LIMIT = 1024 * 1024


def fixture(count):
    require(type(count) is int and count in SIZES, "unsupported call count")
    source = bytearray()

    def add(text):
        source.extend(text.encode("utf-8"))

    add('module site_cost;\n\n// 😀 helper comment\n@id("site.helper")\nfn ')
    helper_start = len(source)
    add("helper")
    helper = {
        "id": "site.helper",
        "name": "helper",
        "start": helper_start,
        "end": len(source),
    }
    add('(x: i64) -> i64 { x }\n\n@id("app.main")\nfn ')
    main_start = len(source)
    add("main")
    main = {"id": "app.main", "name": "main", "start": main_start, "end": len(source)}
    add("() -> i64 {\n")
    calls = []
    for i in range(count):
        add(f"    let v{i} = ")
        start = len(source)
        add("helper")
        calls.append(
            {
                "caller": "app.main",
                "target": "site.helper",
                "start": start,
                "end": len(source),
            }
        )
        add(f"({i});\n")
    add("    0\n}\n")
    data = bytes(source)
    comment = data.index("😀".encode("utf-8"))
    return data, [helper, main], calls, comment


def expected_projection(functions, calls, name):
    if name == "symbols":
        return {"functions": functions, "calls": calls}
    if name == "comment":
        return {"match": None}
    call = {"first": calls[0], "last": calls[-1], "declaration": None}[name]
    return {"match": {"function": functions[0], "call": call, "uses": len(calls)}}


def validate(raw, source, operation, expected):
    require(
        type(raw) is bytes and len(raw) <= 4 * LIMIT and raw.endswith(b"\n"),
        "report bounds",
    )
    report = decode(raw)
    require(
        type(report) is dict
        and set(report) == {"schema", "operation", "source_sha256", "projection"}
        and report["schema"] == "semaprax.editor-buffer.v1"
        and report["operation"] == operation
        and report["source_sha256"] == sha(source)
        and identical(report["projection"], expected),
        "projection mismatch",
    )


def invoke(compiler, source, operation, offset=None):
    command = [str(compiler), "editor-buffer", operation]
    if offset is not None:
        command.append(str(offset))
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        proc = subprocess.run(
            command,
            input=source,
            stdout=out,
            stderr=err,
            timeout=30,
            env={"LC_ALL": "C"},
        )
        require(
            proc.returncode == 0 and err.tell() == 0 and 0 < out.tell() <= 4 * LIMIT,
            "editor-buffer refused or exceeded output bound",
        )
        out.seek(0)
        return out.read(4 * LIMIT)


def measure(compiler):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    identity = file_sha(compiler)
    own_path = Path(__file__).resolve()
    own_hash = file_sha(own_path)
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    rows = []
    for count in SIZES:
        source, functions, calls, comment = fixture(count)
        requests = (
            ("symbols", "symbols", None),
            ("first", "at", calls[0]["start"]),
            ("last", "at", calls[-1]["start"]),
            ("declaration", "at", functions[0]["start"]),
            ("comment", "at", comment),
        )
        wires = {}
        for name, operation, offset in requests:
            raw = invoke(compiler, source, operation, offset)
            validate(
                raw, source, operation, expected_projection(functions, calls, name)
            )
            wires[name] = {"offset": offset, **cost(counter, raw)}
        rows.append({"calls": count, "source": cost(counter, source), "wires": wires})
    require(
        file_sha(compiler) == identity and file_sha(own_path) == own_hash,
        "tool or script drift",
    )
    return {
        "schema": "semaprax.kodo-editor-sites-cost.v1",
        "compiler_sha256": identity,
        "script_sha256": own_hash,
        "tokenizers": pins,
        "rows": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    print(json.dumps(measure(parser.parse_args().compiler), sort_keys=True, indent=2))
