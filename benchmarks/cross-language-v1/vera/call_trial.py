"""Capture two-pass Vera and SEMAPRAX direct-call proof observations."""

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
MATCHED = ("good", "bad_argument", "bad_result", "repeated")
SEMAPRAX = (*MATCHED, "generic_good", "generic_bad", "empty")


def fixtures(language):
    m.require(language in ("vera", "semaprax"), "unknown language")
    extension = "vera" if language == "vera" else "spx"
    names = MATCHED if language == "vera" else SEMAPRAX
    return {
        name: (HERE / "calls" / f"{name}.{extension}").read_bytes() for name in names
    }


def report(full, compact, status, compact_status, case):
    a, b = m.decode(full), m.decode(compact)
    statuses = {"proved": 0, "refuted": 3, "incomplete": 4}
    expected = (
        "incomplete"
        if case == "empty"
        else "refuted"
        if case in ("bad_argument", "bad_result", "generic_bad", "repeated")
        else "proved"
    )
    m.require(
        type(a) is dict
        and a.get("schema") == "semaprax.call-proof.v1"
        and a.get("status") == expected
        and status == statuses[expected]
        and type(a.get("functions")) is list
        and type(a.get("templates")) is list,
        "invalid call proof",
    )
    m.require(
        type(b) is dict
        and b.get("schema") == "semaprax.compact-call-proof.v1"
        and b.get("status") == expected
        and compact_status == status
        and b.get("full") == m.k.sha256(full),
        "invalid compact call proof",
    )
    ids = set()
    refuted = []
    for row in a["functions"]:
        m.require(
            type(row) is dict
            and type(row.get("id")) is str
            and row["id"] not in ids
            and row.get("status") in statuses
            and type(row.get("obligations")) is list,
            "invalid function proof",
        )
        ids.add(row["id"])
        seen = set()
        for ob in row["obligations"]:
            m.require(
                type(ob) is dict
                and type(ob.get("phase")) is str
                and type(ob.get("index")) is int
                and ob["index"] >= 0
                and ob.get("status") in (*statuses, "blocked"),
                "invalid obligation",
            )
            key = (ob["phase"], ob["index"])
            m.require(key not in seen, "duplicate obligation")
            seen.add(key)
            if ob["status"] == "refuted":
                replay = ob.get("replay")
                m.require(
                    type(replay) is dict
                    and replay.get("mode")
                    in ("interpreter_trace", "interpreter_wrapper")
                    and type(replay.get("failure")) is dict,
                    "invalid counterexample replay",
                )
                failure = replay["failure"]
                m.require(
                    type(failure.get("stack")) is list
                    and type(failure.get("phase")) is str
                    and type(failure.get("function")) is str
                    and type(failure.get("index")) is int,
                    "invalid failure site",
                )
                refuted.append(ob)
    template_ids = set()
    for row in a["templates"]:
        m.require(
            type(row) is dict
            and type(row.get("id")) is str
            and row["id"] not in template_ids
            and row.get("status") in statuses
            and type(row.get("instances")) is list
            and all(type(item) is str and item in ids for item in row["instances"]),
            "invalid template proof",
        )
        template_ids.add(row["id"])
    m.require(expected != "refuted" or refuted, "missing counterexample")
    if case == "empty":
        cores = [
            ob.get("core")
            for row in a["functions"]
            for ob in row["obligations"]
            if ob.get("core") is not None
        ]
        m.require(
            any(
                [item.get("index") for item in core] == [0, 1]
                for core in cores
                if type(core) is list and all(type(item) is dict for item in core)
            ),
            "empty domain core drift",
        )
    verify_projection(a, b)
    return a


def verify_projection(a, b):
    # Decode compact indexes against the complete ordered inventory.
    rows = a["functions"]
    ids = [r["id"] for r in rows]

    def references(refs):
        m.require(
            type(refs) is list
            and all(type(i) is int and 0 <= i < len(ids) for i in refs),
            "invalid reference",
        )
        return [ids[i] for i in refs]

    for r, line in zip(rows, b["functions"], strict=True):
        name, status, refs, items, reason = line
        m.require(
            (name, status, reason) == (r["id"], r["status"], r.get("reason"))
            and references(refs) == r["dependencies"],
            "function drift",
        )
        for ob, record in zip(r["obligations"], items, strict=True):
            values = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
            if "core" in ob:
                values.append(ob["core"])
            if "replay" in ob:
                evidence = ob["replay"]
                fail = evidence["failure"]
                stack = record[-1][1]
                m.require(
                    references(stack) == fail["stack"]
                    and fail["stack"][0] == name
                    and fail["stack"][-1] == fail["function"],
                    "stack drift",
                )
                values.append(
                    [
                        evidence["mode"],
                        stack,
                        fail["phase"],
                        fail["index"],
                        evidence["clause"],
                        evidence["status"]["domain_id"],
                        evidence["status"]["code"],
                        fail["sites"],
                    ]
                )
            m.require(
                json.dumps(values, sort_keys=True)
                == json.dumps(record, sort_keys=True),
                "obligation drift",
            )
    for t, (name, status, refs) in zip(a["templates"], b["templates"], strict=True):
        m.require(
            t == dict(id=name, status=status, instances=references(refs)),
            "template drift",
        )


def coverage(doc, case, source, compiler):
    m.require(
        doc["input"]["compiler"] == compiler
        and doc["input"]["source"] == m.k.sha256(source),
        "source or compiler drift",
    )
    rows = {r["id"]: r for r in doc["functions"]}
    main = rows["app.main"]
    generic = case.startswith("generic_")
    m.require(
        len(rows) == (3 if generic else 2) and len(doc["templates"]) == int(generic),
        "missing callable",
    )
    if generic:
        group = doc["templates"][0]
        m.require(
            group["id"] == "lib.keep"
            and group["status"] == doc["status"]
            and group["instances"]
            == main["dependencies"]
            == sorted(set(rows) - {"app.main"})
            and sorted(rows[i]["type_arguments"] for i in group["instances"])
            == [["bool"], ["i64"]],
            "specialization drift",
        )
    else:
        m.require(
            main["dependencies"] == ([] if case == "empty" else ["lib.keep"]),
            "call drift",
        )
    for name, r in rows.items():
        n = 3 if name == "lib.empty" else int(name == "lib.keep")
        m.require(
            [o["phase"] for o in r["obligations"]]
            == ["requires"] * n + ["domain", "body", "ensures"],
            "missing obligations",
        )
        faulty = case in ("bad_result", "generic_bad") or (
            name == "app.main" and case in ("bad_argument", "repeated")
        )
        expected = (
            "refuted" if faulty else "incomplete" if name == "lib.empty" else "proved"
        )
        m.require(r["status"] == expected, "incorrect function status")
        if faulty:
            item = r["obligations"][-2 if name == "app.main" else -1]
            evidence = item["replay"]
            target = (
                next(
                    (k for k in rows if rows[k].get("type_arguments") == ["bool"]),
                    "lib.keep",
                )
                if name == "app.main"
                else name
            )
            if case == "repeated":
                events = [
                    dict(
                        function="lib.keep",
                        phase=phase,
                        clause=rows["lib.keep"]["obligations"][index]["clause"],
                        outcome=outcome,
                    )
                    for phase, index, outcome in [
                        ("requires", 0, "passed"),
                        ("ensures", -1, "passed"),
                        ("requires", 0, "failed"),
                    ]
                ]
                stream = (
                    json.dumps(events, sort_keys=True, separators=(",", ":")) + "\n"
                ).encode()
                m.require(
                    evidence["events"] == m.k.sha256(stream),
                    "repeated event order drift",
                )
            expected_site = {
                "generic_bad": "19:body.tail.condition",
                "repeated": "15:body.tail.right",
            }.get(case, "9:body.tail")
            sites = (
                ["declaration:8:app.main:expression:" + expected_site]
                if name != target
                else []
            )
            phase = "requires" if case in ("bad_argument", "repeated") else "ensures"
            m.require(
                item["status"] == "refuted"
                and evidence["failure"]
                == dict(
                    function=target,
                    phase=phase,
                    index=0,
                    stack=[name, target] if name != target else [name],
                    sites=sites,
                )
                and evidence["mode"]
                == ("interpreter_wrapper" if "template" in r else "interpreter_trace")
                and evidence["clause"]
                == next(
                    o["clause"]
                    for o in rows[target]["obligations"]
                    if o["phase"] == phase
                ),
                "wrong replay",
            )


def vera_result(raw, status, case):
    result = m.semantic_verify(raw, status)
    expected = {
        "good": (
            True,
            [],
            [],
            5,
            0,
            [
                ("requires", "verified"),
                ("ensures", "verified"),
                ("requires", "verified"),
                ("ensures", "verified"),
                ("call_pre", "verified"),
            ],
        ),
        "bad_argument": (
            False,
            ["E501"],
            ["E522"],
            4,
            1,
            [
                ("requires", "verified"),
                ("ensures", "verified"),
                ("requires", "verified"),
                ("ensures", "tier3"),
                ("call_pre", "violated"),
                ("int_overflow", "verified"),
            ],
        ),
        "repeated": (
            False,
            ["E501"],
            ["E522"],
            5,
            2,
            [
                ("requires", "verified"),
                ("ensures", "verified"),
                ("requires", "verified"),
                ("ensures", "tier3"),
                ("int_overflow", "tier3"),
                ("call_pre", "verified"),
                ("call_pre", "violated"),
                ("int_overflow", "verified"),
            ],
        ),
        "bad_result": (
            False,
            ["E500"],
            [],
            4,
            0,
            [
                ("requires", "verified"),
                ("ensures", "violated"),
                ("requires", "verified"),
                ("ensures", "verified"),
                ("call_pre", "verified"),
            ],
        ),
    }[case]
    ok, errors, warnings, tier1, tier3, obligations = expected
    summary = result["verification"]
    m.require(
        result["ok"] == ok
        and [d["error_code"] for d in result["diagnostics"]] == errors
        and [d["error_code"] for d in result["warnings"]] == warnings
        and summary["tier1_verified"] == tier1
        and summary["tier3_runtime"] == tier3
        and summary["total"] == tier1 + tier3
        and summary["assumptions"] == 0
        and [(o["kind"], o["status"]) for o in result["obligations"]] == obligations,
        "Vera call verification drift",
    )
    if case == "repeated":
        document = m.decode(raw)
        sites = [
            o["location"] for o in document["obligations"] if o["kind"] == "call_pre"
        ]
        m.require(
            sites == [dict(file="probe.vera", line=i, column=3) for i in [14, 15]]
            and document["diagnostics"][0]["location"] == sites[-1],
            "Vera call site drift",
        )
        result["call_locations"] = sites
    return result


def execute(compiler, work, env, sources, binary):
    semantic, raw = {"vera": {}, "semaprax": {}}, {"vera": {}, "semaprax": {}}
    for case, data in sources["vera"].items():
        path = work / "probe.vera"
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
    for case, data in sources["semaprax"].items():
        path = work / "probe.spx"
        path.write_bytes(data)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            ROOT / "scripts/graph_review/prove_calls.py",
            "--compiler",
            compiler,
            "--source",
            path,
            "--scratch",
            work,
        ]
        status, full, err = m.invoke(cmd, work, env)
        compact_status, compact, err2 = m.invoke([*cmd, "--compact"], work, env)
        m.require(
            not err and not err2 and path.read_bytes() == data,
            "proof process or source drift",
        )
        semantic["semaprax"][case] = report(full, compact, status, compact_status, case)
        coverage(semantic["semaprax"][case], case, data, binary)
        raw["semaprax"][case] = {"full": full, "compact": compact}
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
        "prove_calls": ROOT / "scripts/graph_review/prove_calls.py",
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
    with tempfile.TemporaryDirectory(prefix="vera-call-", dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "PATH": "/usr/bin:/bin"}
        first, raw = execute(compiler, work, env, sources, pins["compiler"])
        second, raw2 = execute(compiler, work, env, sources, pins["compiler"])
        m.require(
            first == second and raw["semaprax"] == raw2["semaprax"], "replay drift"
        )
    m.require(
        m.vera_identity() == vera
        and pins == {name: m.file_hash(path) for name, path in files.items()}
        and sources == {lang: fixtures(lang) for lang in sources},
        "tool or fixture drift",
    )
    return dict(
        schema="semaprax.vera-call-trial.v1",
        tools=pins,
        vera=vera,
        tokenizers=tokenizers,
        sources={
            lang: {name: m.k.cost(counter, data) for name, data in states.items()}
            for lang, states in sources.items()
        },
        observations=first,
        responses={
            "vera": {
                name: m.k.cost(counter, data) for name, data in raw["vera"].items()
            },
            "semaprax": {
                name: {form: m.k.cost(counter, data) for form, data in forms.items()}
                for name, forms in raw["semaprax"].items()
            },
        },
        nonclaims=["no_cross_tool_proof_equivalence"],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
