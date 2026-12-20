"""Measure equivalent typed constructor drivers on every collection task."""

import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from collections_spx.check import TASKS, main_source, source_for, vector  # noqa: E402
from measure_lengths import DIRECT, snapshot  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import HERE, PIN, require, upstream  # noqa: E402


def equivalent(task, previous, current):
    # Reconstruct the entire prior main from exactly the same arguments.
    args = TASKS[task][1][0]
    body = main_source(task, args, 0 if task in ("v019", "v020") else None)
    require(source_for(previous, body) == current, "algorithm or driver drift")
    for name, items in zip(("values", "other"), args):
        if not isinstance(items, list):
            continue
        new = vector(name, items)
        old = f"    let mut {name}_building = vec_with_capacity<i64>({len(items)}usize);\n"
        for value in items:
            old += f"    {name}_building = vec_push<i64>({name}_building, {value});\n"
        old += f"    let {name} = {name}_building;\n"
        require(body.count(new) == 1, "missing typed driver")
        body = body.replace(new, old)
    require(source_for(previous, body) == previous, "previous input or driver drift")


def compare(repo):
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    rows = []
    for task in TASKS:
        path = f"collections_spx/{task}.spx"
        previous = snapshot(DIRECT, path)
        current = (HERE / path).read_bytes()
        equivalent(task, previous, current)
        solution = upstream(repo, f"solutions/{task}.ko")
        rows.append(
            dict(
                task=task,
                previous=cost(counter, previous),
                typed=cost(counter, current),
                kodo=cost(counter, solution),
            )
        )
    totals = {
        arm: {
            key: sum(row[arm][key] for row in rows)
            for key in ("bytes", *PINNED_TOKENIZERS)
        }
        for arm in ("previous", "typed", "kodo")
    }
    return dict(
        schema="semaprax.kodo-driver-cost.v1",
        before=DIRECT,
        upstream=PIN,
        tokenizers=pins,
        files=rows,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kodo", required=True, type=Path)
    print(
        json.dumps(
            compare(parser.parse_args().kodo.resolve(strict=True)),
            sort_keys=True,
            indent=2,
        )
    )
