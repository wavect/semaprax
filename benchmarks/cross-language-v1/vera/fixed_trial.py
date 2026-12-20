"""Measure fixed-specification alternatives under an ambiguous result contract."""

import argparse
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("vera_measure", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
GRAPH = m.ROOT / "scripts/graph_review"
require = m.require
TARGET = "probe.score"
CASES = {"base": "0", "equal": "0 + 0", "different": "1", "weaken": "-1", "repeat": "1"}


def fixtures(case):
    weak = case == "weaken"
    vp = "true" if weak else "@Int.result >= 0"
    sp = "true" if weak else "result >= 0"
    body = CASES[case]
    vera = f"""public fn score(@Int -> @Int)
  requires(@Int.0 == 1234567)
  ensures({vp})
  effects(pure)
{{
  {body}
}}
"""
    semaprax = f"""module probe;

@id("probe.score")
fn score(x: i64) -> i64
    requires x == 1234567
    ensures {sp}
{{
    {body}
}}

@id("app.main")
fn main() -> i64
    ensures result == 0
{{
    0
}}
"""
    return vera.encode(), semaprax.encode()


def wire(doc):
    return (
        json.dumps(
            doc,
            ensure_ascii=False,
            allow_nan=False,
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()


def check_witness(evidence):
    require(
        evidence["status"] == "difference"
        and evidence["arguments"] == ["1234567"]
        and evidence["predicted"] == ["0", "1"],
        "wrong behavioral prediction",
    )
    left, right = evidence["observations"]
    for row, expected in ((left, "0"), (right, "1")):
        out = row["outcome"]
        require(
            out["kind"] == "returned"
            and out["type"] == "i64"
            and out["value"] == expected
            and row["interpreter"].startswith("sha256:"),
            "wrong interpreter replay",
        )
    return evidence


def validate(ordinary, fixed, short, brief, sources, tools):
    require(
        ordinary["schema"] == "semaprax.batch-preview.v1"
        and fixed["schema"] == "semaprax.behavior-batch.v1"
        and short["schema"] == "semaprax.batch-decisions.v1"
        and brief["schema"] == "semaprax.behavior-decisions.v1"
        and all(d["authority"] == "none" for d in (ordinary, fixed, short, brief)),
        "unexpected output schema",
    )
    require(
        wire(ordinary) == wire(fixed["batch"])
        and ordinary["compiler"] == tools["compiler"]
        and ordinary["tools"]["batch.py"] == tools["ordinary"]
        and fixed["tools"]["behavior_batch.py"] == tools["fixed"]
        and fixed["tools"]["behavior_preview.py"] == tools["symbolic"],
        "profile drift",
    )
    require(
        short["full"] == m.k.sha256(wire(ordinary))
        and brief["full"] == m.k.sha256(wire(fixed)),
        "compact binding",
    )
    base, *edits = sources
    rows = ordinary["rows"]
    expected = [
        [i, m.k.sha256(src), code, index]
        for i, (src, code, index) in enumerate(
            zip(edits, [0, 0, 3, 0], [0, 1, 2, 1], strict=True)
        )
    ]
    require(
        ordinary["baseline"] == m.k.sha256(base)
        and wire(rows) == wire(expected)
        and wire(short["decisions"]) == wire([0, 0, 3, 0]),
        "ordinary decisions",
    )
    require(
        wire(fixed["decisions"]) == wire(brief["decisions"]) == wire([0, 3, 3, 3])
        and fixed["reasons"] == brief["reasons"] == [None, TARGET, TARGET, TARGET]
        and fixed["reason_kinds"]
        == brief["reason_kinds"]
        == ["none", "difference", "preview", "difference"],
        "fixed decisions",
    )
    equal, changed, weakened = fixed["assessments"]
    require(
        equal["status"] == "clear"
        and equal["comparisons"][TARGET]["status"] == "no_difference_found"
        and changed["status"] == "refuted"
        and changed["reason"] == "difference"
        and weakened["status"] == "refuted"
        and weakened["specification"] == [TARGET],
        "assessment mismatch",
    )
    evidence = check_witness(changed["comparisons"][TARGET])
    _, candidate, weak = ordinary["reports"]
    require(
        candidate["contracts"]["status"] == "compatible"
        and weak["contracts"]["status"] == "breaking",
        "contract decisions",
    )
    for result, side in zip(evidence["observations"], ("before", "after"), strict=True):
        proof = candidate[side]
        require(
            proof["revision"] == result["revision"]
            and proof["status"] == "proved"
            and proof["source"] == m.k.sha256(base if side == "before" else edits[1]),
            "witness source drift",
        )
    return evidence


def compare(work, env, compiler, sources, tools, counter):
    paths = []
    summaries = {}
    for case, (vera, spx) in sources.items():
        path = work / (case + ".spx")
        path.write_bytes(spx)
        paths.append(path)
        vfile = work / "probe.vera"
        vfile.write_bytes(vera)
        code, raw, err = m.invoke(
            [
                sys.executable,
                "-I",
                "-B",
                "-c",
                "from vera.cli import main; main()",
                "verify",
                "--json",
                vfile.name,
            ],
            work,
            env,
        )
        summary = m.semantic_verify(raw, code)
        require(
            not err and vfile.read_bytes() == vera and summary["ok"],
            "Vera verifier or source drift",
        )
        summaries[case] = summary

    payloads = {}
    for key, name in (("ordinary", "batch.py"), ("fixed", "behavior_batch.py")):
        command = [
            sys.executable,
            "-I",
            "-B",
            GRAPH / name,
            "--compiler",
            compiler,
            "--scratch",
            work,
            "--before",
            paths[0],
        ]
        for path in paths[1:]:
            command.extend(["--after", path])
        code, raw, err = m.invoke(command, work, env)
        require(code == 3 and not err, f"{key} full refused: {err[:250]!r}")
        receipt = work / (key + ".json")
        receipt.write_bytes(raw)
        code, brief, err = m.invoke(
            [*command, "--verify", receipt, "--compact"], work, env
        )
        require(
            code == 3 and not err and receipt.read_bytes() == raw,
            f"{key} replay refused: {err[:250]!r}",
        )
        payloads[key + "_full"] = raw
        payloads[key + "_compact"] = brief
    data = [s for _, s in sources.values()]
    require([p.read_bytes() for p in paths] == data, "candidate drift")
    ordinary, fixed, short, brief = [
        m.decode(payloads[k])
        for k in ("ordinary_full", "fixed_full", "ordinary_compact", "fixed_compact")
    ]
    evidence = validate(ordinary, fixed, short, brief, data, tools)
    payloads["vera_semantic"] = b"".join(wire(summaries[k]) for k in list(CASES)[1:])
    return dict(
        vera=summaries,
        ordinary=short,
        fixed=brief,
        witness=evidence,
        engine=ordinary["reports"][0]["tools"],
        batch_tools=ordinary["tools"],
        costs={name: m.k.cost(counter, raw) for name, raw in payloads.items()},
    )


def run(compiler, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir(), "private absolute scratch required"
    )
    files = dict(
        compiler=compiler,
        python=Path(sys.executable),
        driver=Path(__file__).resolve(),
        measure=HERE / "measure.py",
        counter=Path(m.k.__file__),
        packet=HERE.parent / "kodo/source_packet.py",
        common=HERE.parent / "repair_context/common.py",
        reference=HERE / "edit-local.json",
        ordinary=GRAPH / "batch.py",
        fixed=GRAPH / "behavior_batch.py",
        symbolic=GRAPH / "behavior_preview.py",
    )

    def pins():
        return {k: m.file_hash(p) for k, p in files.items()}

    tools = pins()
    identity = m.vera_identity()
    counter = m.k.TokenCounter()
    tokens = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokens == m.decode(files["reference"].read_bytes())["tokenizers"],
        "tokenizer drift",
    )
    sources = {name: fixtures(name) for name in CASES}
    with tempfile.TemporaryDirectory(prefix="fixed-trial-", dir=scratch) as root:
        work = Path(root)
        env = dict(HOME=root, TMPDIR=root, LC_ALL="C", PATH="/usr/bin:/bin")
        observed = compare(work, env, compiler, sources, tools, counter)
    require(pins() == tools and m.vera_identity() == identity, "tool drift")
    return dict(
        schema="semaprax.vera-fixed-trial.v1",
        authority="none",
        tools=tools,
        vera=identity,
        tokenizers=tokens,
        observations=observed,
        order=list(CASES)[1:],
        sources={
            case: dict(vera=m.k.sha256(v), semaprax=m.k.sha256(s))
            for case, (v, s) in sources.items()
        },
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        raw = wire(run(args.compiler, args.scratch))
        require(len(raw) <= m.LIMIT, "capture limit")
        if args.verify:
            require(
                args.verify.is_absolute()
                and args.verify.is_file()
                and args.verify.stat().st_size <= m.LIMIT
                and args.verify.read_bytes() == raw,
                "stale fixed trial",
            )
        sys.stdout.buffer.write(raw)
        return 0
    except (
        ValueError,
        TypeError,
        OSError,
        AttributeError,
        KeyError,
        IndexError,
        ImportError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Fixed trial refused. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
