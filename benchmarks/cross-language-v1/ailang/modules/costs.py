"""Measure complete checked multi-module neighborhood request and response costs."""

import argparse
import base64
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "module_outline_measure", HERE.parent / "outline" / "measure.py"
)
o = importlib.util.module_from_spec(spec)
spec.loader.exec_module(o)
e, m, r = o.e, o.m, o.r
require = m.require
ROOT = e.ROOT
sys.path.insert(0, str(ROOT / "scripts/editor_lsp"))
import module_context
import modules
from wire import compact, decode


def fixture(padding):
    require(type(padding) is int and padding in (0, 32), "invalid padding")
    helper = ["module helper;\n", '@id("lib.score") fn score(x: i64) -> i64 { x }\n']
    helper.extend(
        f'@id("lib.pad{i}") fn pad{i}() -> i64 {{ {i} }}\n' for i in range(padding)
    )
    main = (
        'module probe;\nuse function @id("lib.score") from helper as compute;\n'
        '@id("app.main") fn main() -> i64 { compute(1) + compute(2) }\n'
    )
    return ["".join(helper).encode(), main.encode()]


def validate(sources, padding, request, raw, output):
    require(sources == fixture(padding), "fixture drift")
    require(
        request == compact({"modules": [s.decode() for s in sources]}), "request drift"
    )
    require(
        raw.endswith(b"\n")
        and raw.count(b"\n") == 1
        and output.endswith(b"\n")
        and output.count(b"\n") == 1,
        "invalid framing",
    )
    report = modules.validate(sources, request, decode(raw))
    require(isinstance(report, dict), "compiler refused modules")
    expected_names = (
        [("lib.score", "score", 0)]
        + [(f"lib.pad{i}", f"pad{i}", 0) for i in range(padding)]
        + [("app.main", "main", 1)]
    )
    functions = report["functions"]
    require(
        [(f["id"], f["name"], f["doc"]) for f in functions] == expected_names,
        "function inventory drift",
    )
    for row in functions:
        name = row["name"].encode()
        needle = b"fn " + name + b"("
        require(sources[row["doc"]].count(needle) == 1, "declaration drift")
        start = sources[row["doc"]].index(needle) + 3
        require(
            (row["name_start"], row["name_end"]) == (start, start + len(name)),
            "function location drift",
        )
    source = sources[1]
    starts = [source.index(b"compute(1)"), source.index(b"compute(2)")]
    expected_calls = [
        {
            "doc": 1,
            "caller": "app.main",
            "target": "lib.score",
            "name": "compute",
            "start": start,
            "end": start + 7,
        }
        for start in starts
    ]
    alias = source.index(b"as compute") + len(b"as ")
    expected_imports = [
        {
            "doc": 1,
            "target": "lib.score",
            "name": "compute",
            "start": alias,
            "end": alias + 7,
        }
    ]
    require(
        report["calls"] == expected_calls and report["imports"] == expected_imports,
        "edge inventory drift",
    )
    selected = [functions[0], functions[-1]]

    def binding(data):
        return (
            base64.urlsafe_b64encode(bytes.fromhex(m.sha(data).split(":")[1]))
            .decode()
            .rstrip("=")
        )

    expected_output = [
        "semaprax.compact-modules-neighborhood.v1",
        binding(request),
        [binding(s) for s in sources],
        [
            [
                f[k]
                for k in ("doc", "id", "name", "start", "end", "name_start", "name_end")
            ]
            for f in selected
        ],
        [[1, 1, 0, "compute", start, start + 7] for start in starts],
        [[1, 0, "compute", alias, alias + 7]],
    ]
    require(decode(output) == expected_output, "compact neighborhood drift")
    return report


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
        "counter": HERE.parents[1] / "kodo/measure_source.py",
        "token_reference": HERE.parent / "transfer/local.json",
    }
    for name in (
        "actions",
        "positions",
        "projection",
        "wire",
        "modules",
        "module_context",
    ):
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
        for padding in (0, 32):
            sources = fixture(padding)
            request = compact({"modules": [s.decode() for s in sources]})
            rc, raw = r.resident.invoke(
                [str(compiler), "check", "--session-json", "--editor-json"],
                request + b"\n",
                Path(root),
                module_context.LIMIT,
            )
            require(rc == 0, "compiler refused modules")
            report = modules.validate(sources, request, decode(raw))
            require(report is not None, "compiler refused modules")
            output = module_context.encode(
                sources, request, report, "lib.score", module_context.LIMIT
            )
            validate(sources, padding, request, raw, output)
            cases.append(
                {
                    "padding": padding,
                    "input": charge(counter, request + b"\n"),
                    "compiler": charge(counter, raw),
                    "neighborhood": charge(counter, output),
                    "function_count": len(report["functions"]),
                    "call_count": len(report["calls"]),
                    "import_count": len(report["imports"]),
                }
            )
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return {
        "schema": "semaprax.module-neighborhood-cost.v1",
        "tools": pins,
        "tokenizers": identities,
        "cases": cases,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
