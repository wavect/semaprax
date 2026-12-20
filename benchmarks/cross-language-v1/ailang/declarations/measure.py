"""Compare source-bound declaration diagnostics from two trusted local tools."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import importlib.util
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "diagnostic_validation", HERE.parent / "diagnostics" / "measure.py"
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

LIMIT = 65536


def fixtures():
    for kind in ("argument", "arity", "field"):
        for bad in (False, True):
            if kind in ("argument", "arity"):
                call = (
                    'add(1, "two")'
                    if kind == "argument" and bad
                    else "add(1, 2, 3)"
                    if kind == "arity" and bad
                    else "add(1, 2)"
                )
                ail = f"module probe\npure func add(a: int, b: int) -> int {{ a + b }}\nexport pure func main() -> int {{ {call} }}\n"
                spx = f'module probe;\n@id("probe.add") fn add(a: i64, b: i64) -> i64 {{ a + b }}\n@id("app.main") fn main() -> i64 {{ {call} }}\n'
                target = call.encode()
            else:
                value = "1" if bad else "true"
                ail = f"module probe\npure func read_flag(r: {{flag: bool}}) -> bool {{ r.flag }}\nexport pure func main() -> bool {{ read_flag({{flag: {value}}}) }}\n"
                spx = f'module probe;\n@id("probe.item") record Item {{ @id("probe.item.flag") flag: bool, }}\n@id("app.main") fn main() -> i64 {{ let item = Item {{ flag: {value} }}; if match item {{ Item {{ flag }} => flag, }} {{ 1 }} else {{ 0 }} }}\n'
                target = f"flag: {value}".encode()
            yield {
                "case": kind,
                "bad": bad,
                "ailang": ail.encode(),
                "semaprax": spx.encode(),
                "target": target,
            }


def invoke(argv, work, env, source=None):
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
        m.require(out.tell() <= LIMIT and err.tell() <= LIMIT, "output limit")
        out.seek(0)
        err.seek(0)
        return result.returncode, out.read(), err.read()


def ailang_check(rc, raw, stderr, bad, source=None):
    doc = m.decode(raw)
    m.require(
        not stderr
        and raw.endswith(b"\n")
        and rc == int(bad)
        and type(doc) is dict
        and doc.get("file") == "probe.ail"
        and doc.get("passed") is (not bad)
        and type(doc.get("error_count")) is int
        and type(doc.get("errors")) is list
        and doc["error_count"] == len(doc["errors"])
        and bool(doc["errors"]) is bad,
        "AILANG check mismatch",
    )
    for row in doc["errors"]:
        m.require(
            type(row) is dict
            and type(row.get("code")) is str
            and bool(row["code"])
            and not row["code"].startswith("PAR")
            and type(row.get("message")) is str
            and bool(row["message"])
            and "parse error" not in row["message"].lower()
            and "syntax error" not in row["message"].lower(),
            "AILANG error",
        )
        if source is not None and ("line" in row or "column" in row):
            lines = source.splitlines()
            line, column = row.get("line"), row.get("column")
            m.require(
                type(line) is int
                and type(column) is int
                and 1 <= line <= len(lines)
                and 1 <= column <= len(lines[line - 1]) + 1
                and row.get("file", "probe.ail") == "probe.ail",
                "AILANG location",
            )
    return doc


def exact_span(source, text):
    m.require(source.count(text) == 1, "ambiguous fixture span")
    start = source.index(text)
    return [start, start + len(text)]


def expected_context(source, kind, target):
    if kind in ("argument", "arity"):
        call = exact_span(source, target)
        names = exact_span(source, b"add(a: i64, b: i64)")
        first = names[0] + len(b"add(")
        second = names[0] + len(b"add(a: i64, ")
        common = {
            "function_id": "probe.add",
            "call": call,
            "callee": [call[0], call[0] + 3],
        }
        if kind == "argument":
            return "SPX-T205", {
                "kind": "argument",
                **common,
                "ordinal": 2,
                "parameter": [second, second + 1],
                "parameter_name": "b",
            }
        extra_start = call[0] + len(b"add(1, 2, ")
        return "SPX-T204", {
            "kind": "arity",
            **common,
            "parameters": [
                {"name": "a", "span": [first, first + 1]},
                {"name": "b", "span": [second, second + 1]},
            ],
            "missing_ordinals": [],
            "extra_arguments": [[extra_start, extra_start + 1]],
        }
    m.require(kind == "field", "unknown fixture context")
    return "SPX-T215", {
        "kind": "field",
        "record_id": "probe.item",
        "field_id": "probe.item.flag",
        "record_name": "Item",
        "field_name": "flag",
        "declaration": exact_span(source, b"flag: bool,"),
        "initializer": exact_span(source, target),
    }


def validate_spx(
    raw, rc, stderr, source, check_raw, explain_raw, bad, target, expected=None
):
    m.require(not stderr and raw.endswith(b"\n") and rc == int(bad), "check exit")
    lines = [m.decode(line) for line in raw.splitlines()]
    if bad:
        m.require(
            lines
            and all(
                type(r) is dict and r.get("severity") in ("error", "warning")
                for r in lines
            ),
            "diagnostic rows",
        )
    else:
        m.require(
            len(lines) == 1
            and lines[0].get("status") == "verified"
            and lines[0].get("path") == "probe.spx"
            and re.fullmatch(r"sha256:[0-9a-f]{64}", lines[0].get("revision", "")),
            "check footer",
        )
        lines = []
    rows = m.validate_check(check_raw, source, "rejected" if bad else "valid")
    m.require(
        len(rows) == len(lines) and bool(rows) is bad, "diagnostic count mismatch"
    )
    for actual, reference in zip(rows, lines, strict=True):
        loc = reference.get("location")
        m.require(
            type(loc) is dict
            and reference.get("path") == "probe.spx"
            and all(actual[k] == reference[k] for k in ("code", "severity", "message"))
            and (actual["start"], actual["end"]) == (loc.get("start"), loc.get("end")),
            "diagnostic drift",
        )
        prefix = source[: actual["start"]]
        m.require(
            loc.get("line") == prefix.count(b"\n") + 1
            and loc.get("column") == len(prefix.rsplit(b"\n", 1)[-1]) + 1,
            "diagnostic position drift",
        )
    m.require(len(explain_raw) <= LIMIT, "explain exceeds full wire limit")
    full = m.decode(explain_raw)
    page_rows = full["projection"]["diagnostics"]
    contexts = []
    stripped = []
    for index, row in enumerate(page_rows):
        if "context" in row:
            m.require(type(row["context"]) is dict, "invalid context")
            contexts.append(
                {
                    "row": index,
                    "location": [row["start"], row["end"]],
                    "kind": row["context"].get("kind"),
                    "field_count": len(row["context"]),
                    "value": row["context"],
                }
            )
        stripped.append({k: v for k, v in row.items() if k != "context"})
    if expected is not None:
        code, context = expected
        indices = [i for i, row in enumerate(rows) if row["code"] == code]
        m.require(
            len(indices) == 1
            and len(contexts) == 1
            and contexts[0]["row"] == indices[0]
            and m.identical(contexts[0]["value"], context),
            "context mismatch",
        )
    else:
        m.require(not contexts, "unexpected context")
    base = dict(full)
    base["projection"] = {**full["projection"], "diagnostics": stripped}
    base_wire = (
        json.dumps(base, ensure_ascii=False, separators=(",", ":")) + "\n"
    ).encode()
    page, next_offset = m.validate_page(
        base_wire, source, "rejected" if bad else "valid", rows, 0
    )
    m.require(
        next_offset is None and len(page) == len(rows) and len(explain_raw) <= LIMIT,
        "incomplete explain",
    )
    # Exact source-derived range and UTF-16/excerpt checks above prevent forged spans.
    # Diagnostics can highlight the full call or the bad field/literal.
    if bad:
        start = source.index(target)
        end = start + len(target)
        m.require(
            any(
                row["severity"] == "error" and row["start"] < end and start < row["end"]
                for row in rows
            ),
            "error outside target",
        )
    return rows, page, contexts


def observe(compiler, ailang, scratch):
    paths = {
        "compiler": compiler,
        "ailang": ailang,
        "driver": Path(__file__),
        "validator": Path(m.__file__),
    }
    m.require(
        all(p.is_absolute() and p.is_file() for p in paths.values())
        and scratch.is_absolute()
        and scratch.is_dir(),
        "tools or scratch",
    )
    pins = {k: m.file_sha(v) for k, v in paths.items()}
    counter = m.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(
        all(p["package_version"] == "0.12.0" for p in tokenizers), "tokenizer identity"
    )
    results = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {
            "PATH": os.environ["PATH"],
            "HOME": root,
            "TMPDIR": root,
            "LC_ALL": "C",
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        rc, version, err = invoke([ailang, "--version"], work, env)
        m.require(
            rc == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "AILANG version",
        )
        for case in fixtures():
            ail, spx = case["ailang"], case["semaprax"]
            a_path, s_path = work / "probe.ail", work / "probe.spx"
            a_path.write_bytes(ail)
            s_path.write_bytes(spx)
            a_rc, a_raw, a_err = invoke(
                [ailang, "check", "--json", a_path.name], work, env
            )
            a_doc = ailang_check(a_rc, a_raw, a_err, case["bad"], ail)
            s_rc, s_raw, s_err = invoke(
                [compiler, "check", s_path.name, "--json"], work, env
            )
            c_rc, check, c_err = invoke(
                [compiler, "editor-buffer", "check"], work, env, spx
            )
            e_rc, explain, e_err = invoke(
                [compiler, "editor-buffer", "explain", "0", str(LIMIT)], work, env, spx
            )
            m.require(
                c_rc == 0 and e_rc == 0 and not c_err and not e_err, "editor refused"
            )
            expected = (
                expected_context(spx, case["case"], case["target"])
                if case["bad"]
                else None
            )
            rows, enriched, contexts = validate_spx(
                s_raw,
                s_rc,
                s_err,
                spx,
                check,
                explain,
                case["bad"],
                case["target"],
                expected,
            )
            m.require(
                a_path.read_bytes() == ail and s_path.read_bytes() == spx,
                "source drift",
            )
            results.append(
                {
                    "case": case["case"],
                    "invalid": case["bad"],
                    "ailang": {
                        "source": m.sha(ail),
                        "response": m.cost(counter, a_raw),
                        "errors": a_doc["errors"],
                        "locations": [
                            {
                                "available": "line" in row and "column" in row,
                                "line": row.get("line"),
                                "column": row.get("column"),
                            }
                            for row in a_doc["errors"]
                        ],
                    },
                    "semaprax": {
                        "source": m.sha(spx),
                        "check": m.cost(counter, s_raw),
                        "editor_check": m.cost(counter, check),
                        "explain": m.cost(counter, explain),
                        "diagnostics": rows,
                        "explain_rows": enriched,
                        "contexts": contexts,
                    },
                }
            )
    m.require(pins == {k: m.file_sha(v) for k, v in paths.items()}, "tool drift")
    return {
        "schema": "semaprax.ailang-declarations.v1",
        "tools": pins,
        "ailang_version": m.sha(version),
        "tokenizers": tokenizers,
        "cases": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            observe(args.compiler, args.ailang, args.scratch),
            ensure_ascii=False,
            sort_keys=True,
            indent=2,
        )
    )
