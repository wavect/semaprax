"""Replay indexed diagnostic expectations on interpreter, native C and Wasm."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import diagnostic_cases as probes  # noqa: E402
from verify import g, ROOT, SPX, run  # noqa: E402
from verify_extended import drivers, cost  # noqa: E402
from diagnostics import packet, expand  # noqa: E402
from diagnostic_batch import batch, expand_batch  # noqa: E402
from responses import sparse  # noqa: E402


def transfer(report, recorded):
    """Cost only the results checked by the generated application."""
    binding = report["binding"]
    table = g.pack(report)
    assert g.unpack(table, binding) == report
    documents, results, rendered, packets, first = [], [], [], [], []
    for row in recorded:
        doc = row["input"].encode("utf-8")
        words = row["expected_words"] + [0]
        raw = packet(report, doc, words)
        display = expand(raw, report, binding, doc)
        parsed = json.loads(display)
        assert not parsed["truncated"]
        actual = [
            (e["keyword"], e["schemaPath"], e["offset"], e["instancePath"])
            for e in parsed["errors"]
        ]
        expected = [
            (e["rule"], e["schema_pointer"], e["byte_position"], e["instance_path"])
            for e in row["expected"]
        ]
        assert actual == expected, (actual, expected)
        documents.append(doc)
        results.append(words)
        first.append(words[0] if words[0] < 3 else words[0] // 4096)
        packets.append(raw)
        rendered.append(display)
    grouped = batch(report, documents, results)
    full = b"".join(rendered)
    assert expand_batch(grouped, report, binding, documents) == full
    return dict(
        table=cost(table),
        first_sparse=cost(sparse(report, first)),
        expanded=cost(full),
        indexed=cost(g.encode(results)),
        individual=cost(b"".join(packets)),
        grouped=cost(grouped),
        output=g.digest(full),
        packet=g.digest(grouped),
    )


def entry(rows, cases):
    source = (
        g.PREAMBLE
        + 'use function @id("schema.generated.diagnose") from schema.generated as diagnose;\n\n'
    )
    calls = []
    recorded = []
    for i, (text, expected) in enumerate(cases):
        words = []
        for rule, pointer, position, path in expected:
            code = rows.index([rule, pointer])
            words.append(code if code < 3 else code * 4096 + position)
        first = rows.index(list(expected[0][:2])) if expected else 0
        data = ", ".join(f"{b}u8" for b in text.encode())
        checks = [f"validate(input) == {first}"]
        checks += [
            f"diagnose(input, {j}) == {word}" for j, word in enumerate(words + [0])
        ]
        checks += ["diagnose(input, -1) == -1", "diagnose(input, 65) == -1"]
        source += f"""@id("schema.app.case{i}")
fn case{i}() -> i64
{{
    let data = [{data}];
    let input = array_as_slice(data);
    if {" && ".join(checks)} {{ 0 }} else {{ {i + 1} }}
}}

"""
        calls.append(f"case{i}()")
        recorded.append(
            dict(
                input=text,
                expected=[
                    dict(rule=r, schema_pointer=p, byte_position=b, instance_path=x)
                    for r, p, b, x in expected
                ],
                expected_words=words,
            )
        )
    source += (
        '@id("schema.app.main")\nfn main() -> i64\n{\n' + " + ".join(calls) + "\n}\n"
    )
    return source, recorded


def measure(base, name):
    schema, cases = probes.GROUPS[name]
    work = base / name
    source, report = g.compile_module(g.encode(schema), SPX, work, diagnostics=True)
    assert report["protocol"] == "semaprax.schema.v5"
    app = work / "app"
    main, recorded = entry(report["errors"], cases)
    (app / "src/app.spx").write_text(main, encoding="utf-8")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    assert (app / "src/validator.spx").read_bytes() == source
    query = json.loads(run(SPX, "query", app, "--id", "schema.generated.", "--json"))
    rows = {r["id"]: r for r in query["matches"]}
    assert query["schema"] == "semaprax.project-query.v1"
    assert all(r["persistent"] and not r["effects"] for r in rows.values())
    # Project query tracks imported calls. Check the same-module delegation
    # directly in canonical source and its first-code behavior at runtime.
    assert "schema.generated.validate" in rows
    assert (
        b"let word = diagnose(input, 0);"
        in source.split(b'@id("schema.generated.validate")')[1]
    )
    assert "std.data.json.scan.strict_end" in rows["schema.generated.diagnose"]["calls"]
    assert "json.decimal.within_domain" in rows["schema.generated.diagnose"]["calls"]
    assert "project tests passed" in run(SPX, "test", app)
    steps = int(run(base / "steps", cwd=work))
    run(base / "emit", cwd=work)
    run("cc", "-std=c11", "-O1", "entry.c", "-lm", "-o", "native", cwd=work)
    assert run(work / "native") == "0\n"
    run("node", ROOT / "examples/json-pointer/wasm.mjs", work / "entry.wasm")
    return dict(
        report=report, cases=recorded, steps=steps, transfer=transfer(report, recorded)
    )


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--group", choices=list(probes.GROUPS))
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    if not args.scratch.is_absolute() or not args.scratch.is_dir():
        parser.error("use an existing absolute scratch directory")
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve()) as directory:
        base = Path(directory)
        drivers(base)
        result = {
            name: measure(base, name)
            for name in ([args.group] if args.group else probes.GROUPS)
        }
    if args.verify:
        expected = args.verify.read_bytes()
        if args.group:
            expected = g.encode({args.group: json.loads(expected)[args.group]})
        if g.encode(result) != expected:
            raise SystemExit("capture drift")
    sys.stdout.buffer.write(g.encode(result))


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("assertions required")
    main()
