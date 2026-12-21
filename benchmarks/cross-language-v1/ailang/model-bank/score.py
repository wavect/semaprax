"""Replay a public SPX validation bank without invoking any model provider."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
SUITE = HERE.parents[1]
sys.path.insert(0, str(SUITE))
from agent._harness import run_module  # noqa: E402

run = run_module()
TASK = "structured-input-error-handling-v1"
ADAPTER = "semaprax-project"
PUBLIC = SUITE / "tasks" / TASK / "public/semaprax"
HIDDEN = SUITE / "tasks" / TASK / "hidden/semaprax"
CANDIDATE = "src/candidate.spx"
PROMPT = HERE / "prompt.txt"
LIMIT = 1 << 20
HEADER = """module bench.validation.candidate;

@id("bench.validation.validate")
fn validate(kind: i64, version: i64, payload_len: i64) -> i64
{"""
WRONG = (
    HEADER
    + """
    if version != 1 { 2 } else { if kind != 7 { 1 } else { if payload_len < 1 { 3 } else { if payload_len > 64 { 3 } else { 0 } } } }
}
"""
)
# No extra declarations, imports, strings, effect names, comments or calls.
TOKEN = re.compile(
    r"(?:[ \t\n]+|[0-9]+|kind\b|version\b|payload_len\b|if\b|else\b|[{}()]|==|!=|[<>]=?|&&|\|\|)"
)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def read(path):
    require(path.is_file() and not path.is_symlink(), "expected regular file")
    with path.open("rb") as stream:
        raw = stream.read(LIMIT + 1)
    require(0 < len(raw) <= LIMIT, "input size")
    return raw


def unique(pairs):
    require(len(pairs) == len(dict(pairs)), "duplicate key")
    return dict(pairs)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def bank_rows(raw, prompt):
    data = json.loads(raw.decode("utf8"), object_pairs_hook=unique)
    require(
        type(data) is dict
        and set(data) == {"schema", "prompt_sha256", "rows"}
        and data["schema"] == "semaprax.spx-bank.v1"
        and data["prompt_sha256"] == digest(prompt),
        "bank or prompt mismatch",
    )
    rows = data["rows"]
    require(type(rows) is list and 2 <= len(rows) <= 16, "bank size")
    seen = set()
    for row in rows:
        require(
            type(row) is dict
            and set(row)
            == {
                "model",
                "transport",
                "status",
                "answer",
                "input_tokens",
                "output_tokens",
            },
            "unexpected row fields",
        )
        for key in ("model", "transport"):
            require(
                type(row[key]) is str
                and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9./:_+-]{0,127}", row[key]),
                "invalid identity",
            )
        model = row["model"].lower()
        require(
            model not in seen and "latest" not in model, "duplicate or mutable model"
        )
        seen.add(model)
        for key in ("input_tokens", "output_tokens"):
            n = row[key]
            require(
                n is None or (type(n) is int and 0 <= n <= 10_000_000), "invalid usage"
            )
        if row["status"] == "unavailable":
            require(
                all(
                    row[k] is None for k in ("input_tokens", "output_tokens", "answer")
                ),
                "unavailable row contains output",
            )
        else:
            require(
                row["status"] == "answered" and type(row["answer"]) is str,
                "bad answer status",
            )
            row["answer"].encode("utf8")
    return rows


def admitted(text):
    if len(text.encode()) > 8192 or not text.startswith(HEADER):
        return False
    body = text[len(HEADER) :]
    pos, depth = 0, 1
    while pos < len(body):
        match = TOKEN.match(body, pos)
        if not match:
            return False
        pos = match.end()
        if match[0] == "{":
            depth += 1
            if depth > 32:
                return False
        if match[0] == "}":
            depth -= 1
            if not depth:
                return not body[pos:].strip(" \t\n")
    return False


def inventory():
    rows = run.load_json(run.TASKS, run.TASKS_SCHEMA, "tasks")["tasks"]
    (task,) = [r for r in rows if r["id"] == TASK]
    require(
        task["split"] == "validation"
        and task["languages"][ADAPTER]
        == {
            "public": PUBLIC.relative_to(run.ROOT).as_posix(),
            "hidden": HIDDEN.relative_to(run.ROOT).as_posix(),
        },
        "validation split drift",
    )
    adapter = run.resolve_adapters(run.ADAPTERS)[ADAPTER]
    require(
        adapter["implemented"] is True
        and not adapter.get("build_command")
        and adapter["run_command"] == ["{semaprax}", "run", "."]
        and adapter["success"] == {"kind": "stdout_equals", "value": "0"},
        "adapter drift",
    )
    return adapter


def projects():
    public = {"semaprax.toml", "src/app.spx", "src/tests.spx", CANDIDATE}
    for path, names in ((PUBLIC, public), (HIDDEN, {"src/app.spx"})):
        require(
            run.relative_files(path) == names
            and not any(p.is_symlink() for p in path.rglob("*")),
            "unexpected fixture tree",
        )
    require(run.hidden_overlay_problem(PUBLIC, HIDDEN) is None, "empty hidden overlay")
    # Snapshot exact bytes once. Neither phase reads from the other phase's tree.
    return {name: read(PUBLIC / name) for name in sorted(public)}, read(
        HIDDEN / "src/app.spx"
    )


def pins(compiler):
    with compiler.open("rb") as stream:
        tool = hashlib.file_digest(stream, "sha256").hexdigest()
    files = [
        Path(__file__).resolve(),
        SUITE / "run.py",
        SUITE / "agent/_harness.py",
        run.TASKS,
        run.ADAPTERS,
        PROMPT,
        HERE / "collection.json",
    ]
    return dict(
        compiler=tool,
        scorer_files={f.relative_to(SUITE).as_posix(): digest(read(f)) for f in files},
        public=run.digest_tree(PUBLIC),
        hidden=run.digest_tree(HIDDEN),
        host=dict(
            system=platform.system(),
            machine=platform.machine(),
            release=platform.release(),
            python=platform.python_version(),
        ),
    )


DIAGNOSTIC = (
    "error[SPX-G170]: workspace semantic source `src/candidate.spx` is not canonical"
)


def worker(compiler, action):
    """Only this subprocess leads the hardened adapter's process group."""
    policy = run.HardenedExecution(
        environment=dict(os.environ),
        deadline=time.monotonic() + 30,
        output_limit=65536,
        group_id=os.getpid(),
    )
    if action == "_format":
        for flags in ([], ["--check"]):
            status, _, _ = run.run_command(
                [str(compiler), "fmt", CANDIDATE, *flags], Path.cwd(), policy
            )
            if status != 0:
                return "refused"
        return "formatted"
    result = run.stage(Path.cwd(), inventory(), str(compiler), policy)
    if result["passed"]:
        return "passed"
    if result["detail"][0] == "stdout '1', expected '0'":
        return "wrong_result"
    if DIAGNOSTIC in result["detail"]:
        return "SPX-G170"
    return "failed"


def phase(compiler, scratch, sources, action="_stage"):
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root) / "project"
        (work / "src").mkdir(parents=True)
        for name, raw in sources.items():
            (work / name).write_bytes(raw)
        proc = subprocess.Popen(
            [
                sys.executable,
                "-I",
                "-B",
                str(Path(__file__).resolve()),
                action,
                str(compiler),
            ],
            cwd=work,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env={"PATH": "/usr/bin:/bin", "LC_ALL": "C", "TMPDIR": root},
            start_new_session=True,
        )
        try:
            stdout, _ = proc.communicate(timeout=40)
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
        require(proc.returncode == 0, "adapter worker failed")
        if action == "_format":
            require(stdout in (b"formatted\n", b"refused\n"), "formatter worker failed")
            require(
                all(
                    read(work / name) == raw
                    for name, raw in sources.items()
                    if name != CANDIDATE
                ),
                "scaffold drift",
            )
            return read(work / CANDIDATE).decode() if stdout == b"formatted\n" else None
        require(
            stdout in (b"passed\n", b"wrong_result\n", b"failed\n", b"SPX-G170\n"),
            "unknown adapter result",
        )
        require(
            all(read(work / name) == raw for name, raw in sources.items()),
            "staged source drift",
        )
        return stdout.decode().strip()


def evaluate(compiler, scratch, project, overlay, answer):
    source = answer.encode()
    public = project | {CANDIDATE: source}
    hidden = public | {"src/app.spx": overlay}
    return dict(
        public=phase(compiler, scratch, public), hidden=phase(compiler, scratch, hidden)
    )


def tokens(text):
    require(admitted(text), "inadmissible token stream")
    return [t for t in TOKEN.findall(text[len(HEADER) :]) if not t.isspace()]


def recovery(compiler, scratch, project, overlay, answer):
    canonical = phase(
        compiler, scratch, project | {CANDIDATE: answer.encode()}, "_format"
    )
    if (
        not canonical
        or canonical == answer
        or not admitted(canonical)
        or tokens(answer) != tokens(canonical)
    ):
        return dict(outcome="refused", public="not_run", hidden="not_run")
    phases = evaluate(compiler, scratch, project, overlay, canonical)
    return dict(
        outcome="passed" if all(v == "passed" for v in phases.values()) else "failed",
        source_sha256=digest(canonical.encode()),
        **phases,
    )


def score(compiler, scratch, bank):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and os.access(compiler, os.X_OK)
        and scratch.is_absolute()
        and scratch.is_dir()
        and bank.is_absolute(),
        "absolute tools, bank and scratch required",
    )
    raw = read(bank)
    inputs = pins(compiler)
    rows = bank_rows(raw, read(PROMPT))
    inventory()
    project, overlay = projects()

    def execute(text):
        return evaluate(compiler, scratch.resolve(), project, overlay, text)

    positive = execute(project[CANDIDATE].decode())
    negative = execute(WRONG)
    require(
        positive == dict(public="passed", hidden="passed")
        and negative == dict(public="passed", hidden="wrong_result"),
        "validation control drift",
    )
    wrong_raw = WRONG.rstrip("\n")
    require(
        execute(wrong_raw) == dict(public="SPX-G170", hidden="SPX-G170"),
        "canonicality diagnostic drift",
    )
    wrong_recovery = recovery(compiler, scratch.resolve(), project, overlay, wrong_raw)
    require(
        wrong_recovery
        == dict(outcome="failed", source_sha256=digest(WRONG.encode()), **negative),
        "formatter changed the control",
    )
    results = []
    for row in rows:
        answer = row["answer"]
        info = {k: v for k, v in row.items() if k != "answer"}
        info.update(
            answer_sha256=None if answer is None else digest(answer.encode()),
            public="not_run",
            hidden="not_run",
            outcome="unavailable",
        )
        if answer is not None:
            if admitted(answer):
                outcome = execute(answer)
                info.update(outcome)
                info["outcome"] = (
                    "passed"
                    if all(v == "passed" for v in outcome.values())
                    else "failed"
                )
            else:
                info["outcome"] = "refused"
        info["format_only"] = dict(
            outcome="ineligible", public="not_run", hidden="not_run"
        )
        if info["public"] == info["hidden"] == "SPX-G170":
            info["format_only"] = recovery(
                compiler, scratch.resolve(), project, overlay, answer
            )
        results.append(info)
    require(
        read(bank) == raw
        and pins(compiler) == inputs
        and (project, overlay) == projects(),
        "input drift",
    )
    return dict(
        schema="semaprax.spx-bank-score.v1",
        authority="none",
        task=TASK,
        split="validation",
        adapter=ADAPTER,
        inputs=inputs,
        bank_sha256=digest(raw),
        controls=dict(
            reference=positive,
            version_first=negative,
            version_first_without_lf=dict(
                public="SPX-G170", hidden="SPX-G170", format_only=wrong_recovery
            ),
        ),
        format_only_counts={
            k: sum(r["format_only"]["outcome"] == k for r in results)
            for k in ("passed", "failed", "refused", "ineligible")
        },
        total=len(results),
        counts={
            k: sum(r["outcome"] == k for r in results)
            for k in ("passed", "failed", "refused", "unavailable")
        },
        rows=results,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "bank", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        prior = read(args.verify) if args.verify else None
        report = score(args.compiler, args.scratch, args.bank)
        wire = (
            json.dumps(report, indent=2, sort_keys=True, allow_nan=False) + "\n"
        ).encode()
        if prior is not None:
            require(prior == wire == read(args.verify), "bank score mismatch")
        sys.stdout.buffer.write(wire)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"bank refused: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] in ("_stage", "_format"):
        print(worker(Path(sys.argv[2]), sys.argv[1]))
    else:
        raise SystemExit(main())
