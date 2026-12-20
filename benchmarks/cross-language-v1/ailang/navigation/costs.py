"""Measure source, checked call-site inventory and compact neighborhood costs."""

import argparse
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "outline_measure", HERE.parent / "outline" / "measure.py"
)
o = importlib.util.module_from_spec(spec)
spec.loader.exec_module(o)
e, m, r = o.e, o.m, o.r
require = m.require
ROOT = e.ROOT
sys.path.insert(0, str(ROOT / "scripts/editor_lsp"))
import neighborhood
import navigation
from wire import decode


def fixture(padding):
    require(type(padding) is int and padding in (0, 32), "invalid padding")
    rows = ["module probe;\n", '@id("probe.score") fn score(x: i64) -> i64 { x }\n']
    rows.extend(
        f'@id("probe.pad{i}") fn pad{i}() -> i64 {{ {i} }}\n' for i in range(padding)
    )
    rows.append('@id("app.main") fn main() -> i64 { score(1) + score(2) }\n')
    return "".join(rows).encode()


def expected(source, padding):
    """Independent fixture-specific inventory and source token locations."""
    names = (
        [("probe.score", "score")]
        + [(f"probe.pad{i}", f"pad{i}") for i in range(padding)]
        + [("app.main", "main")]
    )
    functions = []
    for ident, name in names:
        token = b"fn " + name.encode() + b"("
        require(source.count(token) == 1, "fixture declaration drift")
        start = source.index(token) + 3
        functions.append(
            {"id": ident, "name": name, "start": start, "end": start + len(name)}
        )
    main_start = functions[-1]["start"]
    call_start = source.index(b"score(1)", main_start)
    second = source.index(b"score(2)", call_start + 1)
    calls = [
        {"caller": "app.main", "target": "probe.score", "start": x, "end": x + 5}
        for x in (call_start, second)
    ]
    return {"functions": functions, "calls": calls}


def exact(a, b):
    if type(a) is not type(b):
        return False
    if type(a) is dict:
        return a.keys() == b.keys() and all(exact(a[k], b[k]) for k in a)
    if type(a) is list:
        return len(a) == len(b) and all(exact(x, y) for x, y in zip(a, b))
    return a == b


def validate(source, padding, raw, compact):
    require(
        raw.endswith(b"\n")
        and raw.count(b"\n") == 1
        and compact.endswith(b"\n")
        and compact.count(b"\n") == 1,
        "invalid framing",
    )
    doc = decode(raw)
    require(
        type(doc) is dict
        and set(doc) == {"schema", "operation", "source_sha256", "projection"}
        and doc["schema"] == "semaprax.editor-buffer.v1"
        and doc["operation"] == "symbols"
        and doc["source_sha256"] == m.sha(source),
        "compiler envelope drift",
    )
    expected_sites = expected(source, padding)
    require(exact(doc["projection"], expected_sites), "compiler inventory drift")
    functions = expected_sites["functions"]
    calls = expected_sites["calls"]
    expected_compact = [
        "semaprax.compact-call-neighborhood.v1",
        m.sha(source),
        [
            [f["id"], f["name"], f["start"], f["end"]]
            for f in (functions[0], functions[-1])
        ],
        [[1, 0, c["start"], c["end"]] for c in calls],
    ]
    require(exact(decode(compact), expected_compact), "compact neighborhood drift")
    return doc["projection"]


def charge(counter, data):
    return {
        "bytes": len(data),
        "sha256": m.sha(data),
        **{name: counter.count(data, name) for name in m.PINNED_TOKENIZERS},
    }


def run(compiler, scratch):
    r.resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        "outline": Path(o.__file__).resolve(),
        "editor": Path(e.__file__).resolve(),
        "session": Path(m.__file__).resolve(),
        "ladder": Path(m.ladder.__file__).resolve(),
        "resident": Path(r.resident.__file__).resolve(),
        "neighborhood": Path(neighborhood.__file__).resolve(),
        "navigation": Path(navigation.__file__).resolve(),
        "counter": HERE.parents[1] / "kodo/measure_source.py",
        "token_reference": HERE.parent / "transfer/local.json",
    }
    for name in ("actions", "positions", "projection", "wire"):
        files[name] = ROOT / "scripts/editor_lsp" / (name + ".py")
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities)
        and identities
        == json.loads(files["token_reference"].read_bytes())["tokenizers"],
        "tokenizer identity drift",
    )
    cases = []
    with e.directory(scratch) as root:
        work = Path(root)
        for padding in (0, 32):
            source = fixture(padding)
            rc, raw = r.resident.invoke(
                [str(compiler), "editor-buffer", "symbols"],
                source,
                work,
                navigation._LIMIT,
            )
            require(rc == 0, "compiler refused symbols")
            doc = decode(raw)
            report = doc["projection"]
            compact = neighborhood.encode(
                source, report, "probe.score", neighborhood.LIMIT
            )
            validate(source, padding, raw, compact)
            cases.append(
                {
                    "padding": padding,
                    "source": charge(counter, source),
                    "symbols": charge(counter, raw),
                    "neighborhood": charge(counter, compact),
                    "function_count": len(report["functions"]),
                    "call_count": len(report["calls"]),
                }
            )
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return {
        "schema": "semaprax.navigation-cost.v1",
        "tools": pins,
        "tokenizers": identities,
        "cases": cases,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
