"""Check ten bounded Kodo benchmark tasks through the SEMAPRAX interpreter."""

import argparse
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import subprocess
import tempfile

PIN = "a39961b478b0b7999ef19307e6844f2fc1f9c81a"
HERE = Path(__file__).resolve().parent
TASKS = (
    "v001-abs-value",
    "v002-clamp",
    "v003-max-two",
    "v004-bounded-add",
    "v005-safe-divide",
    "v006-factorial",
    "v007-fibonacci",
    "v008-gcd",
    "v009-power",
    "v010-int-sqrt",
)
FUNCTIONS = (
    "abs_val",
    "clamp",
    "max_two",
    "bounded_add",
    "safe_div",
    "factorial",
    "fib",
    "gcd",
    "power",
    "isqrt",
)
MAIN = re.compile(rb'@id\("app\.main"\)\nfn main\(\) -> i64\n\{\n    [^\n]*\n\}\n\Z')
CALL = re.compile(r"\b([a-z][a-z0-9_]*)\(\s*(-?\d+(?:\s*,\s*-?\d+)*)\s*\)")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_sha(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return "sha256:" + h.hexdigest()


def call(argv, cwd, timeout=30):
    result = subprocess.run(
        argv,
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=timeout,
        env={"LC_ALL": "C"},
    )
    require(
        len(result.stdout) <= 1_048_576 and len(result.stderr) <= 65536, "output limit"
    )
    require(
        result.returncode == 0,
        f"{Path(argv[0]).name} exit {result.returncode}: {(result.stderr + result.stdout)[:500]!r}",
    )
    return result.stdout


def upstream(repo: Path, relative: str) -> bytes:
    """Read an explicitly pinned blob below bench/vericoding using the Git object store."""
    require(
        isinstance(repo, Path) and repo.is_absolute() and repo.is_dir(),
        "absolute Kodo checkout required",
    )
    require(
        type(relative) is str
        and relative
        and re.fullmatch(r"[A-Za-z0-9_./-]+", relative) is not None,
        "invalid upstream path",
    )
    path = PurePosixPath(relative)
    require(
        not path.is_absolute()
        and all(part not in ("", ".", "..") for part in path.parts)
        and str(path) == relative,
        "invalid upstream path",
    )
    return call(
        [
            "git",
            "--no-replace-objects",
            "-C",
            str(repo),
            "cat-file",
            "blob",
            PIN + ":bench/vericoding/" + relative,
        ],
        repo,
    )


def prompt_cases(task, function):
    require(
        type(task) is dict
        and type(task.get("prompt")) is str
        and type(task.get("checks")) is dict,
        "bad pinned task",
    )
    calls = []
    for match in CALL.finditer(task["prompt"]):
        name, args = match.groups()
        require(name == function, "unexpected prompt function")
        calls.append(
            name + "(" + ", ".join(part.strip() for part in args.split(",")) + ")"
        )
    output = task["checks"].get("output_matches")
    require(type(output) is str and output.endswith("\n"), "missing pinned outputs")
    values = output.splitlines()
    require(
        calls
        and len(calls) == len(values)
        and all(re.fullmatch(r"-?(0|[1-9][0-9]*)", v) for v in values),
        "invalid pinned examples",
    )
    return list(zip(calls, (int(v) for v in values), strict=True))


def source_for(source, expr):
    require(
        type(source) is bytes
        and type(expr) is str
        and CALL.fullmatch(expr) is not None,
        "invalid source or expression",
    )
    match = MAIN.search(source)
    require(match is not None, "canonical main tail missing")
    return (
        source[: match.start()]
        + ('@id("app.main")\nfn main() -> i64\n{\n    ' + expr + "\n}\n").encode()
    )


def verify(compiler: Path, kodo: Path, root: Path):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and kodo.is_absolute()
        and kodo.is_dir(),
        "absolute inputs required",
    )
    require(
        root.is_absolute() and root.is_dir() and not any(root.iterdir()),
        "fresh root required",
    )
    cases = json.loads((HERE / "cases.json").read_bytes())
    require(
        type(cases) is dict and set(cases) == {f"v{i:03}" for i in range(1, 11)},
        "case inventory",
    )
    rows = []
    for i, (task_name, function) in enumerate(zip(TASKS, FUNCTIONS, strict=True), 1):
        name = f"v{i:03}"
        raw_task = upstream(kodo, "tasks/" + task_name + ".json")
        task = json.loads(raw_task)
        require(
            task.get("id") == task_name
            and task.get("solution") == "solutions/" + name + ".ko",
            "pinned task drift",
        )
        solution = upstream(kodo, task["solution"])
        examples = prompt_cases(task, function)
        checks = cases[name]
        require(
            type(checks) is list
            and len(checks) > len(examples)
            and checks[: len(examples)] == [list(pair) for pair in examples],
            "prompt coverage",
        )
        require(
            all(
                type(row) is list
                and len(row) == 2
                and type(row[0]) is str
                and type(row[1]) is int
                and CALL.fullmatch(row[0])
                and row[0].startswith(function + "(")
                for row in checks
            ),
            "invalid cases",
        )
        source = (HERE / (name + ".spx")).read_bytes()
        require(
            MAIN.search(source) is not None and len(source) <= 65536,
            "canonical fixture",
        )
        require(
            source == source_for(source, examples[0][0]),
            "main must exercise first prompt",
        )
        work = root / name
        work.mkdir()
        path = work / "case.spx"
        path.write_bytes(source)
        call([str(compiler), "fmt", path.name, "--check"], work)
        graph_wire = call([str(compiler), "graph", path.name], work)
        graph = json.loads(graph_wire)
        require(
            graph.get("schema")
            == ("semaprax.graph.v10" if i <= 5 else "semaprax.graph.v15"),
            "graph schema",
        )
        nodes = [
            node
            for node in graph["nodes"]
            if node.get("kind") == "function"
            and node.get("id") == name + "." + function
        ]
        require(len(nodes) == 1, "checked function missing")
        node = nodes[0]
        for phase in ("requires", "ensures"):
            entries = node.get(phase + "_graph")
            require(
                type(entries) is list
                and all(
                    type(e) is dict
                    and e.get("type_id") == "bool"
                    and type(e.get("id")) is str
                    for e in entries
                ),
                "invalid checked clauses",
            )
            if task["checks"].get("has_" + phase):
                require(bool(entries), "required contract missing")
        observations = []
        for expr, expected in checks:
            if name == "v010":
                require(
                    expected == math.isqrt(int(CALL.fullmatch(expr)[2])),
                    "floor oracle mismatch",
                )
            path.write_bytes(source_for(source, expr))
            output = call([str(compiler), "run", path.name], work)
            require(
                output == f"{expected}\n".encode(),
                f"{name} wrong result for {expr}: {output!r}",
            )
            observations.append({"call": expr, "value": expected})
        require((HERE / (name + ".spx")).read_bytes() == source, "fixture changed")
        rows.append(
            {
                "case": name,
                "task_sha256": sha(raw_task),
                "kodo_solution_sha256": sha(solution),
                "source_sha256": sha(source),
                "graph_sha256": sha(graph_wire),
                "requires": len(node["requires_graph"]),
                "ensures": len(node["ensures_graph"]),
                "prompt_calls": len(examples),
                "checked_calls": observations,
            }
        )
    return {
        "schema": "semaprax.kodo-vericoding-check.v1",
        "kodo_commit": PIN,
        "compiler_sha256": file_sha(compiler),
        "cases_sha256": sha((HERE / "cases.json").read_bytes()),
        "cases": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--kodo", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = verify(args.compiler, args.kodo, Path(work).resolve())
    print(json.dumps(result, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
