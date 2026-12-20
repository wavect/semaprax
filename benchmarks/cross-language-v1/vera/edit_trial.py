"""Compare Vera 0.2.11 speculative verification and distrust trials with SEMAPRAX."""

import argparse
import importlib.metadata
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

HERE = Path(__file__).resolve().parent
REVIEW = m.ROOT / "scripts/graph_review"
EDITS = {
    "unchanged": ("identity", "identity"),
    "move": ("identity", "moved"),
    "break": ("identity", "wrong_body"),
    "move_and_break": ("identity", "moved_wrong"),
    "repair": ("wrong_body", "identity"),
    "weaken": ("identity", "relaxed_post"),
    "restrict": ("identity", "narrowed_pre"),
}
require = m.require


def wire(value):
    return (
        json.dumps(
            value,
            ensure_ascii=False,
            allow_nan=False,
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()


def fixtures(lang):
    data = m.fixtures(lang)
    for name, key in (("moved", "identity"), ("moved_wrong", "wrong_body")):
        data[name] = b"\n" + data[key]
    return data


def vera_preview(work, a, b):
    from vera.lsp.extensions import speculative_edit
    from vera.obligations.session import VerificationSession

    session = VerificationSession()
    path = work / "probe.vera"
    path.write_bytes(a)
    old = session.verify_source(a.decode(), file=str(path))
    require(old.obligations and len(old.obligations) == 2, "Vera baseline inventory")
    reply = speculative_edit(session, old.obligations, path.as_uri(), b.decode())
    require(
        path.read_bytes() == a and reply["proof_delta"] is not None,
        "Vera preview refused",
    )
    return reply


def validate_pair(case, vera, full, short):
    doc = m.decode(full)
    view = m.decode(short)
    require(
        doc["schema"] == "semaprax.edit-preview.v1"
        and doc["authority"] == "none"
        and doc["profile"] == "body"
        and view["schema"] == "semaprax.compact-edit-preview.v1"
        and view["full"] == m.k.sha256(full),
        "preview binding",
    )
    delta = doc["delta"]
    counts = delta["counts"]
    losing = case in {"break", "move_and_break"}
    breaking = case in {"weaken", "restrict"}
    expected = "refuted" if losing or breaking else "clear"
    require(
        doc["status"] == view["status"] == expected
        and doc["contracts"]["status"]
        == view["contracts"]
        == ("breaking" if breaking else "compatible"),
        "unexpected review decision",
    )
    require(
        view["proofs"]
        == [doc["before"]["status"], doc["after"]["status"]]
        == [
            "refuted" if case == "repair" else "proved",
            "refuted" if losing else "proved",
        ],
        "unexpected proof status",
    )
    require(
        {k: view["counts"].get(k, 0) for k in counts} == counts
        and len(delta["changes"])
        == len(view.get("changes", []))
        == sum(counts.values()) - counts["unchanged"]
        and counts["lost"] == int(losing)
        and counts["recovered"] == int(case == "repair")
        and counts["removed"] == counts["added"] == int(breaking),
        "delta mismatch",
    )
    v = vera["proof_delta"]
    require(
        vera["ok"] is (not losing)
        and len(v["proof_regressions"]) == int(losing)
        and v["unchanged"]
        + sum(
            len(v[k]) for k in ("newly_discharged", "newly_undischarged", "timed_out")
        )
        == 2,
        "Vera status or obligation mismatch",
    )
    if breaking:
        require(
            len(v["removed"]) == 1
            and len(v["newly_discharged"]) == 1
            and view.get("findings"),
            "missing contract edit",
        )
    if losing:
        lost = next(c for c in delta["changes"] if c["kind"] == "lost")
        require(
            lost["phase"] == "ensures"
            and lost["after"]["replay"]
            and v["proof_regressions"][0]["kind"] == "ensures",
            "failure attribution",
        )
    return view


def validate_trials(case, vera, spx):
    require(
        vera["file"] == "probe.vera"
        and vera["distrust"] is True
        and len(vera["functions"]) == 1,
        "unexpected Vera trial response",
    )
    v = vera["functions"][0]
    require(
        v["name"] == "score"
        and v["trials_run"]
        == v["trials_passed"] + v["trials_failed"]
        == vera["summary"]["total_trials"],
        "Vera trial inventory",
    )
    require(
        v["category"]
        == {"wrong_body": "failed", "relaxed_post": "skipped"}.get(case, "tested")
        and (v["trials_run"] > 0) == (case in ("identity", "narrowed_pre")),
        "unexpected Vera trial category",
    )
    rows = {r["id"]: r for r in spx["rows"]}
    require(
        spx["schema"] == "semaprax.proof-trials.v1"
        and set(rows) == {"app.main", "probe.score"}
        and len(rows) == len(spx["rows"])
        and spx["authority"] == "none",
        "trial inventory",
    )
    row = rows["probe.score"]
    failures = [t for t in row["trials"] if t["outcome"]["kind"] != "returned"]
    inputs = [t["arguments"][0] for t in row["trials"]]
    require(
        len(inputs) == len(set(inputs))
        and set(inputs)
        == (
            {"0"}
            if case == "narrowed_pre"
            else {str(-(1 << 63)), "-1", "0", "1", str((1 << 63) - 1)}
        ),
        "unexpected generated inputs",
    )
    wrong = case == "wrong_body"
    require(
        len(failures) == (4 if wrong else 0)
        and all(t["outcome"]["kind"] == "failed" for t in failures)
        and row["proof"]["status"] == ("refuted" if wrong else "proved"),
        "trial outcome drift",
    )
    return dict(
        vera=v,
        semaprax=dict(
            proof=row["proof"]["status"],
            trials=row["trials"],
            failed=len(failures),
            receipt=m.k.sha256(wire(spx)),
        ),
    )


def execute(compiler, work, counter, source, binary):
    env = {
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
        "TMPDIR": str(work),
        "HOME": str(work),
    }
    python = [sys.executable, "-I", "-B"]

    def invoke(args, expected):
        code, out, err = m.invoke([*python, *args], work, env)
        require(
            not err and code == expected,
            f"unexpected exit {code} from {Path(args[0]).name}: {err[:250]!r}",
        )
        return out

    def cost(raw):
        return m.k.cost(counter, raw)

    common = ["--compiler", compiler, "--scratch", work]
    edits = {}
    for case, (old, new) in EDITS.items():
        a, b = [source["semaprax"][k] for k in (old, new)]
        vera = vera_preview(work, source["vera"][old], source["vera"][new])
        left, right, saved = [
            work / name for name in ("before.spx", "after.spx", "preview.json")
        ]
        left.write_bytes(a)
        right.write_bytes(b)
        args = [
            REVIEW / "preview_edit.py",
            *common,
            "--profile",
            "body",
            "--before",
            left,
            "--after",
            right,
        ]
        code = 3 if case in ("break", "move_and_break", "weaken", "restrict") else 0
        full = invoke(args, code)
        saved.write_bytes(full)
        short = invoke(
            [*args, "--verify", saved, "--compact", "--max-bytes", "2048"], code
        )
        view = validate_pair(case, vera, full, short)
        doc = m.decode(full)
        for key, data in (("before", a), ("after", b)):
            require(
                doc[key]["source"] == m.k.sha256(data)
                and doc[key]["compiler"] == binary,
                "unbound proof",
            )
        require(
            left.read_bytes() == a
            and right.read_bytes() == b
            and saved.read_bytes() == full,
            "input drift",
        )
        edits[case] = dict(
            before=old,
            after=new,
            vera=vera,
            semaprax=view,
            costs=dict(vera=cost(wire(vera)), compact=cost(short), full=cost(full)),
        )
    trials = {}
    for case in m.CASES:
        v, s = source["vera"][case], source["semaprax"][case]
        (work / "probe.vera").write_bytes(v)
        (work / "probe.spx").write_bytes(s)
        bad = case == "wrong_body"
        vera = m.decode(
            invoke(
                [
                    "-m",
                    "vera.cli",
                    "test",
                    "probe.vera",
                    "--json",
                    "--distrust",
                    "--trials",
                    "6",
                ],
                int(bad),
            )
        )
        spx = m.decode(
            invoke(
                [REVIEW / "proof_trials.py", *common, "--source", "probe.spx"],
                3 if bad else 0,
            )
        )
        require(
            (work / "probe.vera").read_bytes() == v
            and (work / "probe.spx").read_bytes() == s
            and spx["compiler"] == binary
            and spx["source"] == m.k.sha256(s),
            "trial source drift",
        )
        trials[case] = validate_trials(case, vera, spx)
    return edits, trials


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    if lsp:
        require(
            lsp.is_absolute() and lsp.is_dir(),
            "absolute trusted LSP dependency directory required",
        )
        sys.path.append(str(lsp))
    files = {
        "driver": Path(__file__).resolve(),
        "compiler": compiler,
        "python": Path(sys.executable),
        "measure": HERE / "measure.py",
        "counter": Path(m.k.__file__).resolve(),
        "common": HERE.parent / "repair_context/common.py",
        "packet": HERE.parent / "kodo/source_packet.py",
        "tokenizers": HERE.parent / "ailang/transfer/local.json",
    }
    for name in ("preview_edit", "proof_delta", "trial_inputs", "proof_trials"):
        files[name] = REVIEW / (name + ".py")

    def capture():
        return dict(
            vera=m.vera_identity(),
            dependencies={
                n: importlib.metadata.version(n)
                for n in ("lsprotocol", "attrs", "cattrs", "typing-extensions")
            },
            files={k: m.file_hash(p) for k, p in files.items()},
        )

    tools = capture()
    counter = m.k.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokenizers == m.decode(files["tokenizers"].read_bytes())["tokenizers"],
        "tokenizer drift",
    )
    source = {lang: fixtures(lang) for lang in ("vera", "semaprax")}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        edits, trials = execute(
            compiler, Path(root), counter, source, tools["files"]["compiler"]
        )
    require(capture() == tools, "tool drift")
    return dict(
        schema="semaprax.vera-edit-trial.v1",
        authority="none",
        tools=tools,
        tokenizers=tokenizers,
        sources={
            lang: {name: m.k.cost(counter, raw) for name, raw in states.items()}
            for lang, states in source.items()
        },
        edits=edits,
        trials=trials,
        totals={
            form: {
                unit: sum(e["costs"][form][unit] for e in edits.values())
                for unit in ("bytes", *m.k.PINNED_TOKENIZERS)
            }
            for form in ("vera", "compact", "full")
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--lsp-dir", type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    prior = args.verify.read_bytes() if args.verify else None
    data = wire(run(args.compiler, args.scratch, args.lsp_dir))
    require(prior is None or prior == data, "edit study replay drift")
    sys.stdout.buffer.write(data)
