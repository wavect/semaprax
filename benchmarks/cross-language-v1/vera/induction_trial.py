"""Compare recursive verification and record exact response costs."""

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
MATCHED = ("good", "bad_base", "bad_step", "stuck", "reset")
SEMAPRAX = (*MATCHED, "mutual", "mutual_bad", "mutual_stuck", "disconnected")


def fixtures(language):
    ext = "vera" if language == "vera" else "spx"
    cases = MATCHED if ext == "vera" else SEMAPRAX
    return {case: (HERE / "recursion" / f"{case}.{ext}").read_bytes() for case in cases}


def vera_result(raw, code, case):
    result = m.semantic_verify(raw, code)
    errors, warnings, n, runtime = {
        "good": ([], [], 8, 0),
        "bad_base": (["E500"], [], 7, 0),
        "bad_step": (["E501"], ["E522", "E525"], 5, 2),
        "stuck": ([], ["E525"], 6, 1),
        "reset": ([], ["E525"], 10, 1),
    }[case]
    expected = [("requires", "verified")] * (2 if case == "reset" else 1)
    expected += [
        (
            "ensures",
            {"bad_base": "violated", "bad_step": "tier3"}.get(case, "verified"),
        ),
        ("decreases", "tier3" if runtime else "verified"),
        ("call_pre", "violated" if case == "bad_step" else "verified"),
    ]
    if case != "stuck":
        expected.append(("int_overflow", "verified"))
    if case == "reset":
        expected.extend([("call_pre", "verified"), ("int_overflow", "verified")])
    expected.extend(
        [("requires", "verified"), ("ensures", "verified"), ("call_pre", "verified")]
    )
    summary = result["verification"]
    m.require(
        result["ok"] == (not errors)
        and [d["error_code"] for d in result["diagnostics"]] == errors
        and [d["error_code"] for d in result["warnings"]] == warnings
        and summary["tier1_verified"] == n
        and summary["tier3_runtime"] == runtime
        and summary["assumptions"] == 0
        and summary["total"] == n + runtime
        and [(o["kind"], o["status"]) for o in result["obligations"]] == expected,
        "Vera obligations changed",
    )
    return result


def compare_projection(doc, view):
    ids = [r["id"] for r in doc["functions"]]

    def references(refs):
        m.require(
            type(refs) is list
            and all(type(i) is int and 0 <= i < len(ids) for i in refs),
            "invalid function references",
        )
        return [ids[i] for i in refs]

    for r, line in zip(doc["functions"], view["functions"], strict=True):
        name, status, rank, component, reason, blockers, slots, replay = line
        m.require(
            (name, status, rank, references(component), reason, references(blockers))
            == (
                r["id"],
                r["status"],
                r["rank"],
                r["component"],
                r.get("reason"),
                r.get("blockers", []),
            ),
            "row drift",
        )
        for ob, slot in zip(r["obligations"], slots, strict=True):
            expected = [ob[k] for k in ("phase", "index", "status", "reason", "args")]
            if "target" in ob:
                expected.extend([ids.index(ob["target"]), ob["clause"]])
            if "core" in ob:
                expected.append(ob["core"])
            m.require(
                json.dumps(slot, sort_keys=True)
                == json.dumps(expected, sort_keys=True),
                "obligation drift",
            )
        if "replay" in r:
            e = r["replay"]
            f = e["failure"]
            m.require(
                references(replay[2]) == f["stack"]
                and replay
                == [
                    e["mode"],
                    e["args"],
                    replay[2],
                    f["sites"],
                    f["phase"],
                    f["index"],
                    e["clause"],
                    e["status"]["domain_id"],
                    e["status"]["code"],
                ],
                "trace drift",
            )
        else:
            m.require(replay is None, "spurious replay")


def coverage(doc, case, source, binary):
    m.require(
        doc["input"]["compiler"] == binary
        and doc["input"]["source"] == m.k.sha256(source),
        "wrong source or compiler",
    )
    group = (
        ["lib.left", "lib.right"]
        if case.startswith("mutual")
        else ["lib.reset" if case == "reset" else "lib.down"]
    )
    ids = ["app.main", *group]
    m.require([r["id"] for r in doc["functions"]] == ids, "missing root")
    outcomes = {
        "good": "pp",
        "bad_base": "rr",
        "bad_step": "rr",
        "reset": "pp",
        "stuck": "ii",
        "mutual": "ppp",
        "mutual_bad": "rir",
        "mutual_stuck": "iii",
        "disconnected": "pr",
    }[case]
    for row, char in zip(doc["functions"], outcomes, strict=True):
        key = row["id"]
        main = key == "app.main"
        rank = [] if main else [0, 1] if case == "reset" else [0]
        expected = {"p": "proved", "i": "incomplete", "r": "refuted"}[char]
        edges = (
            ([] if case == "disconnected" else ["dependency"])
            if main
            else ["decrease"] * len(rank)
        )
        obs = row["obligations"]
        m.require(
            row["status"] == expected
            and row["component"] == ([key] if main else group)
            and row["rank"] == rank
            and [o["phase"] for o in obs]
            == ["requires"] * len(rank) + ["domain", "body"] + edges + ["ensures"]
            and ("replay" in row) == (char == "r"),
            "induction coverage drift",
        )
        if char == "p":
            m.require(all(o["status"] == "proved" for o in obs), "unproved step")
        if "stuck" in case and key == group[-1]:
            rejected = obs[-2]
            m.require(
                rejected["reason"] == "rank rejected"
                and int(rejected["args"][0]) > 0
                and rejected["clause"],
                "rank drift",
            )
        if char == "r":
            e = row["replay"]
            f = e["failure"]
            phase = "requires" if case == "bad_step" else "ensures"
            target = group[-1]
            stack = [key, "lib.down"] if case == "bad_step" else [key]
            if main:
                stack = [key] + (
                    group * 2
                    if case == "mutual_bad"
                    else group * (3 if case == "bad_step" else 4)
                )
            m.require(
                e["mode"] == "interpreter_trace"
                and e["args"] == ([] if main else ["1" if case == "bad_step" else "0"])
                and f["phase"] == phase
                and f["index"] == 0
                and f["stack"] == stack
                and f["function"] == target
                and len(f["sites"]) == len(stack) - 1
                and e["clause"]
                and e["status"]["code"] == (1 if phase == "requires" else 2),
                "recursive witness drift",
            )


def report(full, compact, status, compact_status, case):
    a, b = m.decode(full), m.decode(compact)
    verdict = (
        "proved"
        if case in ("good", "mutual", "reset")
        else "incomplete"
        if "stuck" in case
        else "refuted"
    )
    m.require(
        a["schema"] == "semaprax.induction.v1"
        and b["schema"] == "semaprax.compact-induction.v1"
        and a["status"] == b["status"] == verdict
        and a["runtime_limits_proved"] is False
        and b["runtime_limits_proved"] is False
        and status
        == compact_status
        == {"proved": 0, "incomplete": 4, "refuted": 3}[verdict]
        and b["full"] == m.k.sha256(full),
        "receipt drift",
    )
    compare_projection(a, b)
    return a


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
        if case in ("good", "reset"):
            rc, out, err = m.invoke(
                [
                    sys.executable,
                    "-I",
                    "-B",
                    "-c",
                    "from vera.cli import main; main()",
                    "run",
                    "--json",
                    "--fn",
                    "score",
                    path.name,
                ],
                work,
                env,
            )
            result = m.decode(out)
            m.require(
                rc == 0
                and not err
                and path.read_bytes() == data
                and result
                == dict(ok=True, file=path.name, function="score", value=0, stdout="")
                and type(result["value"]) is int,
                "Vera execution drift",
            )
            semantic["vera"][case]["execution"] = result
    for case, data in sources["semaprax"].items():
        path = work / "probe.spx"
        path.write_bytes(data)
        cmd = [
            sys.executable,
            "-I",
            "-B",
            ROOT / "scripts/graph_review/prove_induction.py",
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
        "prove_induction": ROOT / "scripts/graph_review/prove_induction.py",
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
    with tempfile.TemporaryDirectory(prefix="vera-induction-", dir=scratch) as root:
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
        schema="semaprax.vera-induction-trial.v1",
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
