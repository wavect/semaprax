"""Capture comparable Vera and SEMAPRAX body-proof observations."""

import argparse
import importlib.util
import json
import re
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("vera_measure", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
ROOT = m.ROOT
MATCHED = (*m.CASES, "branch_good", "branch_bad")


def fixtures(language):
    states = m.fixtures(language)
    if language == "vera":
        for name, body in (
            ("branch_good", "if @Int.0 >= 0 then { @Int.0 } else { 0 }"),
            ("branch_bad", "if @Int.0 >= 0 then { 0 } else { @Int.0 }"),
        ):
            states[name] = (
                "public fn score(@Int -> @Int)\n  requires(true)\n"
                "  ensures(@Int.result >= @Int.0)\n  effects(pure)\n{\n"
                f"  {body}\n}}\n"
            ).encode()
    else:
        for name, body in (
            ("branch_good", "if x >= 0 { x } else { 0 }"),
            ("branch_bad", "if x >= 0 { 0 } else { x }"),
        ):
            states[name] = (
                f'module probe;\n\n@id("probe.score")\nfn score(x: i64) -> i64\n'
                f"    requires true\n    ensures result >= x\n{{\n    {body}\n}}\n\n"
                '@id("app.main")\nfn main() -> i64\n    ensures result == 0\n{\n    0\n}\n'
            ).encode()
        states["overflow"] = (
            states["identity"]
            .replace(b"ensures result == x", b"ensures result > x")
            .replace(b"    x\n}", b"    x + 1\n}")
        )
    return states


def report(full, compact, status, compact_status, source, compiler, case):
    a, b = m.decode(full), m.decode(compact)
    statuses = {"proved": 0, "refuted": 3, "incomplete": 4}
    m.require(
        type(a) is dict
        and a.get("schema") == "semaprax.body-proof.v1"
        and a.get("status") in statuses
        and status == statuses[a["status"]]
        and a.get("source") == m.k.sha256(source)
        and a.get("compiler") == compiler
        and type(a.get("rows")) is list,
        "invalid body proof",
    )
    m.require(
        type(b) is dict
        and b.get("schema") == "semaprax.compact-body-proof.v1"
        and b.get("status") == a["status"]
        and compact_status == status
        and b.get("receipt") == m.k.sha256(full)
        and type(b.get("rows")) is list,
        "invalid compact proof",
    )
    expected = (
        "refuted" if case in ("wrong_body", "branch_bad", "overflow") else "proved"
    )
    m.require(a["status"] == expected, "unexpected proof outcome")
    ids = set()
    compact_rows = []
    for row in a["rows"]:
        m.require(
            type(row) is dict
            and type(row.get("id")) is str
            and row["id"] not in ids
            and row.get("status") in statuses
            and type(row.get("obligations")) is list,
            "invalid proof row",
        )
        ids.add(row["id"])
        compact_obligations = []
        seen = set()
        for ob in row["obligations"]:
            m.require(
                type(ob) is dict
                and ob.get("phase") in ("requires", "domain", "body", "ensures")
                and type(ob.get("index")) is int
                and ob["index"] >= 0
                and ob.get("status") in (*statuses, "blocked"),
                "invalid obligation",
            )
            key = (ob["phase"], ob["index"])
            m.require(key not in seen, "duplicate obligation")
            seen.add(key)
            compact_obligations.append(
                [
                    ob["phase"],
                    ob["index"],
                    ob["status"],
                    ob.get("reason"),
                    ob.get("args"),
                ]
            )
            if ob["status"] == "refuted":
                m.require(
                    ob.get("reason") in ("arithmetic", "postcondition")
                    and type(ob.get("args")) is list
                    and len(ob["args"]) == 1
                    and type(ob["args"][0]) is str
                    and re.fullmatch(r"(?:0|-?[1-9][0-9]{0,18})", ob["args"][0])
                    and -(1 << 63) <= int(ob["args"][0]) < (1 << 63)
                    and (case != "wrong_body" or int(ob["args"][0]) != 0)
                    and (case != "branch_bad" or int(ob["args"][0]) > 0),
                    "invalid counterexample",
                )
                replay = ob.get("replay")
                m.require(
                    type(replay) is dict
                    and {"interpreter", "trace", "clause"} <= replay.keys()
                    and all(
                        type(replay[key]) is str
                        and re.fullmatch(r"sha256:[0-9a-f]{64}", replay[key])
                        for key in ("interpreter", "trace")
                    )
                    and replay["clause"]
                    == (
                        None
                        if ob["phase"] == "body"
                        else "declaration:11:probe.score:expression:9:ensures.0"
                    ),
                    "missing counterexample replay",
                )
                if case == "overflow" and row["id"] == "probe.score":
                    m.require(
                        ob["reason"] == "arithmetic"
                        and ob["args"] == [str((1 << 63) - 1)],
                        "overflow witness drift",
                    )
        phases = (
            ["requires", "domain", "body", "ensures"]
            if row["id"] == "probe.score"
            else ["domain", "body", "ensures"]
        )
        m.require(
            [(ob["phase"], ob["index"]) for ob in row["obligations"]]
            == [(phase, 0) for phase in phases],
            "obligation inventory drift",
        )
        expected_obligations = ["proved"] * len(phases)
        if row["id"] == "probe.score" and expected == "refuted":
            expected_obligations[-1] = "blocked" if case == "overflow" else "refuted"
            if case == "overflow":
                expected_obligations[-2] = "refuted"
        m.require(
            [ob["status"] for ob in row["obligations"]] == expected_obligations,
            "obligation outcome drift",
        )
        compact_rows.append([row["id"], row["status"], compact_obligations])
    m.require(ids == {"probe.score", "app.main"}, "proof row inventory drift")
    m.require(b["rows"] == compact_rows, "compact proof rows drift")
    target = next(row for row in a["rows"] if row["id"] == "probe.score")
    main = next(row for row in a["rows"] if row["id"] == "app.main")
    m.require(
        target["status"] == expected and main["status"] == "proved", "row outcome drift"
    )
    m.require(
        expected != "refuted"
        or any(
            ob["status"] == "refuted"
            and ob.get("reason")
            == ("arithmetic" if case == "overflow" else "postcondition")
            for ob in target["obligations"]
        ),
        "missing expected refutation",
    )
    return a


def vera_result(raw, status, case):
    result = m.semantic_verify(raw, status)
    bad = case in ("wrong_body", "branch_bad")
    m.require(result["ok"] is not bad, "unexpected Vera outcome")
    codes = [d["error_code"] for d in result["diagnostics"]]
    m.require(("E500" in codes) if bad else not codes, "unexpected Vera diagnostic")
    summary = result["verification"]
    count = 1 if bad else 2
    m.require(
        summary["assumptions"] == summary["tier3_runtime"] == 0
        and summary["total"] == summary["tier1_verified"] == count
        and [(o["kind"], o["status"]) for o in result["obligations"]]
        == [("requires", "verified"), ("ensures", "violated" if bad else "verified")],
        "unexpected obligation coverage",
    )
    return result


def repair_result(wire, code, case, body, baseline):
    result = m.decode(wire)
    comparison = result["comparison"]
    changed = case in ("narrowed_pre", "relaxed_post")
    expected = "proved" if case == "identity" else "refuted"
    m.require(
        code == (0 if expected == "proved" else 3)
        and result["status"] == expected
        and result["baseline"]["source"] == m.k.sha256(baseline)
        and all(
            result[k] == body[k]
            for k in ("schema", "tools", "compiler", "source", "graph", "rows")
        )
        and comparison["status"] == ("breaking" if changed else "compatible"),
        "repair decision drift",
    )
    rows = comparison["rows"]
    m.require(
        [r["id"] for r in rows] == ["app.main", "probe.score"]
        and all(not r["incomplete"] for r in rows),
        "repair inventory drift",
    )
    witnesses = rows[1]["comparison"]["witnesses"]
    kind = {"narrowed_pre": "removed_input", "relaxed_post": "added_result"}.get(case)
    if kind:
        m.require(
            witnesses[kind]
            == (
                {"args": [-1]}
                if kind == "removed_input"
                else {"args": [0], "result": 1}
            ),
            "contract witness drift",
        )
    return dict(
        status=result["status"],
        comparison=comparison["status"],
        body=body["status"],
        witness_kind=kind,
        witness=witnesses.get(kind),
    )


def execute(compiler, work, env, sources, compiler_hash):
    semantic, raw = {"vera": {}, "semaprax": {}}, {"vera": {}, "semaprax": {}}
    for case in MATCHED:
        path = work / "probe.vera"
        data = sources["vera"][case]
        path.write_bytes(data)
        status, response, err = m.invoke(
            [
                sys.executable,
                "-I",
                "-B",
                "-c",
                "from vera.cli import main; main()",
                "verify",
                "--json",
                path.name,
            ],
            work,
            env,
        )
        m.require(not err and path.read_bytes() == data, "Vera source or stderr drift")
        semantic["vera"][case] = vera_result(response, status, case)
        raw["vera"][case] = response
    raw["repairs"] = {}
    semantic["repairs"] = {}
    baseline = work / "identity.spx"
    original = sources["semaprax"]["identity"]
    baseline.write_bytes(original)
    for case, data in sources["semaprax"].items():
        path = work / "probe.spx"
        path.write_bytes(data)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            ROOT / "scripts/graph_review/prove_body.py",
            "--compiler",
            compiler,
            "--source",
            path,
            "--scratch",
            work,
        ]
        s, full, err = m.invoke(cmd, work, env)
        t, compact, err2 = m.invoke([*cmd, "--compact"], work, env)
        m.require(
            not err and not err2 and path.read_bytes() == data,
            "proof process or source drift",
        )
        semantic["semaprax"][case] = report(
            full, compact, s, t, data, compiler_hash, case
        )
        raw["semaprax"][case] = {"full": full, "compact": compact}
        if case in m.CASES:
            status, combined, err = m.invoke([*cmd, "--baseline", baseline], work, env)
            m.require(
                not err
                and path.read_bytes() == data
                and baseline.read_bytes() == original,
                "repair drift",
            )
            semantic["repairs"][case] = repair_result(
                combined, status, case, semantic["semaprax"][case], original
            )
            raw["repairs"][case] = combined
    return semantic, raw


def run(compiler, scratch):
    m.require(
        compiler.is_absolute() and compiler.is_file(), "absolute compiler required"
    )
    m.require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = {
        "compiler": compiler,
        "python": Path(sys.executable),
        "driver": Path(__file__).resolve(),
        "measure": HERE / "measure.py",
        "common": HERE.parent / "repair_context/common.py",
        "packet": HERE.parent / "kodo/source_packet.py",
        "counter": Path(m.k.__file__).resolve(),
        "prove_body": ROOT / "scripts/graph_review/prove_body.py",
        "tokenizer_reference": HERE.parent / "ailang/transfer/local.json",
    }
    pins = {name: m.file_hash(path) for name, path in files.items()}
    vera = m.vera_identity()
    counter = m.k.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    m.require(
        tokenizers == m.decode(files["tokenizer_reference"].read_bytes())["tokenizers"],
        "tokenizer drift",
    )
    sources = {lang: fixtures(lang) for lang in ("vera", "semaprax")}
    with tempfile.TemporaryDirectory(prefix="vera-body-", dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "PATH": "/usr/bin:/bin"}
        first, raw = execute(compiler, work, env, sources, pins["compiler"])
        second, raw2 = execute(compiler, work, env, sources, pins["compiler"])
        m.require(
            first == second
            and raw["semaprax"] == raw2["semaprax"]
            and raw["repairs"] == raw2["repairs"],
            "replay drift",
        )
    m.require(
        m.vera_identity() == vera
        and pins == {name: m.file_hash(path) for name, path in files.items()},
        "tool drift",
    )
    return dict(
        schema="semaprax.vera-body-trial.v1",
        tools=pins,
        vera=vera,
        tokenizers=tokenizers,
        sources={
            lang: {name: m.k.cost(counter, data) for name, data in states.items()}
            for lang, states in sources.items()
        },
        observations=first,
        responses={
            "repairs": {
                case: m.k.cost(counter, wire) for case, wire in raw["repairs"].items()
            },
            "vera": {
                name: m.k.cost(counter, data) for name, data in raw["vera"].items()
            },
            "semaprax": {
                name: {form: m.k.cost(counter, data) for form, data in forms.items()}
                for name, forms in raw["semaprax"].items()
            },
        },
        nonclaims=["no_cross_tool_proof_equivalence", "overflow_is_semaprax_only"],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
