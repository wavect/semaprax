"""Replay expected first-failure paths in the interpreter, native C and Core Wasm."""

import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile

import tiktoken

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from costs import compare  # noqa: E402
import generate as g  # noqa: E402

ROOT = HERE.parents[1]
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()
SCHEMA = (HERE / "envelope.json").read_bytes()
ID = "/$defs/id~1~0/"
P = "/properties/"
# Expectations written independently from lowering and from generated code IDs.
CASES = [
    ('{"ids":[0]}', "ok", ""),
    ('{"ids":[-9,3e0],"flag":null}', "ok", ""),
    (r'{"\u0069ds":[9007199254740993.0],"label":"\ud83d\ude00x"}', "ok", ""),
    ('{"ids":[-0.00e1000],"meta":{"":6},"label":"😅"}', "ok", ""),
    ('{"ids":[0],"other":1.5,"flag":false}', "ok", ""),
    ('{"ids":[0],"ambiguous":true}', "ok", ""),
    ('{"ids":[0],"ambiguous":1}', "oneOf", P + "ambiguous/oneOf"),
    ('{"ids":[0],"other":null}', "not", P + "other/allOf/1/not"),
    ('{"ids":[0],"other":true}', "anyOf", P + "other/allOf/2/anyOf"),
    ('{"ids":[0],"stop":false}', "false", P + "stop"),
    ('{"ids":[0],"flag":0}', "oneOf", P + "flag/oneOf"),
    ('{"ids":[0],"meta":{}}', "required", P + "meta/required/0"),
    (
        '{"ids":[0],"meta":{"x":1}}',
        "additionalProperties",
        P + "meta/additionalProperties",
    ),
    ('{"ids":[0],"label":""}', "minLength", P + "label/minLength"),
    ('{"ids":[0],"label":"éx"}', "maxLength", P + "label/maxLength"),
    (
        '{"ids":[0],"label":"x","flag":true,"other":2}',
        "maxProperties",
        "/maxProperties",
    ),
    ('{"ids":[]}', "minItems", P + "ids/minItems"),
    ('{"ids":[0,3,6]}', "maxItems", P + "ids/maxItems"),
    ('{"ids":[1.0000000000000001]}', "integer", ID + "type"),
    ('{"ids":[3e-1000000000]}', "integer", ID + "type"),
    ('{"ids":[0,9223372036854775808]}', "integer", ID + "type"),
    ('{"ids":[-9223372036854775808]}', "exclusiveMinimum", ID + "exclusiveMinimum"),
    ('{"ids":[9007199254740994]}', "exclusiveMaximum", ID + "exclusiveMaximum"),
    ('{"ids":[4],"alien":0}', "multipleOf", ID + "multipleOf"),
    ('{"alien":1,"ids":[false]}', "additionalProperties", "/additionalProperties"),
    ('{"ids":[false]}', "type", ID + "type"),
    ('{"ids":{}}', "type", P + "ids/type"),
    ("[]", "type", "/type"),
    ("{}", "required", "/required/0"),
    ('{"ids":[0]}x', "document", ""),
    (r'{"ids":[0],"\u0069ds":[]}', "document", ""),
    (r'{"other":{"x":0,"x":1}}', "document", ""),
    (r'{"ids":[0],"label":"\ud800"}', "document", ""),
    ('{"ids":[99],', "document", ""),
    ('{"ids":[0],"action":9007199254740993e0,"label":"x"}', "ok", ""),
    (r'{"ids":[0],"action":"\ud83c\udf3f","label":"x"}', "ok", ""),
    ('{"ids":[0],"action":null,"label":"x"}', "ok", ""),
    ('{"ids":[0],"action":1,"label":"x"}', "enum", P + "action/enum"),
    ('{"ids":[0],"action":9007199254740992.0,"label":"x"}', "enum", P + "action/enum"),
    (
        r'{"ids":[0],"\u0061ction":"go"}',
        "dependentRequired",
        "/dependentRequired/action/0",
    ),
    ('{"ids":[0],"signed":-9223372036854775808.0,"flag":true}', "ok", ""),
    ('{"ids":[0],"signed":-9223372036854775807}', "const", P + "signed/const"),
    (
        '{"ids":[0],"signed":-9223372036854775808}',
        "required",
        "/dependentSchemas/signed/required/0",
    ),
    ('{"ids":[0],"mode":true}', "ok", ""),
    ('{"ids":[0],"mode":false}', "const", P + "mode/then/const"),
    ('{"ids":[0],"mode":"auto"}', "ok", ""),
    ('{"ids":[0],"mode":1}', "const", P + "mode/else/const"),
    ('{"ids":[0],"quiet":0,"more":"x"}', "ok", ""),
    ('{"ids":[0],"quiet":""}', "ok", ""),
    ('{"ids":[0],"more":0}', "false", P + "more/else"),
    ('{"ids":[0],"tuple":["x"]}', "ok", ""),
    ('{"ids":[0],"tuple":["x",true,1e1]}', "ok", ""),
    ('{"ids":[0],"tuple":["x",false,null]}', "type", P + "tuple/items/type"),
    ('{"ids":[0],"tuple":[0]}', "type", P + "tuple/prefixItems/0/type"),
    ('{"ids":[0],"tuple":[]}', "contains", P + "tuple/contains"),
    ('{"ids":[0],"hits":[]}', "ok", ""),
    ('{"ids":[0],"hits":[true,1]}', "ok", ""),
    ('{"ids":[0],"hits":[1,1.0]}', "maxContains", P + "hits/maxContains"),
    ('{"ids":[0],"needed":[3]}', "minContains", P + "needed/minContains"),
    ('{"ids":[0],"needed":[3,3]}', "ok", ""),
]


def run(*args, cwd=None):
    p = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=100)
    if p.returncode:
        raise AssertionError((args, p.returncode, p.stdout[-512:], p.stderr[-2000:]))
    return p.stdout


def entry(rows, cases=CASES):
    source = g.PREAMBLE
    calls = []
    codes = []
    for i, (text, rule, path) in enumerate(cases):
        code = rows.index([rule, path])
        codes.append(code)
        data = ", ".join(f"{n}u8" for n in text.encode())
        calls.append(f"case{i}()")
        source += f"""@id("schema.app.case{i}")
fn case{i}() -> i64
{{
    let data = [{data}];
    let input = array_as_slice(data);
    if validate(input) == {code} {{ 0 }} else {{ {i + 1} }}
}}

"""
    source += (
        '@id("schema.app.main")\nfn main() -> i64\n{\n' + " + ".join(calls) + "\n}\n"
    )
    return source, codes


def verify(work):
    source, report = g.compile_module(SCHEMA, SPX, work)
    app = work / "app"
    main, codes = entry(report["errors"])
    (app / "src/app.spx").write_text(main, encoding="utf-8")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    assert (app / "src/validator.spx").read_bytes() == source
    graph = json.loads(run(SPX, "query", app, "--id", "schema.generated.", "--json"))
    rows = {r["id"]: r for r in graph["matches"]}
    assert graph["schema"] == "semaprax.project-query.v1"
    assert all(r["persistent"] and not r["effects"] for r in rows.values())
    top = rows["schema.generated.validate"]
    assert "input: borrow Slice<u8>" in top["signature"]
    assert "std.data.json.scan.strict_end" in top["calls"]
    assert any("json.exact.read" in r["calls"] for r in rows.values())
    assert "project tests passed" in run(SPX, "test", app)
    for target, driver in (
        ("emit", ROOT / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs"),
        ("steps", HERE / "steps.rs"),
    ):
        run(
            "rustc",
            "--edition=2021",
            "-L",
            f"dependency={LIB.parent}",
            "--extern",
            f"semaprax={LIB}",
            driver,
            "-o",
            work / target,
        )
    run(work / "emit", cwd=work)
    run("cc", "-std=c11", "-O1", "entry.c", "-lm", "-o", "native", cwd=work)
    assert run(work / "native") == "0\n"
    run("node", ROOT / "examples/json-pointer/wasm.mjs", work / "entry.wasm")

    # Use the same entry cases in independently metered Project invocations.
    # The control changes only first-byte dispatch, retaining key_eq and all checks.
    plain, n = re.subn(rb"prefix == -?[0-9]+ && key_eq", b"key_eq", source)
    assert n >= 2
    plain, m = re.subn(
        rb"let prefix = match byte_get\(input, cursor \+ 1usize\).*?; let hit0",
        b"let hit0",
        plain,
    )
    assert m >= 1
    steps = []
    for start in range(0, len(CASES), 10):
        group = CASES[start : start + 10]
        body, _ = entry(report["errors"], group)
        (app / "src/app.spx").write_text(body, encoding="utf-8")
        (app / "src/validator.spx").write_bytes(source)
        run(SPX, "fmt", app)
        assert (app / "src/validator.spx").read_bytes() == source
        used = int(run(work / "steps", cwd=work))
        (app / "src/validator.spx").write_bytes(plain)
        run(SPX, "fmt", app)
        control = int(run(work / "steps", cwd=work))
        steps.append(
            dict(start=start, count=len(group), optimized=used, control=control)
        )
    assert sum(x["optimized"] for x in steps) < sum(x["control"] for x in steps)

    def cost(raw):
        return dict(
            bytes=len(raw),
            **{
                name: len(enc.encode_ordinary(raw.decode()))
                for name, enc in encodings.items()
            },
        )

    assert tiktoken.__version__ == "0.12.0"
    encodings = {
        name: tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")
    }
    expanded = b"".join(
        g.encode(g.explain(report, report["binding"], i)) for i in codes
    )
    compact = b"".join(g.encode(i) for i in codes)
    metrics = dict(
        steps=steps,
        inputs=g.digest(g.encode(CASES)),
        binding=report["binding"],
        cases=len(codes),
        codes=codes,
        outputs=g.digest(expanded),
        setup=cost(g.encode(report)),
        schema=cost(SCHEMA),
        source=cost(source),
        compact=cost(compact),
        expanded=cost(expanded),
    )
    metrics["reuse"] = compare(metrics)
    table = g.pack(report)
    assert g.unpack(table, report["binding"]) == report
    metrics["table"] = cost(table)
    metrics["tableReuse"] = compare(metrics | dict(setup=metrics["table"]))
    assert all(row["firstCheaperBatch"] == 1 for row in metrics["tableReuse"].values())
    return g.encode(metrics)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as root:
        receipt = verify(Path(root))
    if args.verify and args.verify.read_bytes() != receipt:
        raise SystemExit("capture drift")
    sys.stdout.buffer.write(receipt)
