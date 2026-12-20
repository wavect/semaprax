"""Compare released Vera premise sites with scalar contradiction cores."""

import argparse
import importlib.util
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("vera_measure", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
ROOT = m.ROOT
CASES = {
    "irrelevant_first": ("!= 42", "> 5", "< 3"),
    "reordered": ("> 5", "< 3", "!= 42"),
    "feasible": ("!= 42", "> 5", "< 10"),
}


def fixtures(clauses):
    vera = "public fn score(@Int -> @Int)\n"
    vera += "".join(f"  requires(@Int.0 {c})\n" for c in clauses)
    vera += "  ensures(@Int.result == @Int.0)\n  effects(pure)\n{\n  @Int.0\n}\n"
    spx = 'module probe;\n\n@id("probe.score")\nfn score(x: i64) -> i64\n'
    spx += "".join(f"    requires x {c}\n" for c in clauses)
    spx += '    ensures result == x\n{\n    x\n}\n\n@id("app.main")\nfn main() -> i64\n    ensures result == 0\n{\n    0\n}\n'
    return vera.encode(), spx.encode()


def vera_result(raw, code, clauses, case):
    data = m.decode(raw)
    summary = m.semantic_verify(raw, code)
    hits = [d for d in data["diagnostics"] if d.get("error_code") == "E538"]
    if case == "feasible":
        m.require(summary["ok"] and not hits, "Vera feasible control failed")
        return dict(ok=True, site=None)
    m.require(not summary["ok"] and len(hits) == 1, "missing Vera E538")
    location = hits[0].get("location")
    m.require(
        type(location) is dict
        and location.get("file") == "probe.vera"
        and type(location.get("line")) is int
        and location.get("column") == 3,
        "invalid Vera site",
    )
    index = location["line"] - 2
    m.require(0 <= index < len(clauses), "Vera site outside premises")
    m.require(
        hits[0].get("source_line") == f"  requires(@Int.0 {clauses[index]})",
        "Vera site source mismatch",
    )
    return dict(
        ok=False,
        code="E538",
        line=location["line"],
        column=location["column"],
        premise_index=index,
        premise=clauses[index],
    )


def satisfies(value, clause):
    if clause == "!= 42":
        return value != 42
    if clause == "> 5":
        return value > 5
    if clause == "< 3":
        return value < 3
    if clause == "< 10":
        return value < 10
    raise ValueError("unexpected fixture clause")


def spx_result(raw, code, clauses, case):
    doc = m.decode(raw)
    m.require(
        doc.get("schema") == "semaprax.contradiction.v1"
        and doc.get("root") == "probe.score"
        and doc.get("authority") == "none",
        "invalid contradiction receipt",
    )
    explanation = doc["explanation"]
    if case == "feasible":
        m.require(
            code == 0 and explanation == {"status": "satisfiable"},
            "bad feasible control",
        )
        return explanation
    m.require(code == 0 and explanation.get("status") == "explained", "missing core")
    core = explanation["core"]
    necessity = explanation["necessity"]
    expected = [i for i, c in enumerate(clauses) if c in ("> 5", "< 3")]
    m.require(
        [r["index"] for r in core] == expected and len(necessity) == len(core),
        "wrong core",
    )
    m.require(
        all(type(r.get("id")) is str and r["id"] for r in core),
        "invalid core identities",
    )
    for row, item in zip(necessity, core, strict=True):
        m.require(
            row.get("index") == item["index"]
            and row.get("id") == item["id"]
            and type(row.get("arguments")) is list
            and len(row["arguments"]) == 1,
            "invalid necessity witness",
        )
        arg = row["arguments"][0]
        m.require(type(arg) is str and len(arg) <= 21, "invalid model value")
        n = int(arg)
        m.require(
            str(n) == arg
            and -(2**63) <= n < 2**63
            and all(satisfies(n, clauses[i]) for i in expected if i != item["index"])
            and not satisfies(n, clauses[item["index"]]),
            "invalid deletion model",
        )
    return explanation


def run(compiler, scratch):
    m.require(
        compiler.is_absolute() and compiler.is_file(), "absolute compiler required"
    )
    m.require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = {
        "compiler": compiler,
        "driver": Path(__file__).resolve(),
        "measure": HERE / "measure.py",
        "explainer": ROOT / "scripts/graph_review/contradiction.py",
    }
    pins = {k: m.file_hash(p) for k, p in files.items()}
    vera = m.vera_identity()
    observations = {}
    with tempfile.TemporaryDirectory(prefix="vera-premise-", dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "PATH": "/usr/bin:/bin"}
        for case, clauses in CASES.items():
            v, s = fixtures(clauses)
            vp, sp = work / "probe.vera", work / "probe.spx"
            vp.write_bytes(v)
            sp.write_bytes(s)
            vcode, vraw, verr = m.invoke(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    "-c",
                    "from vera.cli import main; main()",
                    "verify",
                    "--json",
                    vp.name,
                ],
                work,
                env,
            )
            scode, sraw, serr = m.invoke(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    files["explainer"],
                    "--compiler",
                    compiler,
                    "--source",
                    sp,
                    "--scratch",
                    work,
                    "--root",
                    "probe.score",
                ],
                work,
                env,
            )
            m.require(
                not verr and not serr and vp.read_bytes() == v and sp.read_bytes() == s,
                "tool or source drift",
            )
            observations[case] = dict(
                clauses=list(clauses),
                vera=vera_result(vraw, vcode, clauses, case),
                semaprax=spx_result(sraw, scode, clauses, case),
                sources=dict(vera=m.k.sha256(v), semaprax=m.k.sha256(s)),
            )
            receipt = m.decode(sraw)
            proof = receipt["proof"]
            m.require(
                proof["source"] == m.k.sha256(s)
                and proof["compiler"] == pins["compiler"],
                "proof source or compiler mismatch",
            )
            observations[case]["proof_binding"] = {
                k: proof[k] for k in ("source", "graph", "compiler", "tools")
            }
    m.require(
        vera == m.vera_identity()
        and pins == {k: m.file_hash(p) for k, p in files.items()},
        "tool drift",
    )
    return dict(
        schema="semaprax.vera-premise-trial.v1",
        authority="none",
        tools=pins,
        vera=vera,
        observations=observations,
        nonclaims=["no_cross_tool_proof_equivalence"],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        raw = (
            json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2)
            + "\n"
        ).encode()
        m.require(len(raw) <= m.LIMIT, "report limit")
        if args.verify:
            m.require(
                args.verify.is_absolute() and args.verify.is_file(),
                "absolute receipt required",
            )
            m.require(
                args.verify.stat().st_size <= m.LIMIT
                and args.verify.read_bytes() == raw,
                "stale receipt",
            )
        sys.stdout.buffer.write(raw)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ImportError,
        TimeoutError,
    ) as error:
        print(f"Premise trial refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
