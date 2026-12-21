"""Replay complete-file and expression JSON responses without model access."""

import argparse
from pathlib import Path
import json
import subprocess
import sys
import tempfile
from functools import lru_cache

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import prepare as p  # noqa: E402

c = p.c
ORDER = (
    "file-spx",
    "file-ailang",
    "expr-spx-1",
    "expr-ailang-1",
    "expr-ailang-2",
    "expr-spx-2",
)


def load():
    files = {}

    def read(name):
        raw = c.read(HERE / name)
        files[name] = c.digest(raw)
        return raw

    meta = json.loads(read("collection.json"), object_pairs_hook=c.base.unique)
    c.require(
        meta["batch_order"] == list(ORDER)
        and meta["order"] == list(p.TASKS)
        and meta["requested_models"] == ["haiku", "sonnet"],
        "collection order",
    )
    read("prepare.py")
    read("replay.py")
    banks = {}
    for name in ORDER:
        prompt = read("-".join(name.split("-")[:2]) + ".txt")
        rows = c.base.bank_rows(read(name + ".json"), prompt)
        c.require([r["model"] for r in rows] == c.suite.MODELS, "model pairing")
        banks[name] = rows
    return files, banks


def report(spx, ail, scratch):
    c.require(
        all(f.is_absolute() and f.is_file() for f in (spx, ail))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch required",
    )
    c.base.inventory()
    inputs = c.pins(spx, ail)
    files, banks = load()

    @lru_cache(maxsize=256)
    def stage(lang, task, text):
        if lang == "spx":
            return {"project": c.spx_stage(spx, scratch, task, text)}
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            return c.ail_stage(ail, Path(root), task, text)

    @lru_cache(maxsize=256)
    def canonical(lang, task, text, expr):
        if lang == "spx":
            return p.source(
                spx, scratch, task, text, "expressions" if expr else "format-preview"
            )
        if expr:
            text = c.header(task) + "\n  " + text + "\n"
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            return c.ail_format(ail, Path(root), task, text)

    def test(lang, task, text):
        verdict = stage(lang, task, text)
        return dict(
            sha256=c.digest(text.encode()) if text else None,
            phases=verdict,
            passed=c.outcome(verdict),
        )

    controls = {}
    for task in p.TASKS:
        for lang, expressions in (
            ("spx", c.suite.TASKS[task][-2:]),
            ("ailang", c.AIL_CONTROLS[task]),
        ):
            for label, expression in zip(
                ("reference", "mutant"), expressions, strict=True
            ):
                key = f"{task}-{lang}-{label}"
                result = test(lang, task, canonical(lang, task, expression, True))
                expected = "passed" if label == "reference" else "wrong_result"
                for phases in result["phases"].values():
                    c.require(
                        phases
                        == dict(public="passed", hidden=expected, extra=expected),
                        f"{key} control failed {phases}",
                    )
                controls[key] = result

    batches = {}
    for name, rows in banks.items():
        kind, lang = name.split("-")[:2]
        expr = kind == "expr"
        modes = ["formatted"] if expr else ["raw", "formatted"]
        outputs = []
        for row in rows:
            try:
                tasks = p.decode((row["answer"] or "").encode(), expr)
            except ValueError:
                tasks = {}
            scores = {}
            for task in p.TASKS:
                value = tasks.get(task)
                item = {}
                if not expr:
                    item["raw"] = test(lang, task, value)
                text = canonical(lang, task, value, expr) if value else None
                item["formatted"] = test(lang, task, text)
                scores[task] = item
            outputs.append(
                dict(
                    **c.record(row),
                    valid_map=bool(tasks),
                    tasks=scores,
                    accepted={
                        mode: all(s[mode]["passed"] for s in scores.values())
                        for mode in modes
                    },
                )
            )
        batches[name] = dict(
            rows=outputs,
            total_cost=c.costs(outputs),
            passed={
                mode: sum(
                    item[mode]["passed"]
                    for row in outputs
                    for item in row["tasks"].values()
                )
                for mode in modes
            },
        )
    c.require(
        (files, banks) == load() and inputs == c.pins(spx, ail), "replay inputs changed"
    )
    return dict(
        schema="semaprax.validation-transport.v1",
        inputs=inputs,
        files=files,
        seed=c.SEED,
        controls=controls,
        batches=batches,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        sys.stdout.buffer.write(
            c.suite.render(
                report(args.compiler, args.ailang, args.scratch), args.verify
            )
        )
    except (ValueError, OSError, subprocess.TimeoutExpired) as exc:
        print(f"comparison refused: {exc}", file=sys.stderr)
        raise SystemExit(2)
