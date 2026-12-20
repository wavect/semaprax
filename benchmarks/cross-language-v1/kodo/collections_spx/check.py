"""Run pinned Kōdo collection prompt vectors against checked SEMAPRAX algorithms."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from verify import call, file_sha, require, sha, upstream  # noqa: E402

TASKS = {
    "v011": (
        "v011-sum-list",
        [([1, 2, 3, 4, 5],), ([10, 20, 30],), ([0],), ([-3, 3],)],
    ),
    "v012": ("v012-min-list", [([5, 3, 8, 1, 9],), ([42, 7, 13],), ([-8],), ([4, 4],)]),
    "v013": ("v013-max-list", [([5, 3, 8, 1, 9],), ([42, 7, 13],), ([-8],), ([4, 4],)]),
    "v014": (
        "v014-linear-search",
        [([3, 1, 4, 1, 5], 1), ([1, 2, 3], 9), ([], 2), ([2, 2], 2)],
    ),
    "v015": (
        "v015-count-positive",
        [([-1, 2, -3, 4, 5],), ([-1, -2, -3],), ([],), ([0, 1],)],
    ),
    "v016": ("v016-running-max", [(5, 3), (5, 10), (0, 0), (-9, -4)]),
    "v017": (
        "v017-safe-get",
        [([10, 20, 30, 40], 0), ([10, 20, 30, 40], 3), ([-5], 0)],
    ),
    "v018": (
        "v018-binary-search",
        [([1, 3, 5, 7, 9], 5), ([1, 3, 5, 7, 9], 4), ([], 4), ([1, 1, 1], 1)],
    ),
    "v019": (
        "v019-bubble-sort",
        [([5, 3, 8, 1, 9],), ([2, 1],), ([],), ([3, -1, 3],), ([7],)],
    ),
    "v020": (
        "v020-merge-sorted",
        [([1, 3, 5], [2, 4, 6]), ([], []), ([-2, 1], [-2, 0]), ([1, 4, 8], [2])],
    ),
}
PROMPT_COUNTS = {
    "v011": 2,
    "v012": 2,
    "v013": 2,
    "v014": 2,
    "v015": 2,
    "v016": 3,
    "v017": 2,
    "v018": 2,
    "v019": 2,
    "v020": 1,
}
NAMES = {
    "v011": "sum_list",
    "v012": "min_list",
    "v013": "max_list",
    "v014": "find_first",
    "v015": "count_positive",
    "v016": "update_max",
    "v017": "safe_get",
    "v018": "binary_search",
    "v019": "bubble_sort",
    "v020": "merge_sorted",
}


def expected(task, args):
    if task == "v011":
        return sum(args[0])
    if task == "v012":
        return min(args[0])
    if task == "v013":
        return max(args[0])
    if task in ("v014", "v018"):
        return next((i for i, value in enumerate(args[0]) if value == args[1]), -1)
    if task == "v015":
        return sum(value > 0 for value in args[0])
    if task == "v016":
        return max(args)
    if task == "v017":
        return args[0][args[1]]
    if task == "v019":
        return sorted(args[0])
    if task == "v020":
        return sorted(args[0] + args[1])
    raise ValueError("unknown task")


def vector(name, items):
    require(
        len(items) <= 32 and all(type(x) is int and -1000 <= x <= 1000 for x in items),
        "input limit",
    )
    require(name in ("values", "other", "items"), "unknown vector binding")
    return f"    let {name} = vec_of<i64>({', '.join(map(str, items))});\n"


def main_source(task, args, index=None):
    name = NAMES[task]
    if task == "v016":
        return f"    {name}({args[0]}, {args[1]})"
    source = vector("values", args[0])
    if task == "v020":
        source += (
            vector("other", args[1])
            + f"    let sorted_values = {name}(values, other);\n"
        )
    elif task == "v019":
        source += f"    let sorted_values = {name}(values, {len(args[0])}usize);\n"
    elif task in ("v011", "v012"):
        source += f"    {name}(values, {len(args[0])}usize)"
    elif task in ("v014", "v018"):
        source += f"    {name}(values, {args[1]})"
    elif task == "v017":
        source += f"    {name}(values, {args[1]}usize)"
    else:
        source += f"    {name}(values)"
    if task in ("v019", "v020"):
        source += (
            "    i64_from_usize(vec_len<i64>(sorted_values))"
            if index is None
            else f"    vec_get<i64>(sorted_values, {index}usize)"
        )
    return source


def source_for(fixture, body):
    marker = b'@id("app.main")\n'
    require(fixture.count(marker) == 1, "main marker")
    prefix = fixture.split(marker, 1)[0]
    return prefix + marker + b"fn main() -> i64\n{\n" + body.encode() + b"\n}\n"


def validate_constructors(graph, inputs):
    # Only the entry point is regenerated. Check constructor metadata there
    # without inferring it from the ordinary expanded calls.
    stack = [next(n for n in graph["nodes"] if n.get("id") == "app.main")["body"]]
    counts = []
    while stack:
        item = stack.pop()
        if isinstance(item, dict):
            if item.get("kind") == "vec_constructor":
                require(
                    item.get("element") == {"kind": "primitive", "name": "i64"}
                    and type(item.get("count")) is int,
                    "constructor metadata",
                )
                counts.append(item["count"])
            stack.extend(reversed(item.values()))
        elif isinstance(item, list):
            stack.extend(reversed(item))
    require(
        counts == [len(x) for x in inputs if isinstance(x, list)], "constructor counts"
    )
    if counts:
        require(graph["schema"] == "semaprax.graph.v81", "unexpected constructor graph")


def check(compiler, kodo):
    compiler = compiler.resolve(strict=True)
    kodo = kodo.resolve(strict=True)
    require(compiler.is_file(), "compiler required")
    results = []
    with tempfile.TemporaryDirectory() as workdir:
        work = Path(workdir)
        path = work / "probe.spx"
        for task, (slug, vectors) in TASKS.items():
            task_bytes = upstream(kodo, "tasks/" + slug + ".json")
            spec = json.loads(task_bytes)
            require(
                spec["id"] == slug and spec["solution"] == f"solutions/{task}.ko",
                "task identity",
            )
            raw = spec["checks"]["output_matches"]
            require(type(raw) is str and raw.endswith("\n"), "missing prompt baseline")
            prompt_expected = [int(value) for value in raw.splitlines()]
            oracle = [expected(task, args) for args in vectors]
            flat = [
                value
                for result in oracle[: PROMPT_COUNTS[task]]
                for value in (result if isinstance(result, list) else [result])
            ]
            require(
                flat == prompt_expected, f"{task} oracle differs from pinned prompt"
            )
            fixture_path = HERE / (task + ".spx")
            fixture = fixture_path.read_bytes()
            path.write_bytes(fixture)
            call([str(compiler), "fmt", path.name, "--check"], work)
            graph = json.loads(call([str(compiler), "graph", path.name], work))
            require(
                type(graph) is dict and type(graph.get("nodes")) is list,
                "invalid graph",
            )
            ids = [
                row.get("id")
                for row in graph["nodes"]
                if isinstance(row, dict) and row.get("kind") == "function"
            ]
            require(
                ids.count(task + "." + NAMES[task]) == 1 and ids.count("app.main") == 1,
                "fixture graph identities",
            )
            validate_constructors(graph, vectors[0])
            observations = []
            for args, result in zip(vectors, oracle, strict=True):
                observed = []
                indices = (
                    [None] + list(range(len(result)))
                    if isinstance(result, list)
                    else [None]
                )
                for index in indices:
                    body = main_source(task, args, index)
                    path.write_bytes(source_for(fixture, body))
                    out = call([str(compiler), "run", path.name], work)
                    want = (
                        len(result)
                        if isinstance(result, list) and index is None
                        else (result[index] if isinstance(result, list) else result)
                    )
                    require(
                        out == f"{want}\n".encode(),
                        f"{task} vector {args} index {index}: {out!r} != {want}",
                    )
                    if index is not None or not isinstance(result, list):
                        observed.append(want)
                observations.append({"input": args, "output": observed})
            require(fixture_path.read_bytes() == fixture, "fixture drift")
            results.append(
                {
                    "case": task,
                    "task_sha256": sha(task_bytes),
                    "fixture_sha256": sha(fixture),
                    "source": fixture_path.name,
                    "prompt_values": flat,
                    "vectors": observations,
                }
            )
    return {
        "schema": "semaprax.kodo-collection-check.v1",
        "compiler_sha256": file_sha(compiler),
        "cases": results,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--kodo", type=Path, required=True)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.kodo.is_absolute(),
        "absolute paths required",
    )
    print(json.dumps(check(args.compiler, args.kodo), sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
