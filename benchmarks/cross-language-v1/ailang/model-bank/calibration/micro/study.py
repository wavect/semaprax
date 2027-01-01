"""Reproduce the fixed local micro-edit study. See README.md for the pinned tools."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import score
import training
import held
import calibrate as c

MODEL = "c5396e06af294bd101b30dce59131a76d2b773e76950acc870eda801d3ab0515"
REVISION = "qwen2.5-0.5b-instruct-gguf-sha256-" + MODEL
TASKS = {row["id"]: row for row in training.TASKS + held.TASKS}
SYSTEM = ("You edit SEMAPRAX programs. Choose the correct code fragment to replace "
          "@HOLE@. Reply with exactly one listed fragment. Do not explain.")
FLAGS = ["--offline", "--no-conversation", "--no-display-prompt", "--no-warmup",
         "--no-escape", "--no-context-shift", "-ngl", "0", "-t", "2", "-c", "4096",
         "-n", "40", "--temp", "0", "--seed", "671"]
CLIENT = "llama-completion 0.5.0 build 11146 commit 7fe450e19"


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write(path, data):
    with path.open("xb") as stream:
        stream.write(data.encode() if isinstance(data, str) else c._encode(data))


def prompt(task):
    return (task["request"] + "\n\n" + task["source"].replace("@INPUT@", task["public"])
            + "\nOptions:\n" + "\n".join(task["choices"]))


def pins(args):
    tools = [(args.compiler, "semaprax", "0.16.0"), (args.client, "llama-completion", CLIENT)]
    files = [HERE / name for name in ("training.py", "held.py", "score.py", "study.py")]
    files += [HERE.parent / "calibrate.py", HERE.parent.parent / "suite/confidence.py"]
    tools.extend((path, path.name, "1") for path in files)
    return [dict(name=name, version=version, sha256=sha(path)) for path, name, version in tools]


def freeze(args):
    root = args.records
    root.mkdir()
    write(root / "system.txt", SYSTEM)
    for level in c.LEVELS[1:]:
        write(root / (level + ".txt"), (HERE / (level + ".txt")).read_text())
    write(root / "task-selection.json", dict(
        schema=c.TASKS, tasks=sorted(TASKS),
        basis="Four scalar and type warmups. One unseen family per product category. "
              "Three bounded options, one passes both input checks. No model-based filtering."))
    tasks = []
    for task in TASKS.values():
        filename = task["id"] + ".txt"
        write(root / filename, prompt(task))
        tasks.append(dict(id=task["id"], split=task["split"], family=task["family"],
                          category=task["category"], prompt=dict(file=filename),
                          withheld_markers=[task["withheld"]]))
    draft = dict(
        schema=c.DRAFT,
        environment=dict(client=CLIENT, settings=dict(
            flags=FLAGS, python=sys.version.split()[0], grammar="one verbatim option",
            template="ChatML", max_turns=1, repair=False),
            system_prompt=dict(file="system.txt"), toolchain=pins(args), tools=[], skills=[]),
        models=[dict(id="qwen", revision=REVISION, size="small")],
        ladder=[dict(level=level, guidance=None if level == "task_only"
                     else dict(file=level + ".txt")) for level in c.LEVELS],
        task_selection=dict(file="task-selection.json"), tasks=tasks,
        repetitions=dict(calibration=1, held_out=1),
        thresholds=dict(stage="raw", min_success_bps=5000, min_lower_bps=1500,
                        max_refusal_bps=0), order_seed="semaprax-micro-v1")
    write(root / "draft.json", draft)
    plan = c.load_plan(root / "draft.json", freezing=True)
    write(root / "plan.json", plan.plan)
    print("Frozen", plan.sha, plan.contamination)


def request(cell, text):
    options = TASKS[cell["task"]]["choices"]
    grammar = "root ::= " + " | ".join(map(json.dumps, options))
    wire = (f"<|im_start|>system\n{SYSTEM}<|im_end|>\n"
            f"<|im_start|>user\n{text}<|im_end|>\n<|im_start|>assistant\n")
    return grammar, wire


def collect(args, cell, text):
    grammar, wire = request(cell, text)
    command = [args.client, *FLAGS, "-m", args.model, "--grammar", grammar, "-p", wire]
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        start = time.monotonic_ns()
        try:
            result = subprocess.run(command, cwd=root, stdin=subprocess.DEVNULL,
                                    capture_output=True, timeout=60,
                                    env=dict(HOME=root, TMPDIR=root, PATH="/usr/bin:/bin", LC_ALL="C"))
            code, out, err = result.returncode, result.stdout, result.stderr
        except subprocess.TimeoutExpired as exc:
            code, out, err = None, exc.stdout or b"", exc.stderr or b""
        elapsed = (time.monotonic_ns() - start) // 1_000_000
    # Retain exactly the client output and its performance counters. Paths and
    # general machine diagnostics from the rest of stderr stay local.
    perf = [line.split("common_perf_print:", 1)[1].strip()
            for line in err.decode(errors="replace").splitlines() if "common_perf_print:" in line]
    return dict(cell=cell["cell"], grammar=grammar, wire_sha256=c.digest(wire.encode()),
                latency_ms=elapsed, exit=code, stdout=out.decode(), counters=perf)


def attempt(args, cell, text, trace):
    grammar, wire = request(cell, text)
    c.require(trace["cell"] == cell["cell"] and trace["grammar"] == grammar
              and trace["wire_sha256"] == c.digest(wire.encode()), "changed request")
    data = "\n".join(trace["counters"])

    def count(pattern):
        found = re.findall(pattern, data, re.MULTILINE)
        return int(found[0]) if len(found) == 1 else None

    inputs = count(r"^prompt eval time = .*? / +(\d+) tokens")
    outputs = count(r"^eval time = .*? / +(\d+) runs")
    total = count(r"^total time = .*? / +(\d+) tokens")
    if inputs is None or outputs is None or total != inputs + outputs:
        inputs = outputs = None
    status, answer = "unavailable", None
    if trace["exit"] == 0:
        suffix = " [end of text]\n\n\n"
        answer = trace["stdout"].removesuffix(suffix)
        status = "answered" if answer else "refused"
    if status == "answered":
        verdict, failure = score.score(args.compiler, args.scratch, TASKS[cell["task"]], answer)
    else:
        verdict = {step: dict.fromkeys(c.CHECKS, "not_run") for step in ("raw", "formatted")}
        failure = "refusal" if status == "refused" else "provider_error"
        answer = None
    return dict(cell=cell["cell"], kind="first", session="process-" + cell["cell"],
                reported_model=REVISION, prompt_sha256=cell["prompt_sha256"],
                repair_prompt=None, parent_sha256=None, tools=[], skills=[], tool_calls=[],
                status=status, answer=answer, input_tokens=inputs, output_tokens=outputs,
                latency_ms=trace["latency_ms"], verdict=verdict, failure=failure)


def phase(args, study, name, selection=None):
    schedule = c.schedule(study, name, selection)
    bank = {key: schedule[key] for key in ("phase", "plan", "selection", "environment")}
    bank.update(schema=c.BANK, attempts=[])
    folder = args.records / name
    if args.mode == "run":
        folder.mkdir()
    for i, cell in enumerate(schedule["cells"]):
        path = folder / f"{i:02}.json"
        text = schedule["prompts"][cell["prompt_sha256"]]
        c.require(cell["revision"] == REVISION, "different model")
        if args.mode == "run":
            write(path, collect(args, cell, text))
        trace = json.loads(c.read(path))
        row = attempt(args, cell, text, trace)
        bank["attempts"].append(row)
        print(row["cell"], row["failure"], row["input_tokens"], row["output_tokens"], flush=True)
    return persist(args, name + ".json", bank)


def persist(args, name, value):
    path = args.records / name
    if args.mode == "run":
        write(path, value)
    raw = c.read(path)
    c.require(raw == c._encode(value), f"{name}: replay differs")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("freeze", "run", "replay"))
    for name in ("compiler", "client", "model", "records", "scratch"):
        parser.add_argument("--" + name, type=Path, required=name not in ("client", "model"))
    args = parser.parse_args()
    args.compiler = args.compiler.resolve(strict=True)
    if args.mode != "replay":
        if not args.client or not args.model:
            parser.error("--client and --model required")
        args.client = args.client.resolve(strict=True)
        args.model = args.model.resolve(strict=True)
        c.require(sha(args.model) == MODEL, "wrong local model")
    if args.mode == "freeze":
        freeze(args)
        return
    study = c.load_plan(args.records / "plan.json")
    c.require(study.plan == c.load_plan(args.records / "draft.json", freezing=True).plan,
              "plan differs from draft")
    expected = study.plan["environment"]
    if args.mode == "run":
        c.require(expected["toolchain"] == pins(args), "toolchain changed")
    else:
        # A rebuilt compiler may have different bytes. Require exact verdicts.
        print("Compiler matches recorded bytes:", sha(args.compiler) == expected["toolchain"][0]["sha256"])
    calibration = phase(args, study, "calibration")
    selection, _ = c.select(study, calibration)
    selected = persist(args, "selection.json", selection)
    if selection["models"][0]["selected"] is None:
        print("No sufficient level. No held-out collection.")
        return
    final = phase(args, study, "held_out", selection)
    persist(args, "report.json", c.evaluate(study, calibration, selected, final))


if __name__ == "__main__":
    main()
