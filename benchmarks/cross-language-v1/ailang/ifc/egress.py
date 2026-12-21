"""Exercise checked filesystem flow review without running the source programs."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parents[3] / "scripts" / "graph_review"
sys.path.insert(0, str(HERE.parents[1]))
from repair_context.common import TokenCounter  # noqa: E402

ROOT = "sample.run"
TEMPLATE = """module sample;
permit { fs.read, fs.write }
@id("sample.main") fn main()->i64 { 0 }
@id("sample.size") fn size()->usize uses { fs.read } {
    let path=[97u8];
    let data=file_read(array_as_slice(path),1usize,1usize);
    byte_len(bytes_as_slice(data))
}
@id("sample.publish") fn publish(n:usize)->bool uses { fs.write } {
    let out=[98u8];
    file_write_new(array_as_slice(out),1usize,array_as_slice(out),n)==0usize
}
@id("sample.delegate") fn delegate(n:usize)->bool uses { fs.write } { publish(n) }
@id("sample.ignore") fn ignore(n:usize)->usize { 1usize }
@id("sample.run") fn run()->bool uses { fs.read, fs.write } {
    BODY
}
"""
CASES = {
    "direct": ("publish(size())", "data", 1),
    "helper": ("delegate(size())", "data", 1),
    "ignored": ("publish(ignore(size()))", None, 0),
    "clean": ("let unused=size(); publish(1usize)", None, 0),
    "branch": (
        "if size()==0usize { publish(1usize) } else { false }",
        "control_site",
        1,
    ),
    "value-selected": (
        "publish(if size()==0usize { 1usize } else { 0usize })",
        "control_value",
        1,
    ),
    "repeated": ("let first=publish(size()); publish(size())", "data", 2),
    "joined": (
        "publish(if size()==size() { 1usize } else { 0usize })",
        "control_value",
        2,
    ),
    "lazy": ("size()==0usize || publish(1usize)", "control_site", 1),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def measure(compiler, scratch):
    require(compiler.is_absolute() and scratch.is_absolute(), "absolute paths required")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        base = ["--compiler", compiler, "--scratch", work, "--function", ROOT]

        def run(script, opts, expected=0):
            start = time.perf_counter_ns()
            p = subprocess.run(
                [sys.executable, "-I", "-B", SCRIPTS / script, *base, *opts],
                capture_output=True,
                timeout=60,
                cwd=work,
            )
            ms = (time.perf_counter_ns() - start) / 1e6
            require(
                p.returncode == expected and not p.stderr,
                (script, p.returncode, p.stderr[:250], p.stdout[:180]),
            )
            return p.stdout, ms

        def policy(name, maximum):
            path = work / (name + ".json")
            rules = (
                [
                    dict(
                        source="source-0",
                        sink="sink-0",
                        kind="data",
                        role="payload_length",
                        branch=None,
                        max_witnesses=maximum,
                    )
                ]
                if maximum
                else []
            )
            path.write_text(
                json.dumps(
                    dict(
                        schema="semaprax.fs-egress-policy.v1",
                        function=ROOT,
                        rules=rules,
                    )
                )
            )
            return path

        deny = policy("deny", 0)
        one = policy("one", 1)
        two = policy("two", 2)
        paths, observations = {}, {}
        for name, (body, kind, count) in CASES.items():
            src, sel = work / (name + ".spx"), work / (name + ".json")
            src.write_text(TEMPLATE.replace("BODY", body))
            sel.write_bytes(run("fs_flow_select.py", ["--source", src])[0])
            paths[name] = src, sel
            raw, _ = run(
                "fs_egress.py",
                ["--source", src, "--selection", sel, "--policy", deny],
                3 if count else 0,
            )
            report = json.loads(raw)
            rows = report["sides"]["after"]["flow"]["findings"]
            require(
                len(rows) == count and all(x["kind"] == kind for x in rows),
                (name, rows),
            )
            if count:
                expected_role = (
                    "execution" if kind == "control_site" else "payload_length"
                )
                require(
                    all(
                        x["role"] == expected_role
                        and x["source_calls"]
                        and x["sink_calls"]
                        for x in rows
                    ),
                    name,
                )
                require(len({tuple(x["source_calls"]) for x in rows}) == count, name)
                if name == "repeated":
                    require(len({tuple(x["sink_calls"]) for x in rows}) == count, name)
                if name == "helper":
                    require(len(rows[0]["sink_calls"]) == 2, name)
                if kind == "control_site":
                    require(
                        rows[0]["branch"]
                        == ("then" if name == "branch" else "rhs_false"),
                        name,
                    )
            observations[name] = [report["decision"], kind, len(rows)]

        def pair(old, old_policy, new, new_policy):
            return [
                "--before",
                paths[old][0],
                "--before-selection",
                paths[old][1],
                "--before-policy",
                old_policy,
                "--source",
                paths[new][0],
                "--selection",
                paths[new][1],
                "--policy",
                new_policy,
                "--deny-widening",
            ]

        lanes = {
            "source": (
                pair("direct", one, "repeated", one),
                ["excess"],
                ["count_increased", "new_excess"],
            ),
            "policy": (
                pair("repeated", one, "repeated", two),
                ["widened"],
                ["widened", "resolved_excess"],
            ),
            "unused": (pair("clean", deny, "clean", one), ["widened"], ["widened"]),
        }
        results = {}
        order = list(lanes)
        for i in range(3):
            for name in order[i:] + order[:i]:
                opts, reasons, changes = lanes[name]
                wire, generate = run("fs_egress.py", opts, 3)
                doc = json.loads(wire)
                require(
                    doc["reasons"] == reasons
                    and [c["changes"] for c in doc["changes"]] == [changes],
                    name,
                )
                receipt = work / "receipt.json"
                receipt.write_bytes(wire)
                brief, replay = run(
                    "fs_egress.py",
                    [*opts, "--verify", receipt, "--max-bytes", "1024"],
                    3,
                )
                view = json.loads(brief)
                require(
                    len(brief) <= 1024
                    and view["omitted"] == 0
                    and view["reasons"] == reasons
                    and view["evidence"]
                    == "sha256:" + hashlib.sha256(wire).hexdigest(),
                    name,
                )
                data = results.setdefault(
                    name, dict(full=wire, brief=brief, generate_ms=[], replay_ms=[])
                )
                require(
                    data["full"] == wire and data["brief"] == brief, "unstable evidence"
                )
                data["generate_ms"].append(generate)
                data["replay_ms"].append(replay)
    tokenizer = TokenCounter()
    for data in results.values():
        for key in ("full", "brief"):
            wire = data[key]
            data[key] = dict(
                bytes=len(wire), o200k_base=tokenizer.count(wire, "o200k_base")
            )
        for key in ("generate_ms", "replay_ms"):
            data[key] = round(statistics.median(data[key]), 2)
    return dict(observations=observations, medians_of=3, lanes=results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(measure(args.compiler, args.scratch), sort_keys=True))
