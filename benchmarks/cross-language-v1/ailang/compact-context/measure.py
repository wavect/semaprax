"""Measure checked source compaction, including complete reversible wires."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
KODO = ROOT / "benchmarks/cross-language-v1/kodo"
sys.path.insert(0, str(KODO))
from audit_pairs import decode  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import file_sha, require, sha  # noqa: E402

FORMATTER_FIXTURES = HERE.parent / "formatting" / "measure.py"
KEY = b"Compact source is a checked view of the original file. Preserve identifiers, strings, comments and semantics; use the original source for edits.\n"


def restore(candidate, edits):
    require(type(edits) is list and len(edits) <= 8192, "edits")
    cursor = 0
    output = bytearray()
    for edit in edits:
        require(type(edit) is list and len(edit) == 3, "edit shape")
        start, end, text = edit
        require(
            type(start) is int
            and type(end) is int
            and type(text) is str
            and cursor <= start <= end <= len(candidate),
            "edit bounds",
        )
        replacement = text.encode("utf-8")
        require(
            all(chr(b).isspace() for b in replacement)
            if replacement.isascii()
            else text.isspace(),
            "non-whitespace reverse edit",
        )
        output.extend(candidate[cursor:start])
        output.extend(replacement)
        cursor = end
    output.extend(candidate[cursor:])
    return bytes(output)


def validate(raw, operation, original):
    doc = decode(raw)
    require(
        type(doc) is dict
        and set(doc) == {"schema", "operation", "source_sha256", "projection"}
        and doc["schema"] == "semaprax.editor-buffer.v1"
        and doc["operation"] == operation
        and doc["source_sha256"] == sha(original),
        "envelope",
    )
    projection = doc["projection"]
    keys = {"status", "source", "candidate_sha256"}
    if operation == "compact-source-reversible":
        keys.add("reverse_edits")
    require(
        type(projection) is dict
        and set(projection) == keys
        and projection["status"] == "valid"
        and type(projection["source"]) is str,
        "projection",
    )
    candidate = projection["source"].encode("utf-8")
    require(projection["candidate_sha256"] == sha(candidate), "candidate digest")
    if "reverse_edits" in projection:
        require(
            restore(candidate, projection["reverse_edits"]) == original,
            "original reconstruction",
        )
    return candidate


def invoke(argv, work, env, source):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        result = subprocess.run(
            [str(x) for x in argv],
            cwd=work,
            env=env,
            input=source,
            stdout=out,
            stderr=err,
            timeout=30,
        )
        require(out.tell() <= 16 * 1024 * 1024 and err.tell() <= 65536, "output bound")
        out.seek(0)
        err.seek(0)
        return result.returncode, out.read(), err.read()


def measure(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "paths",
    )
    tools = {
        "compiler": file_sha(compiler),
        "script": file_sha(Path(__file__)),
        "formatting_fixture_script": file_sha(FORMATTER_FIXTURES),
    }
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    sources = [(f"v{i:03}", (KODO / f"v{i:03}.spx").read_bytes()) for i in range(1, 11)]
    spec = importlib.util.spec_from_file_location(
        "ailang_formatting_fixtures", FORMATTER_FIXTURES
    )
    formatting = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(formatting)
    paired = [
        ("formatting_" + name, source)
        for name, _, source in formatting.fixtures()
        if name != "parse_refusal"
    ]
    require(len(paired) == 7, "formatting fixture inventory drift")
    sources.extend(paired)
    stress = b'module stress;\n\n@id("app.main") fn main() -> i64 {\n'
    stress += b"".join(f"    let n{i}   =    {i};\n\n".encode() for i in range(64))
    stress += b"    0\n}\n"
    sources.append(("whitespace_stress", stress))
    with tempfile.TemporaryDirectory(prefix="compact-context-", dir=scratch) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "LC_ALL": "C",
            "HOME": str(home),
            "TMPDIR": str(work),
        }
        cases = []

        def request(source, *args):
            rc, out, err = invoke([compiler, "editor-buffer", *args], work, env, source)
            require(rc == 0 and not err, "compiler refusal")
            return out

        for name, source in sources:
            raw = request(source, "compact-source-text", "16777216")
            view_wire = request(source, "compact-source", "16777216")
            reversible_wire = request(source, "compact-source-reversible", "16777216")
            candidate = validate(view_wire, "compact-source", source)
            require(
                candidate
                == raw
                == validate(reversible_wire, "compact-source-reversible", source),
                "view mismatch",
            )
            replay = request(
                source, "compact-source-replay", sha(source), sha(candidate)
            )
            require(
                validate(replay, "compact-source-replay", source) == candidate,
                "replay drift",
            )
            for checked in (source, candidate):
                check = decode(request(checked, "check"))
                require(
                    check["source_sha256"] == sha(checked)
                    and check["projection"]["status"] == "valid",
                    "source check",
                )
            cases.append(
                {
                    "name": name,
                    "original": cost(counter, source),
                    "raw_compact": cost(counter, raw),
                    "json_compact": cost(counter, view_wire),
                    "json_reversible": cost(counter, reversible_wire),
                    "replay": cost(counter, replay),
                }
            )
    require(
        tools
        == {
            "compiler": file_sha(compiler),
            "script": file_sha(Path(__file__)),
            "formatting_fixture_script": file_sha(FORMATTER_FIXTURES),
        },
        "tool drift",
    )
    return {
        "schema": "semaprax.ailang-compact-context.v1",
        "tools": tools,
        "tokenizers": pins,
        "client_instruction": cost(counter, KEY),
        "cases": cases,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(measure(args.compiler, args.scratch), indent=2, sort_keys=True))
