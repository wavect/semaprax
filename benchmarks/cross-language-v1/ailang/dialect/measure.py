"""Compare paired foreign-dialect parser mistakes in two local tools."""

import argparse
import importlib.util
import json
import os
import re
from pathlib import Path
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "declarations", HERE.parent / "declarations" / "measure.py"
)
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
m = d.m


def fixtures():
    for kind in ("function", "elif"):
        for bad in (False, True):
            if kind == "function":
                ail = f"module probe\nexport pure {'function' if bad else 'func'} main() -> int {{ 0 }}\n"
                spx = f'module probe;\n@id("app.main") {"function" if bad else "fn"} main() -> i64 {{ 0 }}\n'
                target = b"function"
                hint = "function"
            else:
                ail = f"module probe\nexport pure func main() -> int {{ if true then 1 {'elif' if bad else 'else if'} false then 2 else 3 }}\n"
                spx = f'module probe;\n@id("app.main") fn main() -> i64 {{ let x = if true {{ 1 }} {"elif" if bad else "else if"} false {{ 2 }} else {{ 3 }}; x }}\n'
                target = b"elif"
                hint = "else if"
            yield dict(
                case=kind,
                bad=bad,
                ailang=ail.encode(),
                semaprax=spx.encode(),
                target=target,
                hint=hint,
            )


def validate_ailang(rc, raw, stderr, case):
    doc = m.decode(raw)
    bad = case["bad"]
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
        "AILANG response",
    )
    if bad:
        target = case["target"].decode()
        first = doc["errors"][0]
        expected = "func" if target == "function" else "else"
        m.require(
            type(first) is dict
            and first.get("code") == "PAR_UNEXPECTED_TOKEN"
            and first.get("line") == 2
            and type(first.get("message")) is str
            and f"expected next token to be {expected}," in first["message"]
            and target in first["message"],
            "AILANG intended parser error missing",
        )
    return doc


def validate_spx(rc, raw, stderr, case):
    bad = case["bad"]
    m.require(not stderr and raw.endswith(b"\n") and rc == int(bad), "SEMAPRAX exit")
    rows = [m.decode(line) for line in raw.splitlines()]
    if not bad:
        m.require(
            len(rows) == 1
            and rows[0].get("status") == "verified"
            and rows[0].get("path") == "probe.spx",
            "SEMAPRAX control",
        )
        return []
    source, target = case["semaprax"], case["target"]
    start = source.index(target)
    end = start + len(target)
    m.require(
        all(
            type(row) is dict and row.get("severity") in ("error", "warning")
            for row in rows
        ),
        "SEMAPRAX rows",
    )
    matches = [
        row
        for row in rows
        if row.get("code") == "SPX-P104"
        and row.get("severity") == "error"
        and row.get("path") == "probe.spx"
        and type(row.get("location")) is dict
        and type(row["location"].get("start")) is int
        and type(row["location"].get("end")) is int
        and row["location"]["start"] < end
        and start < row["location"]["end"]
        and type(row.get("help")) is str
        and case["hint"] in row["help"]
    ]
    m.require(len(matches) == 1, "SEMAPRAX intended error or hint missing")
    return rows


def observe(compiler, ailang, scratch):
    paths = {
        "compiler": compiler,
        "ailang": ailang,
        "driver": Path(__file__),
        "declarations": Path(d.__file__),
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
        rc, version, err = d.invoke([ailang, "--version"], work, env)
        m.require(
            rc == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "AILANG version",
        )
        for case in fixtures():
            ail, spx = case["ailang"], case["semaprax"]
            (work / "probe.ail").write_bytes(ail)
            (work / "probe.spx").write_bytes(spx)
            ar, aw, ae = d.invoke([ailang, "check", "--json", "probe.ail"], work, env)
            sr, sw, se = d.invoke([compiler, "check", "probe.spx", "--json"], work, env)
            ad = validate_ailang(ar, aw, ae, case)
            rows = validate_spx(sr, sw, se, case)
            m.require(
                (work / "probe.ail").read_bytes() == ail
                and (work / "probe.spx").read_bytes() == spx,
                "source drift",
            )
            results.append(
                {
                    "case": case["case"],
                    "invalid": case["bad"],
                    "ailang": {
                        "source": m.sha(ail),
                        "response": m.cost(counter, aw),
                        "error_count": ad["error_count"],
                        "first_hint": next(
                            (
                                r.get("suggestion")
                                for r in ad["errors"]
                                if r.get("suggestion")
                            ),
                            None,
                        ),
                        "embedded_errors": sum(
                            len(
                                re.findall(
                                    r"^PAR_[A-Z_]+ at probe\.ail:", e["message"], re.M
                                )
                            )
                            for e in ad["errors"]
                        ),
                        "text_suggestions": [
                            line.removeprefix("Suggestion: ")
                            for e in ad["errors"]
                            for line in e["message"].splitlines()
                            if line.startswith("Suggestion: ")
                        ],
                        "errors": ad["errors"],
                    },
                    "semaprax": {
                        "source": m.sha(spx),
                        "response": m.cost(counter, sw),
                        "error_count": sum(r["severity"] == "error" for r in rows),
                        "first_hint": next(
                            (r.get("help") for r in rows if r.get("help")), None
                        ),
                        "diagnostics": rows,
                    },
                }
            )
    m.require(pins == {k: m.file_sha(v) for k, v in paths.items()}, "tool drift")
    return {
        "schema": "semaprax.ailang-dialect.v1",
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
