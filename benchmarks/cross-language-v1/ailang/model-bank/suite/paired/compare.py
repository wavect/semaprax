"""Replay paired public SPX and AILANG validation tasks without model access."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import evaluate as suite  # noqa: E402

base = suite.base
require, read, digest = base.require, base.read, base.digest
SANDBOX = HERE.parents[2] / "integers" / "run.sb"
RELEASE = "900c7649b0a0056e3ce677a3e2f7a0928947eeb6fb1e12698c4cc00e4835683a"
SEED = "spx-paired-35-v1"
MODES = {"evaluator": [], "strict_vm": ["--bytecode", "--strict-bytecode"]}
HOST = Path("/usr/bin/sandbox-exec")
PHASES = ("public", "hidden", "extra")
LANGUAGES = ("spx", "ailang", "expression")


def stress(task):
    """32 new triples per task, including signed edges and degenerate cases."""
    edges = {
        "residue": [
            (-(2**63) + 1, 2**63 - 1, 4),
            (2**63 - 1, -1, 7),
            (0, 1, -1),
            (8, 0, -12),
        ],
        "interval": [
            (-(2**63) + 1, -(2**63) + 1, 0),
            (2**63 - 1, 0, 2**63 - 1),
            (4, 9, 2),
            (-2, -2, -2),
        ],
        "quotient": [
            (-1000000, 3, -7),
            (1000000, -3, 8),
            (-1, 0, -3),
            (-999999, -3, 1),
        ],
        "compose": [
            (-1000000, -1000000, -1000000),
            (1000000, -1, 1000000),
            (-3, -8, 0),
            (0, 1, -2),
        ],
    }
    out = edges[task]
    _, _, public, hidden, *_ = suite.TASKS[task]
    for i in range(100):
        if len(out) == 32:
            break
        blob = hashlib.sha256(f"{SEED}/{task}/{i}".encode()).digest()
        row = tuple(
            int.from_bytes(blob[j : j + 4], "little") % 2000001 - 1000000
            for j in (0, 4, 8)
        )
        if row not in out + public + hidden:
            out.append(row)
    require(
        len(out) == len(set(out)) == 32 and not set(out).intersection(public + hidden),
        "bad vectors",
    )
    return out


def checks(task, vectors):
    oracle = suite.TASKS[task][1]
    return [(f"validate({x}, {y}, {z})", oracle(x, y, z)) for x, y, z in vectors]


def spx_app(task):
    old = suite.app(task, False).decode()
    cases = checks(task, stress(task))
    lines = []
    for i in range(4):
        expr = " + ".join(
            f"eq({call}, {value})" for call, value in cases[8 * i : 8 * i + 8]
        )
        lines.append(f"    let c{i} = {expr};")
    tail = "\n".join(lines) + "\n    if c0 + c1 + c2 + c3 == 32 { 0 } else { 1 }\n}\n"
    return (old.split("    let checks = ", 1)[0] + tail).encode()


def ail_app(task, vectors):
    condition = " && ".join(
        f"({call} == {expected})" for call, expected in checks(task, vectors)
    )
    return (
        "module driver\nimport probe (validate)\nexport pure func main() -> int =\n  if "
        + condition
        + " then 0 else 1\n"
    ).encode()


def header(task):
    names = suite.TASKS[task][0].split()
    helper = (
        "pure func positive(x: int) -> int = if x > 0 then x else 0\n\n"
        if task == "compose"
        else ""
    )
    return (
        "module probe\n\n"
        + helper
        + "export pure func validate("
        + ", ".join(n + ": int" for n in names)
        + ") -> int ="
    )


def ail_admitted(task, text):
    if not text or len(text.encode()) > 8192 or not text.startswith(header(task)):
        return False
    tail = text[len(header(task)) :]
    names = suite.TASKS[task][0].split() + ["if", "then", "else"]
    if task == "compose":
        names.append("positive")
    words = re.compile(
        r"[ \t\n]+|[0-9]+|[A-Za-z_][A-Za-z_0-9]*|==|!=|[<>]=?|&&|\|\||[()+*/%,-]"
    )
    depth = 0
    if not tail.strip():
        return False
    while tail:
        m = words.match(tail)
        if not m or tail.startswith(("//", "/*", "--")):
            return False
        word = m[0]
        if (word[0].isalpha() or word[0] == "_") and word not in names:
            return False
        depth += (word == "(") - (word == ")")
        if not 0 <= depth <= 32:
            return False
        tail = tail[m.end() :]
    return depth == 0


def ail_run(binary, work, *args):
    cmd = [
        HOST,
        "-D",
        f"BINARY={binary}",
        "-D",
        f"WORK={work}",
        "-f",
        SANDBOX,
        binary,
        *args,
    ]
    proc = subprocess.run(
        cmd,
        cwd=work,
        env=dict(
            HOME=str(work),
            TMPDIR=str(work),
            AILANG_HOME=str(work),
            PATH="/usr/bin:/bin",
            LC_ALL="C",
        ),
        timeout=15,
        stdin=subprocess.DEVNULL,
        capture_output=True,
    )
    require(len(proc.stdout) + len(proc.stderr) <= 65536, "AILANG output bound")
    return proc.returncode, proc.stdout, proc.stderr


def unavailable():
    return dict.fromkeys(PHASES, "refused")


def classify(status, stdout, stderr):
    if status < 0:
        return f"signal_{-status}"
    if status:
        return f"exit_{status}"
    if stderr:
        return "unexpected_stderr"
    return {b"0\n": "passed", b"1\n": "wrong_result"}.get(stdout, "unexpected")


def ail_stage(binary, work, task, text):
    if not ail_admitted(task, text):
        return {key: unavailable() for key in MODES}
    source = work / "probe.ail"
    source.write_bytes(text.encode())
    driver = work / "driver.ail"
    outputs = {k: {} for k in MODES}
    for phase, vectors in zip(
        PHASES, [*suite.TASKS[task][2:4], stress(task)], strict=True
    ):
        app = ail_app(task, vectors)
        driver.write_bytes(app)
        for key, flags in MODES.items():
            status, stdout, stderr = ail_run(
                binary, work, "run", *flags, "--entry", "main", "driver.ail"
            )
            require(
                read(source) == text.encode() and read(driver) == app,
                "AILANG project drift",
            )
            outputs[key][phase] = classify(status, stdout, stderr)
    return outputs


def ail_format(binary, work, task, text):
    if not ail_admitted(task, text):
        return None
    path = work / "probe.ail"
    path.write_bytes(text.encode())
    status, raw, err = ail_run(binary, work, "fmt", "probe.ail")
    if status or err or not ail_admitted(task, raw.decode()):
        return None
    path.write_bytes(raw)
    if ail_run(binary, work, "fmt", "--check", "probe.ail") != (0, b"", b""):
        return None
    return raw.decode()


def assemble(task, answer):
    if not isinstance(answer, str) or not answer.strip() or len(answer.encode()) > 4096:
        return None
    source = suite.prefix(task) + "\n    " + answer.strip() + "\n}\n"
    words = suite.tokens(task, source)
    if not words:
        return None
    depth = 0
    for word in words:
        depth += (word == "(") - (word == ")")
        if not 0 <= depth <= 32:
            return None
    return source if depth == 0 else None


def spx_fmt(compiler, scratch, task, text):
    if not text or not suite.tokens(task, text):
        return None
    public, _ = suite.project(task)
    canonical = base.phase(
        compiler, scratch, public | {base.CANDIDATE: text.encode()}, "_format"
    )
    return canonical if canonical and suite.tokens(task, canonical) else None


def spx_stage(compiler, scratch, task, text):
    if not text or not suite.tokens(task, text):
        return unavailable()
    public, hidden = suite.project(task)
    result = base.evaluate(compiler, scratch, public, hidden, text)
    result["extra"] = base.phase(
        compiler,
        scratch,
        public | {base.CANDIDATE: text.encode(), "src/app.spx": spx_app(task)},
    )
    return result


# Same controls as the SPX trial, independently expressed with AILANG syntax.
AIL_CONTROLS = {
    "residue": (
        "if m <= 0 then fallback else if x % m < 0 then x % m + m else x % m",
        "if m <= 0 then fallback else x % m",
    ),
    "interval": (
        "if low > high then -2 else if x < low then -1 else if x > high then 1 else 0",
        "if x < low then -1 else if x > high then 1 else 0",
    ),
    "quotient": (
        "if y == 0 then fallback else if x % y != 0 && ((x < 0 && y > 0) || (x > 0 && y < 0)) then x / y - 1 else x / y",
        "if y == 0 then fallback else x / y",
    ),
    "compose": (
        "positive(positive(x) - positive(y)) + positive(z)",
        "positive(x - y) + positive(z)",
    ),
}

RETRY_SUFFIX = "The prior response did not contain exactly one expression. Return exactly one expression, with no prose or alternatives.\n"
BANKS = dict(spx=HERE.parent, ailang=HERE, expression=HERE / "expressions")


def responses(task, language):
    path = BANKS[language]
    prompt = read(path / f"{task}.txt")
    raw = read(path / f"{task}.json")
    rows = base.bank_rows(raw, prompt)
    require([r["model"] for r in rows] == suite.MODELS, "models unpaired")
    desc = (
        read(HERE.parent / f"{task}.txt")
        .decode()
        .split(suite.prefix(task) + "\n\n")[1]
        .split("\n\n")[0]
    )
    if language == "ailang":
        desc = desc.replace("SEMAPRAX", "AILANG").replace(
            "signed i64", "signed 64-bit int"
        )
        require(header(task).encode() in prompt, "unexpected declaration")
    require(desc.encode() in prompt, "task description changed")
    return rows


def eligible(task, row):
    return row["status"] == "answered" and assemble(task, row["answer"]) is None


def retry(task, parent, raw, prompt):
    prior = json.loads(raw, object_pairs_hook=base.unique)
    require(
        type(prior) is dict
        and set(prior) == {"schema", "parent", "task", "row", "prompt_sha256"}
        and prior["schema"] == "semaprax.expression-retry.v1"
        and prior["task"] == task
        and eligible(task, parent)
        and digest(parent["answer"].encode()) == prior["parent"]
        and prompt == read(BANKS["expression"] / f"{task}.txt") + RETRY_SUFFIX.encode()
        and prior["prompt_sha256"] == digest(prompt),
        "unbound retry",
    )
    # Apply the same strict row parser as every full-sized bank.
    sentinel = dict(parent, model="schema-control")
    check = dict(
        schema="semaprax.spx-bank.v1",
        rows=[prior["row"], sentinel],
        prompt_sha256=digest(prompt),
    )
    row = base.bank_rows(json.dumps(check).encode(), prompt)[0]
    require(
        row["model"] == parent["model"] and row["transport"] == parent["transport"],
        "retry model drift",
    )
    return row


def pins(spx, ail):
    with ail.open("rb") as stream:
        require(
            hashlib.file_digest(stream, "sha256").hexdigest() == RELEASE,
            "unexpected AILANG executable",
        )
    files = [
        SANDBOX,
        Path(__file__).resolve(),
        HERE / "assemble.py",
        HERE / "batch" / "collection.json",
        BANKS["expression"] / "retry.json",
        BANKS["expression"] / "retry.txt",
    ]
    for folder in (HERE, BANKS["expression"]):
        files.append(folder / "collection.json")
        for task in suite.TASKS:
            files.extend([folder / f"{task}.txt", folder / f"{task}.json"])
    for stem in ("ailang", "tasks"):
        files.extend(HERE / "batch" / (stem + ext) for ext in (".txt", ".json"))
    with HOST.open("rb") as stream:
        host_sha = hashlib.file_digest(stream, "sha256").hexdigest()
    return dict(
        suite=suite.pins(spx),
        host=dict(
            kernel=os.uname().release, machine=os.uname().machine, sandbox=host_sha
        ),
        ailang=RELEASE,
        files={str(f.relative_to(HERE.parents[2])): digest(read(f)) for f in files},
    )


def verdict(phases):
    return all(phases[k] == "passed" for k in PHASES)


def outcome(results):
    return all(verdict(v) for v in results.values())


def record(row):
    answer = row["answer"]
    return dict(
        model=row["model"],
        status=row["status"],
        input_tokens=row["input_tokens"],
        output_tokens=row["output_tokens"],
        answer_bytes=len(answer.encode()) if answer else 0,
    )


def task_run(task, spx, ail, scratch, work):
    cache = {}

    def evaluate(language, text):
        key = (language, text)
        if key not in cache:
            cache[key] = (
                ail_stage(ail, work, task, text)
                if language == "ailang"
                else {"project": spx_stage(spx, scratch, task, text)}
            )
        return cache[key]

    def canonical(language, text):
        return (
            ail_format(ail, work, task, text)
            if language == "ailang"
            else spx_fmt(spx, scratch, task, text)
        )

    controls = {}
    for language in ("spx", "ailang"):
        expressions = (
            AIL_CONTROLS[task] if language == "ailang" else suite.TASKS[task][-2:]
        )
        for name, expr in zip(("reference", "mutant"), expressions, strict=True):
            text = (
                header(task) + "\n  " + expr + "\n"
                if language == "ailang"
                else assemble(task, expr)
            )
            formatted = canonical(language, text)
            require(formatted is not None, f"{task} {language} {name} format failed")
            check = evaluate(language, formatted)
            expected = "passed" if name == "reference" else "wrong_result"
            for lane, phases in check.items():
                require(
                    phases == dict(public="passed", hidden=expected, extra=expected),
                    f"{task} {language} {lane} {name} control failed {phases}",
                )
            controls[f"{language}_{name}"] = check
    rows = []
    for language in LANGUAGES:
        for row in responses(task, language):
            answer = row["answer"]
            kind = "ailang" if language == "ailang" else "spx"
            text = assemble(task, answer) if language == "expression" else answer
            item = dict(task=task, route=language, **record(row))
            # The expression route has a fixed wrapper and never earns raw-file credit.
            if language != "expression":
                item["raw"] = evaluate(kind, text)
            formatted = canonical(kind, text)
            item["formatted"] = evaluate(kind, formatted)
            item["canonical_sha256"] = digest(formatted.encode()) if formatted else None
            if language == "expression" and eligible(task, row):
                path = BANKS[language]
                other = retry(
                    task, row, read(path / "retry.json"), read(path / "retry.txt")
                )
                repair = canonical(kind, assemble(task, other["answer"]))
                item["retry"] = dict(
                    **record(other),
                    formatted=evaluate(kind, repair),
                    canonical_sha256=digest(repair.encode()) if repair else None,
                )
            rows.append(item)
    return dict(
        task=task,
        controls=controls,
        rows=rows,
        vectors=dict(
            public=len(suite.TASKS[task][2]),
            hidden=len(suite.TASKS[task][3]),
            extra=len(stress(task)),
        ),
        extra_sha256=digest(json.dumps(stress(task), separators=(",", ":")).encode()),
    )


def costs(group):
    return {
        k: sum(r[k] for r in group) if all(r[k] is not None for r in group) else None
        for k in ("input_tokens", "output_tokens", "answer_bytes")
    }


def summary(rows):
    results = {}
    for lang in LANGUAGES:
        subset = [r for r in rows if r["route"] == lang]
        require(len(subset) == len(suite.TASKS) * len(suite.MODELS), "incomplete cells")
        repeats = [r["retry"] for r in subset if "retry" in r]
        attempts = subset + repeats

        results[lang] = dict(
            total=len(subset),
            attempts=len(attempts),
            first_cost=costs(subset),
            total_cost=costs(attempts),
            raw=None
            if lang == "expression"
            else sum(outcome(r["raw"]) for r in subset),
            formatted=sum(outcome(r["formatted"]) for r in subset),
            after_retry=sum(outcome(r.get("retry", r)["formatted"]) for r in subset),
        )
    return results


def split_batch(answer):
    """Never select a favorite from duplicate or unrecognized records."""
    fields = dict.fromkeys(suite.TASKS)
    if not answer:
        return fields
    seen = set()
    for line in answer.removesuffix("\n").split("\n"):
        label, sep, body = line.partition("=")
        key = label.strip(" \t")
        if not sep or key not in fields:
            return dict.fromkeys(suite.TASKS)
        fields[key] = None if key in seen else body.strip(" \t") or None
        seen.add(key)
    return fields


def batch_rows(language):
    stem = HERE / "batch" / ("tasks" if language == "spx" else "ailang")
    prompt = read(stem.with_suffix(".txt"))
    for task in suite.TASKS:
        spec = read(BANKS["expression"] / f"{task}.txt").decode().splitlines()[0]
        if language == "ailang":
            spec = (
                spec.replace("SEMAPRAX", "AILANG")
                .replace("signed i64", "signed 64-bit int")
                .replace(" i64", " int")
            )
        require(
            (task + "= " + spec).encode() in prompt.splitlines(), "batch task drift"
        )
    rows = base.bank_rows(read(stem.with_suffix(".json")), prompt)
    require([row["model"] for row in rows] == suite.MODELS, "batch models unpaired")
    return rows


def score_batch(language, spx, ail, scratch):
    rows = []
    for row in batch_rows(language):
        tasks = {}
        for task, answer in split_batch(row["answer"]).items():
            if language == "spx":
                text = spx_fmt(spx, scratch, task, assemble(task, answer))
                phases = {"project": spx_stage(spx, scratch, task, text)}
            else:
                source = header(task) + "\n    " + answer + "\n" if answer else None
                with tempfile.TemporaryDirectory(dir=scratch) as root:
                    work = Path(root)
                    text = ail_format(ail, work, task, source)
                    phases = ail_stage(ail, work, task, text)
            tasks[task] = dict(
                formatted=phases,
                canonical_sha256=digest(text.encode()) if text else None,
            )
        rows.append(dict(**record(row), tasks=tasks))
    return dict(
        rows=rows,
        total_cost=costs(rows),
        total=len(rows) * len(suite.TASKS),
        formatted=sum(
            outcome(t["formatted"]) for row in rows for t in row["tasks"].values()
        ),
    )


def report(spx, ail, scratch):
    require(
        all(p.is_absolute() and p.is_file() for p in (spx, ail))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch required",
    )
    inputs = pins(spx, ail)
    base.inventory()
    items = []
    for task in suite.TASKS:
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            items.append(task_run(task, spx, ail, scratch, Path(root)))
    rows = [r for item in items for r in item["rows"]]
    require(sum("retry" in r for r in rows) == 1, "retry inventory mismatch")
    batches = {lang: score_batch(lang, spx, ail, scratch) for lang in ("spx", "ailang")}
    require(pins(spx, ail) == inputs, "input drift")
    return dict(
        schema="semaprax.paired-expression-bank.v1",
        inputs=inputs,
        seed=SEED,
        tasks=items,
        summary=summary(rows),
        batches=batches,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        data = report(args.compiler, args.ailang, args.scratch)
        sys.stdout.buffer.write(suite.render(data, args.verify))
    except (ValueError, OSError, TimeoutError, subprocess.TimeoutExpired) as error:
        print(f"comparison refused: {error}", file=sys.stderr)
        raise SystemExit(2)
