"""Replay extended validators through the interpreter, native C and Core Wasm."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

import tiktoken

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import responses  # noqa: E402
import extended_cases as probes  # noqa: E402
from verify import g, ROOT, LIB, SPX, run, entry, compare  # noqa: E402

GROUPS = {
    "scale": probes.workload,
    "members": probes.mixed,
    "coverage": probes.coverage,
    "coverage-reference": probes.coverage_reference,
    "coverage-chain": probes.coverage_chain,
    "regex": probes.release,
    "letters": lambda: probes.release(True),
}


def drivers(work):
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


def cost(raw):
    assert tiktoken.__version__ == "0.12.0"
    return dict(
        bytes=len(raw),
        **{
            name: len(tiktoken.get_encoding(name).encode_ordinary(raw.decode()))
            for name in ("cl100k_base", "o200k_base")
        },
    )


def measure(base, name):
    work = base / name
    schema, cases = GROUPS[name]()
    raw = g.encode(schema)
    metrics = measure_cases(base, work, raw, cases)
    if name == "scale":
        assert metrics["shared"] > 0
        assert all(
            metrics["sparse"][key] < value for key, value in metrics["expanded"].items()
        )
        metrics["histogram"] = probes.scale.histogram(schema)
    return metrics


def measure_cases(
    base, work, raw, cases, *, structural=False, annotations=False, packets=None
):
    profile_name = (
        "annotations" if annotations else "structural" if structural else "extended"
    )
    mode = {profile_name: True}
    profile = g.Schema(raw, **mode)
    generator = g.Generator(profile)
    generator.source()
    source, report = g.compile_module(raw, SPX, work, **mode)
    assert report["protocol"] == (
        "semaprax.schema.v4"
        if annotations
        else "semaprax.schema.v3"
        if structural
        else "semaprax.schema.v2"
    )
    assert report["errors"] == generator.rows
    table = g.pack(report)
    assert g.unpack(table, report["binding"]) == report
    app = work / "app"
    main, codes = entry(report["errors"], cases)
    (app / "src/app.spx").write_text(main, encoding="utf-8")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    assert (app / "src/validator.spx").read_bytes() == source
    query = json.loads(run(SPX, "query", app, "--id", "schema.generated.", "--json"))
    rows = {r["id"]: r for r in query["matches"]}
    assert query["schema"] == "semaprax.project-query.v1"
    assert all(r["persistent"] and not r["effects"] for r in rows.values())
    assert "std.data.json.scan.strict_end" in rows["schema.generated.validate"]["calls"]
    assert "project tests passed" in run(SPX, "test", app)
    steps = int(run(base / "steps", cwd=work))
    run(base / "emit", cwd=work)
    run("cc", "-std=c11", "-O1", "entry.c", "-lm", "-o", "native", cwd=work)
    assert run(work / "native") == "0\n"
    run("node", ROOT / "examples/json-pointer/wasm.mjs", work / "entry.wasm")
    expanded = b"".join(
        g.encode(g.explain(report, report["binding"], i)) for i in codes
    )
    compact = b"".join(g.encode(i) for i in codes)
    sparse = responses.sparse(report, codes)
    assert responses.expand(sparse, report["binding"]) == expanded
    assert responses.expand(sparse, report["binding"], report) == expanded
    if packets is not None:
        packets.append((report, sparse))
    metrics = dict(
        sparse=cost(sparse),
        steps=steps,
        inputs=g.digest(g.encode(cases)),
        binding=report["binding"],
        cases=len(cases),
        codes=codes,
        outputs=g.digest(expanded),
        setup=cost(g.encode(report)),
        schema=cost(raw),
        source=cost(source),
        table=cost(table),
        compact=cost(compact),
        expanded=cost(expanded),
        nodes=len(profile.nodes),
        shared=len(generator.shared),
        patterns=len(profile.patterns),
        errors=len(report["errors"]),
    )
    metrics["reuse"] = compare(metrics | dict(setup=metrics["table"]))
    if profile.structural:
        assert (
            "json.decimal.within_domain" in rows["schema.generated.validate"]["calls"]
        )
        metrics["support"] = {
            name: cost((app / "src" / name).read_bytes())
            for name in (*g.SUPPORT, "exact.spx")
        }
    return metrics


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--group", choices=list(GROUPS))
    args = parser.parse_args()
    groups = [args.group] if args.group else GROUPS
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as root:
        work = Path(root)
        drivers(work)
        result = {name: measure(work, name) for name in groups}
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
