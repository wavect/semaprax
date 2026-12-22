"""Replay four SPX tasks offline, preserving every raw model answer."""

import argparse
import json
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import score as base  # noqa: E402

require, read, digest = base.require, base.read, base.digest
# Independent integer oracles. No host floats or compiler-produced expectations.
TASKS = {
    "residue": (
        "x m fallback",
        lambda x, m, f: x % m if m > 0 else f,
        [(5, 3, 7), (8, 4, 0), (7, 0, 9)],
        [
            (-7, 3, 4),
            (-6, 3, 9),
            (1, -1, 8),
            (2**63 - 2, 2**63 - 1, 0),
            (-(2**63) + 1, 11, 0),
        ],
        "if m <= 0 { fallback } else { if x % m < 0 { x % m + m } else { x % m } }",
        "if m <= 0 { fallback } else { x % m }",
    ),
    "interval": (
        "x low high",
        lambda x, lo, hi: -2 if lo > hi else -1 if x < lo else int(x > hi),
        [(1, 2, 7), (4, 2, 7), (9, 2, 7)],
        [(0, 2, 1), (-4, -4, -1), (-1, -4, -1), (7, 7, 7), (-8, -7, 4)],
        "if low > high { -2 } else { if x < low { -1 } else { if x > high { 1 } else { 0 } } }",
        "if x < low { -1 } else { if x > high { 1 } else { 0 } }",
    ),
    "quotient": (
        "x y fallback",
        lambda x, y, f: x // y if y else f,
        [(7, 3, 5), (0, 7, 5), (1, 0, 12)],
        [(-7, 3, 0), (7, -3, 0), (-7, -3, 0), (-6, 3, 0), (1, -1000000, 7)],
        "if y == 0 { fallback } else { if x % y != 0 && (x < 0) != (y < 0) { x / y - 1 } else { x / y } }",
        "if y == 0 { fallback } else { x / y }",
    ),
    "compose": (
        "x y z",
        lambda x, y, z: max(0, max(0, x) - max(0, y)) + max(0, z),
        [(9, 2, 1), (3, 3, 1), (5, 7, 0)],
        [(-9, -12, 1), (0, -1, -1), (5, -1, 2), (-2, 8, 7), (1000000, 0, -1)],
        "positive(positive(x) - positive(y)) + positive(z)",
        "positive(x - y) + positive(z)",
    ),
}
MODES = ("raw", "add_lf", "formatter")
MODELS = ["claude-haiku-5-5", "claude-sonnet-5-5"]


def prefix(task):
    params = ", ".join(f"{p}: i64" for p in TASKS[task][0].split())
    helper = (
        (
            '@id("bench.validation.positive")\nfn positive(x: i64) -> i64\n'
            "{\n    if x > 0 { x } else { 0 }\n}\n\n"
        )
        if task == "compose"
        else ""
    )
    return (
        "module bench.validation.candidate;\n\n"
        + helper
        + '@id("bench.validation.validate")\nfn validate('
        + params
        + ") -> i64\n{"
    )


def tokens(task, text):
    start = prefix(task)
    if not text.startswith(start) or len(text.encode()) > 8192:
        return None
    symbols = TASKS[task][0].split() + ["if", "else"]
    if task == "compose":
        symbols.append("positive")
    word = re.compile(r"[ \t\n]+|[0-9]+|[a-zA-Z_]\w*|==|!=|[<>]=?|&&|\|\||[{}()+*/%,-]")
    tail = text[len(start) :]
    out = []
    depth = 1
    while tail:
        m = word.match(tail)
        if not m or (m[0][0].isalpha() or m[0][0] == "_") and m[0] not in symbols:
            return None
        s = m[0]
        if s == "/" and tail.startswith(("//", "/*")):
            return None
        tail = tail[m.end() :]
        if not s.isspace():
            out.append(s)
        depth += (s == "{") - (s == "}")
        if depth > 32:
            return None
        if not depth:
            return out if not tail.strip(" \n\t") else None
    return None


def app(task, hidden):
    _, oracle, public, secret, *_ = TASKS[task]
    vectors = secret if hidden else public
    calls = " + ".join(
        f"eq(validate({x}, {y}, {z}), {oracle(x, y, z)})" for x, y, z in vectors
    )
    return (
        """module bench.validation.app;
use function @id("bench.validation.validate") from bench.validation.candidate as validate;

@id("bench.validation.eq")
fn eq(actual: i64, expected: i64) -> i64
{
    if actual == expected { 1 } else { 0 }
}

@id("bench.validation.app.main")
fn main() -> i64
{
"""
        + f"    let checks = {calls};\n    if checks == {len(vectors)} {{ 0 }} else {{ 1 }}\n}}\n"
    ).encode()


def project(task):
    manifest = f"""schema = "semaprax.project.v1"
name = "validation-{task}"
entry = "bench.validation.app"
sources = ["src/app.spx", "src/candidate.spx", "src/tests.spx"]
web_exports = ["bench.validation.validate"]
tests = ["bench.validation.tests"]
"""
    public = app(task, False)
    tests = public.replace(b"validation.app", b"validation.tests").replace(
        b"validation.eq", b"validation.tests.eq"
    )
    return {
        "semaprax.toml": manifest.encode(),
        "src/app.spx": public,
        "src/tests.spx": tests,
    }, app(task, True)


def trial(task, compiler, scratch):
    public, hidden = project(task)
    seen = {}

    def run(text):
        if text not in seen:
            result = base.evaluate(compiler, scratch, public, hidden, text)
            seen[text] = dict(source_sha256=digest(text.encode()), **result)
        return seen[text]

    def fmt(text):
        return base.phase(
            compiler, scratch, public | {base.CANDIDATE: text.encode()}, "_format"
        )

    def score(answer):
        original = tokens(task, answer) if answer else None
        if not original:
            return {mode: dict(public="refused", hidden="refused") for mode in MODES}
        lf = answer if answer.endswith("\n") else answer + "\n"
        raw = run(answer)
        added = run(lf)
        canonical = fmt(answer)
        changed = tokens(task, canonical) if canonical else None
        formatted = (
            run(canonical) if changed else dict(public="refused", hidden="refused")
        )
        return dict(
            raw=raw,
            add_lf=added,
            formatter=formatted,
            token_change=None if not changed else original != changed,
        )

    controls = {}
    for name, expr in zip(("reference", "mutant"), TASKS[task][-2:], strict=True):
        candidate = prefix(task) + "\n    " + expr + "\n}\n"
        canonical = fmt(candidate)
        require(
            canonical and tokens(task, canonical),
            f"{task} {name} control format failed",
        )
        result = score(canonical.removesuffix("\n"))
        for mode in ("add_lf", "formatter"):
            expected = "passed" if name == "reference" else "wrong_result"
            require(
                result[mode]["public"] == "passed"
                and result[mode]["hidden"] == expected,
                f"{task} {name} control {mode} failed {result[mode]}",
            )
        require(
            result["raw"]["public"] == result["raw"]["hidden"] == "SPX-G170",
            "raw control drift",
        )
        controls[name] = result
    return score, controls


def pins(compiler):
    files = [Path(__file__).resolve(), HERE / "collection.json"]
    for task in TASKS:
        files += [HERE / f"{task}.json", HERE / f"{task}.txt"]
    return dict(
        base=base.pins(compiler), files={f.name: digest(read(f)) for f in files}
    )


def summary(rows):
    return dict(
        total=len(rows),
        **{
            mode: sum(
                row[mode]["public"] == row[mode]["hidden"] == "passed" for row in rows
            )
            for mode in MODES
        },
    )


def report(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    base.inventory()
    inputs = pins(compiler)
    rows = []
    controls = {}
    for task in TASKS:
        prompt = read(HERE / f"{task}.txt")
        require(prefix(task).encode() in prompt, "interface mismatch")
        bank = base.bank_rows(read(HERE / f"{task}.json"), prompt)
        require([r["model"] for r in bank] == MODELS, "model set mismatch")
        score, controls[task] = trial(task, compiler, scratch)
        for row in bank:
            rows.append(
                dict(
                    task=task,
                    **{k: v for k, v in row.items() if k != "answer"},
                    **score(row["answer"]),
                )
            )
    require(pins(compiler) == inputs, "input drift")
    return dict(
        schema="semaprax.spx-bank-suite.v1",
        inputs=inputs,
        controls=controls,
        rows=rows,
        overall=summary(rows),
        by_model={m: summary([r for r in rows if r["model"] == m]) for m in MODELS},
        by_task={t: summary([r for r in rows if r["task"] == t]) for t in TASKS},
    )


def render(data, verify):
    raw = (json.dumps(data, sort_keys=True, separators=(",", ":")) + "\n").encode()
    require(verify is None or read(verify) == raw, "stale score")
    return raw


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            render(report(args.compiler, args.scratch), args.verify)
        )
    except (ValueError, OSError, TimeoutError) as error:
        print(f"suite refused: {error}", file=sys.stderr)
        raise SystemExit(2)
