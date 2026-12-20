"""Run only the pinned trusted fixtures, with separately selected local tools."""

import argparse
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import corpus as c
from corpus import be, require, read, digest
from backends import check, review
from review import encode

SOURCES = "sha256:05cf315dad3ae5da1105767457399bf97490c8840a1d5c2e0bdc4803a7a57dc2"
SDK = "sha256:ef86553a66ce1102e92e42af779aac77d00d4759d899a24fb26245053fafb123"
FRONTEND = "sha256:0c14cc1e3155d07a07bd83a667d8c735f82660c34c25638fb60ab633f5f10589"
REGRESSION = "sha256:7e4258622179021fd5cc922308c5c2f0eb93c4b9cba255260c1e90bd06990551"
EMPTY = b"fn helper() -> Int { return 1; }\n"


def sources():
    cases = list(c.programs())
    require(
        digest(
            encode(
                {k: {ext: digest(v) for ext, v in pair.items()} for k, _, pair in cases}
            )
        )
        == SOURCES,
        "fixture drift",
    )
    return cases


def inventory(root, frontend):
    require(digest(read(root / c.ORDER, 4096)) == REGRESSION, "wrong order test")
    require(digest(read(frontend, 1 << 20)) == FRONTEND, "unexpected frontend")
    sdk = {
        str(f.relative_to(root)): digest(read(f, 4 << 20))
        for key in ("sdk/std", "pkgs/cli")
        for f in (root / key).rglob("*.thera")
    }
    require(digest(encode(sdk)) == SDK, "Thera source drift")


def graph_entry(data, revision, name):
    graph = check.parse_json(data.decode())
    require(
        graph["revision"] == revision and graph["view"] == {"kind": "module"},
        "wrong graph",
    )
    entries = [r for r in graph["nodes"] if r["id"] == "app.main"]
    require(len(entries) == 1, "ambiguous entry")
    node = entries[0]
    require(
        node["name"] == "main"
        and node["kind"] == "function"
        and node["persistent"] is True
        and node["params"] == []
        and node["return_type_id"] == "i64",
        "wrong entry",
    )
    if name.startswith("fields_"):
        fields = node["body"]["statements"][1]["value"]["fields"]
        require(
            [f["field"] for f in fields] == ["app." + x for x in name[-2:]],
            "graph lost written field order",
        )
    return node


def semaprax(work, tools, name, source, value):
    probe = work / "probe.spx"
    probe.write_bytes(source)
    spx = tools["compiler"]

    def cmd(*args):
        return check.run_command([spx, *args], work, review.MAX_GRAPH)

    require(cmd("fmt", "probe.spx", "--check") == (0, b"", b""), "noncanonical source")
    ok = check.check_output(*cmd("check", "probe.spx", "--json"), source)
    require(ok["status"] == "accepted" and not ok["diagnostics"], "source diagnostics")
    rc, data, err = cmd("graph", "probe.spx")
    require(rc == 0 and not err, "graph failed")
    node = graph_entry(data, ok["revision"], name)
    result = check.evaluate(spx, work, source, ok["revision"], node)
    lanes = {
        "interpreter": {
            "status": "observed",
            "receipt": result["interpreter"],
            "outcome": be.interpreted(result["detail"]),
        }
    }
    for lane, host in [("native", "clang"), ("wasm", "node")]:
        lanes[lane] = be.execute(lane, spx, tools[host], work)
        require(read(probe, 4096) == source, "source drift")
    c.agree(lanes, value)
    return {"lanes": lanes, "graph": digest(data), "revision": ok["revision"]}


def invoke(work, tools, *args):
    env = {"LC_ALL": "C", "TMPDIR": str(work), "PATH": "/usr/bin:/bin"}
    return check.run_command(
        [tools["runtime"], tools["frontend"], *args], work, env=env
    )


def thera(work, tools, source, value):
    file = work / "probe.thera"
    file.write_bytes(source)
    require(
        invoke(work, tools, "fmt", "--check", file) == (0, b"", b""),
        "Thera formatting drift",
    )
    result = invoke(work, tools, "run", file)
    require(
        result == (0, f"{value}\n".encode(), b""),
        f"Thera run mismatch {str(result)[:256]}",
    )
    require(read(file, 4096) == source, "Thera source drift")
    return {"exit": 0, "stdout": result[1].decode(), "stderr": ""}


def upstream(work, tools, root):
    run = invoke(work, tools, "run", root / c.ORDER)
    require(
        run == (0, b"x\ny\n", b""), "changed upstream xfail, review before comparing"
    )
    empty = work / "empty_test.thera"
    empty.write_bytes(EMPTY)
    result = invoke(work, tools, "test", empty)
    require(
        result == (0, b"Ran 0 tests for 1 test file; 0 failures.\n", b""),
        "changed empty suite behavior",
    )
    return {
        "order": {
            "test": REGRESSION,
            "expected": "y\nx\n",
            "stdout": run[1].decode(),
            "exit": run[0],
        },
        "empty": {
            "test": digest(EMPTY),
            "stdout": result[1].decode(),
            "exit": result[0],
        },
    }


def local_pins():
    paths = [
        Path(__file__),
        Path(c.__file__),
        be.RUNNER,
        *(
            Path(m.__file__)
            for m in (be, check, review, be.regression, check.run_impacted)
        ),
    ]
    return {str(p.relative_to(c.ROOT)): review._file_digest(p) for p in paths}


def run(args):
    tools = {k: getattr(args, k) for k in ("compiler", "node", "clang", "frontend")}
    tools["runtime"] = args.thera / "runtime/target/release/thera-rt"
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values())
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch directory required",
    )

    def pins():
        inventory(args.thera, args.frontend)
        return {k: review._file_digest(p) for k, p in tools.items()} | {
            "sdk": SDK,
            "drivers": local_pins(),
        }

    identities = pins()
    cases = sources()
    enc = c.encoders()
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        observed = upstream(Path(dest), tools, args.thera)
        for key, value, pair in cases:
            work = Path(dest) / key
            work.mkdir()
            print(key, file=sys.stderr, flush=True)
            row = {
                "source": {lang: c.measure(raw, enc) for lang, raw in pair.items()},
                "expected": c.expected(value),
            }
            if "thera" in pair:
                row["thera"] = thera(work, tools, pair["thera"], value)
            row["spx"] = semaprax(work, tools, key, pair["spx"], value)
            rows[key] = row
    require(pins() == identities and cases == sources(), "input drift")
    return {
        "schema": "semaprax.thera.comparison.v1",
        "thera_revision": c.THERA,
        "tools": identities,
        "cases": rows,
        "totals": c.totals(rows),
        "upstream": observed,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "node", "clang", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + key, type=Path, required=key != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args))
        if args.verify:
            require(read(args.verify, 1 << 20) == report, "report drift")
        sys.stdout.buffer.write(report)
    except (ValueError, TypeError, OSError, KeyError, IndexError) as err:
        sys.exit(f"comparison refused: {err}")
