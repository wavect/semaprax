"""Verify fixed runtime diagnostics against hand-authored cross-backend cases."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_runtime  # noqa: E402
import runtime_plan  # noqa: E402
import re2_compiler  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SCHEMA = b"""{"type":"object","properties":{"limit":{"type":"number","maximum":9007199254740992},"name":{"type":"string","minLength":1},"items":{"type":"array","items":{"type":"integer"}}},"required":["limit","name","items"]}"""
CASES = [
    (
        b'{"limit":9007199254740993,"name":"","items":[1,"x"]}',
        [
            ("maximum", "/properties/limit/maximum", 9),
            ("minLength", "/properties/name/minLength", 33),
            ("type", "/properties/items/items/type", 47),
        ],
    ),
    (b'{"limit":9007199254740992,"name":"ok","items":[1,2]}', []),
    (
        b'{"limit":0,"name":"ok","items":[1,2.5]}',
        [("integer", "/properties/items/items/type", 34)],
    ),
    (b'{"limit":', [("document", "", 0)]),
]


COVERAGE = b'{"patternProperties":{"^x":{"pattern":"^a"}},"properties":{"a":{"contains":{"type":"integer"},"unevaluatedItems":false}},"unevaluatedProperties":false}'
COVERAGE_CASES = [
    (b'{"x":"apple","a":[1,2]}', []),
    (
        b'{"x":"bad","xx":"bad"}',
        [
            ("pattern", "/patternProperties/^x/pattern", 5),
            ("pattern", "/patternProperties/^x/pattern", 16),
        ],
    ),
    (b'{"a":[1,true]}', [("false", "/properties/a/unevaluatedItems", 8)]),
    (b'{"z":0}', [("false", "/unevaluatedProperties", 5)]),
]


REGEX = rb'{"pattern":"(?i)\\bk\\b"}'
REGEX_CASES = [
    (b'"K"', []),
    # Case folding matches the Kelvin sign, but ASCII word boundaries
    # still classify that scalar as non-word.
    (rb'"a \u212a!"', [("pattern", "/pattern", 0)]),
    (rb'"a\u212az"', []),
    (b'  "sky"', [("pattern", "/pattern", 2)]),
    (b'"k_"', [("pattern", "/pattern", 0)]),
]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def invoke(work, *args):
    result = subprocess.run(
        [str(x) for x in args], cwd=work, capture_output=True, timeout=120
    )
    if result.returncode:
        raise RuntimeError(
            f"command failed: {args!r}\n{result.stdout.decode(errors='replace')}\n{result.stderr.decode(errors='replace')}"
        )
    return result.stdout


def array(data):
    return ", ".join(f"{value}u8" for value in data)


def entry(plan, rows, documents=CASES):
    source = 'module schema.app;\nuse function @id("schema.runtime.diagnose") from schema.runtime as diagnose;\n\n'
    evidence = []
    for i, (document, expected) in enumerate(documents):
        words = []
        for keyword, path, position in expected:
            code = rows.index([keyword, path])
            words.append(code if code < 3 else code * 4096 + position)
        checks = [
            f"diagnose(plan, input, {j}) == {value}"
            for j, value in enumerate(words + [0])
        ]
        checks += ["diagnose(plan, input, -1) == -1", "diagnose(plan, input, 65) == -1"]
        source += f"""@id("schema.app.case{i}")
fn case{i}() -> i64
{{
    let code = [{array(plan)}];
    let data = [{array(document)}];
    let plan = array_as_slice(code);
    let input = array_as_slice(data);
    if {" && ".join(checks)} {{ 0 }} else {{ {i + 1} }}
}}

"""
        evidence.append(
            dict(
                input=document.decode(),
                expected=[dict(keyword=k, path=p, offset=o) for k, p, o in expected],
                words=words,
            )
        )
    source += (
        '@id("schema.app.main")\nfn main() -> i64\n{\n    '
        + " + ".join(f"case{i}()" for i in range(len(CASES)))
        + "\n}\n"
    )
    return source.encode(), evidence


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("compiler", "emitter", "cc", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--coverage", action="store_true")
    re2_compiler.add_arguments(parser)
    args = parser.parse_args()
    if not all(p.is_absolute() for p in vars(args).values() if isinstance(p, Path)):
        parser.error("all paths must be absolute")
    if not args.scratch.is_dir() or not all(
        p.is_file() for p in (args.compiler, args.emitter, args.cc, args.node)
    ):
        parser.error("scratch must be a directory and tools must be files")
    compiler = re2_compiler.from_arguments(args)
    if compiler is not None and args.coverage:
        parser.error("run --coverage and the RE2 cases separately")
    if compiler is not None:
        schema, documents = REGEX, REGEX_CASES
    elif args.coverage:
        schema, documents = COVERAGE, COVERAGE_CASES
    else:
        schema, documents = SCHEMA, CASES
    plan, rows = runtime_plan.lower(schema, compiler)
    source, cases = entry(plan, rows, documents)
    with tempfile.TemporaryDirectory(dir=args.scratch) as directory:
        work = Path(directory)
        original = build_runtime.RUNTIME.read_bytes()
        app = build_runtime.project(work, args.compiler, entry=source)
        assert (app / "src/runtime.spx").read_bytes() == original, (
            "runtime is not canonical"
        )
        invoke(work, args.compiler, "fmt", app, "--check")
        query = json.loads(
            invoke(
                work, args.compiler, "query", app, "--id", "schema.runtime.", "--json"
            )
        )
        assert query["schema"] == "semaprax.project-query.v1"
        matches = {row["id"]: row for row in query["matches"]}
        assert "schema.runtime.diagnose" in matches
        assert all(row["persistent"] and not row["effects"] for row in matches.values())
        assert {"std.data.json.scan.strict_end", "json.decimal.within_domain"} <= set(
            matches["schema.runtime.diagnose"]["calls"]
        )
        assert invoke(work, args.compiler, "run", app).strip() == b"0"
        invoke(work, args.emitter)
        invoke(work, args.cc, "-std=c11", "-O1", "entry.c", "-lm", "-o", "native")
        assert invoke(work, work / "native").strip() == b"0"
        invoke(
            work,
            args.node,
            ROOT / "examples/json-pointer/wasm.mjs",
            work / "entry.wasm",
        )
    print(
        json.dumps(
            dict(
                schema_sha256=digest(schema),
                re2_pin=args.re2_pin,
                plan_sha256=digest(plan),
                runtime_sha256=digest(original),
                rows=rows,
                cases=cases,
                backends=["interpreter", "native", "wasm"],
                query_ids=sorted(matches),
            ),
            sort_keys=True,
            separators=(",", ":"),
        )
    )


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    main()
