"""Compare exact AILANG ai-check and bounded SEMAPRAX editor diagnostic wires."""

import argparse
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
from audit_pairs import decode, identical  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import file_sha, require, sha  # noqa: E402

BUDGET = 700
SIZES = (1, 16, 128)
AILANG_BAD = b"module bad\nexport pure func answer() -> int { false }\n"
AILANG_GOOD = b"module bad\nexport pure func answer() -> int { 42 }\n"
AILANG_PARSE = b"module bad\nexport pure func answer( -> int { 42 }\n"
BASELINE = b'{\n  "file": "bad.ail",\n  "check": {\n    "passed": false,\n    "error_count": 1,\n    "errors": [\n      {\n        "code": "ERROR",\n        "message": "type error in bad (decl 0): type unification failed at [return type annotation at bad.ail:2:8]: cannot unify type constructors: bool vs int",\n        "file": "bad.ail"\n      }\n    ]\n  },\n  "verify": {\n    "outcome": "not_run",\n    "obligations": 0,\n    "available": true,\n    "verified": 0,\n    "counterexample": 0,\n    "inconclusive": 0,\n    "skipped": 0,\n    "errors": 0,\n    "results": []\n  }\n}\n'


def spx_source(count):
    require(type(count) is int and count in SIZES, "diagnostic count")
    source = "module bad;\n// 😀 checked byte and UTF-16 offsets\n"
    for i in range(count):
        source += f'@id("bad.f{i}") fn f{i}() -> i64 {{ false }}\n'
    source += '@id("app.main") fn main() -> i64 { 0 }\n'
    return source.encode("utf-8")


def invoke(argv, work, env, source=None):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            [str(x) for x in argv],
            cwd=work,
            env=env,
            input=source,
            stdout=out,
            stderr=err,
            timeout=30,
        )
        require(out.tell() <= 4 * 1024 * 1024 and err.tell() <= 65536, "output bound")
        out.seek(0)
        err.seek(0)
        return proc.returncode, out.read(), err.read()


def envelope(raw, operation, source, status):
    require(raw.endswith(b"\n"), "missing final LF")
    data = decode(raw)
    require(
        type(data) is dict
        and set(data) == {"schema", "operation", "source_sha256", "projection"}
        and data["schema"] == "semaprax.editor-buffer.v1"
        and data["operation"] == operation
        and data["source_sha256"] == sha(source)
        and type(data["projection"]) is dict
        and data["projection"].get("status") == status,
        "editor envelope",
    )
    return data["projection"]


def utf16_position(source, offset):
    require(type(offset) is int and 0 <= offset <= len(source), "invalid offset")
    prefix = source[:offset].decode("utf-8")
    line = prefix.count("\n")
    tail = prefix.rsplit("\n", 1)[-1]
    return [line, len(tail.encode("utf-16-le")) // 2]


def excerpt(source, offset):
    require(
        type(offset) is int and 0 <= offset <= len(source), "invalid excerpt offset"
    )
    boundaries = {0}
    cursor = 0
    for ch in source.decode("utf-8"):
        cursor += len(ch.encode("utf-8"))
        boundaries.add(cursor)
    lo, hi = max(0, offset - 48), min(len(source), offset + 80)
    while lo not in boundaries:
        lo += 1
    while hi not in boundaries:
        hi -= 1
    return {"start": lo, "end": hi, "text": source[lo:hi].decode("utf-8")}


def validate_check(raw, source, status, expected_errors=None):
    projection = envelope(raw, "check", source, status)
    require(
        set(projection) == {"status", "diagnostics"}
        and type(projection["diagnostics"]) is list,
        "check shape",
    )
    rows = projection["diagnostics"]
    if expected_errors is not None:
        require(
            sum(type(row) is dict and row.get("severity") == "error" for row in rows)
            == expected_errors,
            "error count",
        )
    for row in rows:
        require(
            type(row) is dict
            and set(row) == {"code", "severity", "message", "start", "end"}
            and type(row["code"]) is str
            and type(row["message"]) is str
            and row["severity"] in ("error", "warning")
            and type(row["start"]) is int
            and type(row["end"]) is int
            and 0 <= row["start"] <= row["end"] <= len(source),
            "diagnostic row",
        )
        utf16_position(source, row["start"])
        utf16_position(source, row["end"])
    return rows


def validate_page(raw, source, status, rows, offset):
    require(len(raw) <= BUDGET, "page exceeds budget")
    page = envelope(raw, "explain", source, status)
    require(
        set(page)
        == {"status", "errors", "warnings", "total", "offset", "next", "diagnostics"}
        and type(page["offset"]) is int
        and page["offset"] == offset
        and type(page["total"]) is int
        and page["total"] == len(rows)
        and type(page["errors"]) is int
        and page["errors"] == sum(r["severity"] == "error" for r in rows)
        and type(page["warnings"]) is int
        and page["warnings"] == sum(r["severity"] == "warning" for r in rows)
        and type(page["diagnostics"]) is list,
        "page metadata",
    )
    selected = page["diagnostics"]
    require(not rows or selected, "empty nonterminal page")
    require(offset + len(selected) <= len(rows), "page overflow")
    for row, base in zip(selected, rows[offset:], strict=False):
        require(
            type(row) is dict
            and set(row) == set(base) | {"from", "to", "excerpt", "help"}
            and identical({key: row[key] for key in base}, base)
            and (row["help"] is None or type(row["help"]) is str)
            and identical(row["from"], utf16_position(source, base["start"]))
            and identical(row["to"], utf16_position(source, base["end"]))
            and identical(row["excerpt"], excerpt(source, base["start"])),
            "page row",
        )
    end = offset + len(selected)
    expected_next = end if end < len(rows) else None
    require(
        type(page["next"]) is int
        if expected_next is not None
        else page["next"] is None,
        "page cursor type",
    )
    require(page["next"] == expected_next, "page cursor")
    return selected, expected_next


def validate_ailang(status, out, err, passed):
    require(status == (0 if passed else 1) and not err, "AILANG exit")
    data = decode(out)
    require(
        type(data) is dict
        and data.get("file") == "bad.ail"
        and type(data.get("check")) is dict
        and data["check"].get("passed") is passed
        and type(data["check"].get("error_count")) is int
        and type(data["check"].get("errors")) is list
        and data["check"]["error_count"] == len(data["check"]["errors"])
        and (
            data["check"]["error_count"] == 0
            if passed
            else data["check"]["error_count"] > 0
        )
        and type(data.get("verify")) is dict
        and data["verify"].get("outcome")
        == ("no_obligations" if passed else "not_run"),
        "AILANG check shape",
    )
    for row in data["check"]["errors"]:
        require(
            type(row) is dict
            and type(row.get("code")) is str
            and bool(row["code"])
            and type(row.get("message")) is str
            and bool(row["message"]),
            "AILANG error row",
        )
    return data


def measure(compiler, ailang, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (compiler, ailang))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch required",
    )
    tools = {
        "compiler": file_sha(compiler),
        "ailang": file_sha(ailang),
        "script": file_sha(Path(__file__)),
    }
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    with tempfile.TemporaryDirectory(prefix="ailang-diagnostic-", dir=scratch) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "LC_ALL": "C",
            "HOME": str(home),
            "TMPDIR": str(work),
            "GOMAXPROCS": "1",
        }
        status, version, err = invoke([ailang, "--version"], work, env)
        require(
            status == 0 and not err and version.startswith(b"AILANG v1.1.0\n"),
            "AILANG version",
        )
        ailang_results = {}
        for name, source, passed in (
            ("type_error", AILANG_BAD, False),
            ("valid", AILANG_GOOD, True),
            ("parser_error", AILANG_PARSE, False),
        ):
            (work / "bad.ail").write_bytes(source)
            status, out, err = invoke(
                [ailang, "ai-check", "--no-verify", "bad.ail"], work, env
            )
            validate_ailang(status, out, err, passed)
            if name == "type_error":
                require(out == BASELINE, "AILANG pinned type error drift")
            require((work / "bad.ail").read_bytes() == source, "AILANG source drift")
            ailang_results[name] = {
                "source_sha256": sha(source),
                "exit": status,
                "wire": cost(counter, out),
            }
        cases = []
        for count in SIZES:
            source = spx_source(count)
            status, raw, err = invoke(
                [compiler, "editor-buffer", "check"], work, env, source
            )
            require(status == 0 and not err, "SEMAPRAX check exit")
            rows = validate_check(raw, source, "rejected", count)
            pages, current, received = [], 0, []
            while current is not None:
                require(len(pages) <= len(rows), "page iteration bound")
                status, wire, err = invoke(
                    [compiler, "editor-buffer", "explain", str(current), str(BUDGET)],
                    work,
                    env,
                    source,
                )
                require(status == 0 and not err, "SEMAPRAX explain exit")
                selected, next_offset = validate_page(
                    wire, source, "rejected", rows, current
                )
                pages.append(
                    {
                        "offset": current,
                        "next": next_offset,
                        "wire": cost(counter, wire),
                    }
                )
                received.extend(selected)
                current = next_offset
            require(len(received) == len(rows), "pages did not cover diagnostics")
            cases.append(
                {
                    "errors": count,
                    "source_sha256": sha(source),
                    "check": cost(counter, raw),
                    "pages": pages,
                    "page_total": {
                        key: sum(page["wire"][key] for page in pages)
                        for key in ("bytes", *PINNED_TOKENIZERS)
                    },
                }
            )
        controls = {}
        for name, source, expected in (
            (
                "valid",
                b'module good;\n@id("app.main") fn main() -> i64 { 0 }\n',
                "valid",
            ),
            (
                "parser_error",
                b'module bad;\n@id("app.main") fn main( -> i64 { 0 }\n',
                "rejected",
            ),
        ):
            status, raw, err = invoke(
                [compiler, "editor-buffer", "check"], work, env, source
            )
            require(status == 0 and not err, "SEMAPRAX control exit")
            rows = validate_check(
                raw, source, expected, 0 if expected == "valid" else None
            )
            if expected == "rejected":
                require(
                    any(
                        r["severity"] == "error" and r["code"].startswith("SPX-P")
                        for r in rows
                    ),
                    "parser error not observed",
                )
            status, page, err = invoke(
                [compiler, "editor-buffer", "explain", "0", str(BUDGET)],
                work,
                env,
                source,
            )
            require(status == 0 and not err, "SEMAPRAX control explain exit")
            _, next_offset = validate_page(page, source, expected, rows, 0)
            require(next_offset is None, "control unexpectedly paged")
            controls[name] = {
                "source_sha256": sha(source),
                "check": cost(counter, raw),
                "explain": cost(counter, page),
            }
    require(
        tools
        == {
            "compiler": file_sha(compiler),
            "ailang": file_sha(ailang),
            "script": file_sha(Path(__file__)),
        },
        "tool drift",
    )
    return {
        "schema": "semaprax.ailang-diagnostic-cost.v1",
        "tools": tools,
        "ailang_version_sha256": sha(version),
        "tokenizers": pins,
        "budget": BUDGET,
        "ailang": ailang_results,
        "semaprax": cases,
        "controls": controls,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            measure(args.compiler, args.ailang, args.scratch), indent=2, sort_keys=True
        )
    )
