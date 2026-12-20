"""Measure complete lossless run pages and ordinary check responses on the same files."""

import argparse
from pathlib import Path
import tempfile

from common import (
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    sha256,
    strict_json,
)
from diagnostic_cost import FILE, LATE, reference, replay, require, sample


def names(count, alternating=False):
    lines = ["module many;", "// 👋"]
    for i in range(count):
        value = (
            f"missing{7 * i + 13}"
            if not alternating
            else ("true" if i % 2 else "missing")
        )
        lines.extend([f'@id("many.f{i}")', f"fn f{i}() -> i64 {{ {value} }}"])
    lines.extend(['@id("many.main")', "fn main() -> i64 { 42 }", ""])
    return "\n".join(lines).encode()


def fixtures():
    return {
        "verified": (sample(0), 0),
        "parse_error": ("module many; π".encode(), 1),
        "repeat_8": (sample(8), 9),
        "repeat_32": (sample(32), 33),
        "repeat_512": (sample(512), 513),
        "alternating": (names(64, True), 64),
        "unique": (names(512), 512),
        # Keep the 4096-function source limit while crossing the independent
        # occurrence limit. Both final diagnostics arise inside main.
        "cross_limit": (sample(4095).replace(b"{ lost }", b"{ lost + late }"), 4097),
    }


def cost(pages, counter):
    return {
        "calls": len(pages),
        "bytes": sum(map(len, pages)),
        "wire": sha256(b"".join(pages)),
        **{
            name: sum(counter.count(page, name) for page in pages)
            for name in PINNED_TOKENIZERS
        },
    }


def measure(argv, root):
    counter = TokenCounter()
    data = []
    for name, (source, expected) in fixtures().items():
        path = root / FILE
        path.write_bytes(source)
        cmd = [*argv, "check", FILE]
        legacy = run([*cmd, "--json"], root, timeout=30)
        _, items, _ = reference(legacy)
        require(len(items) == expected and legacy.status == int(expected > 0))

        def collect(mode, code=None):
            def fetch(cursor):
                args = [*cmd, "--diagnostics", str(mode)]
                if code:
                    args += ["--code", code]
                if cursor:
                    args += ["--after", cursor]
                return run(args, root, timeout=30, max_stdout=32768)

            is_run = mode == "runs"
            return replay(
                source, legacy, code, 4096 if is_run else mode, fetch, runs=is_run
            )

        runs = collect("runs")
        require(runs == collect("runs"))
        groups = [
            row
            for page in runs
            for row in strict_json(page, "runs")["rows"]
            if len(row) == 9
        ]
        if name.startswith("repeat") or name == "cross_limit":
            require(groups and items[-1]["code"] == LATE)
        if name == "cross_limit":
            require(len(runs) == 2 and strict_json(runs[0], "runs")["next"] == 4096)
        if name == "unique":
            require(len(runs) > 1 and not groups)
        entry = {
            "case": name,
            "source": sha256(source),
            "diagnostics": expected,
            "runs": len(groups),
            "grouped": sum(row[7] for row in groups),
            "json": cost([legacy.stdout], counter),
            "page128": cost(collect(128), counter),
            "complete": cost(runs, counter),
            "selected": cost(collect("runs", LATE), counter),
            "selection_count": sum(item["code"] == LATE for item in items),
        }
        if expected <= 65:
            entry["page4"] = cost(collect(4), counter)
        if name == "alternating":
            # Code selection must preserve the gaps in the original ordinals.
            require(not groups and entry["selection_count"] == 32)
        require(path.read_bytes() == source)
        data.append(entry)
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--compare", type=Path)
    args = parser.parse_args()
    cmd = compiler_argv(args.semaprax)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        result = {
            "schema": "semaprax.diagnostic-run-cost.v1",
            "compiler": compiler_identity(cmd, root, 30),
            "tokenizers": PINNED_TOKENIZERS,
            "cases": measure(cmd, root),
        }
        if args.compare:
            archived = strict_json(args.compare.read_bytes(), "historical run")
            for key in ("schema", "tokenizers", "cases"):
                require(dumps(result[key]) == dumps(archived[key]))
        print(dumps(result).decode(), end="")
