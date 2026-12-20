"""Compare standalone source costs and replay every sort/merge observation.

Only checked-in fixture bytes and pinned upstream Git objects become programs;
receipts are untrusted evidence and never provide executable input.
"""

import argparse
import json
from pathlib import Path
import sys
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
PARENT = HERE.parent
sys.path.insert(0, str(PARENT))
from audit_pairs import decode, identical, valid_hash  # noqa: E402
from collection_pairs import encode, observe, oracle, vectors  # noqa: E402
from matched_drivers import single_source  # noqa: E402
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from native_pairs import inputs  # noqa: E402
from verify import PIN, call, file_sha, require, sha  # noqa: E402

EXTRA = {
    "v019": [([1, 2, 3, 4],), ([4, 3, 2, 1],), ([0, 0, -1, 0],)],
    "v020": [([], [1, 2]), ([1, 2], []), ([1], [1]), ([-3, 0, 9], [-4, -3, 7, 10])],
}


def declaration_parts(source):
    """The canonical header includes ID, full signature and ordered contracts."""
    main = b'@id("app.main")\n'
    require(source.count(main) == 1, "main identity")
    before, after = source.split(main)
    require(before.count(b"\n{\n") == 1, "function shape")
    header = before.split(b"\n{\n", 1)[0]
    return header, main + after


def nested_source(original):
    first = (
        b"sorted_values = vec_set<i64>(sorted_values, j, b); "
        b"sorted_values = vec_set<i64>(sorted_values, j + 1usize, a);"
    )
    nested = b"sorted_values = vec_set<i64>(vec_set<i64>(sorted_values, j, b), j + 1usize, a);"
    require(original.count(first) == 1, "nested-control base drift")
    return original.replace(first, nested)


def verify_nested_refusal(compiler, work, original):
    source = nested_source(original)
    require(
        source == (HERE / "v019-nested.spx.refused").read_bytes(),
        "nested-control drift",
    )
    path = work / "refused.spx"
    path.write_bytes(source)
    result = subprocess.run(
        [str(compiler), "check", path.name],
        cwd=work,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=30,
        env={"LC_ALL": "C"},
    )
    diagnostics = result.stdout + result.stderr
    require(
        result.returncode != 0
        and len(diagnostics) <= 65536
        and all(
            code in diagnostics for code in (b"SPX-U105", b"SPX-T252", b"SPX-O107")
        ),
        "nested-control refusal drift",
    )
    return {
        "source_sha256": sha(source),
        "status": result.returncode,
        "diagnostics": ["SPX-U105", "SPX-T252", "SPX-O107"],
    }


def check_prior(task, fixture, cases, pair, matched, ko, counter):
    """Bind every prior element observation and each matched length source."""
    require(
        pair["case"] == task and pair["fixture_sha256"] == sha(fixture),
        "prior fixture drift",
    )
    require(len(pair["vectors"]) == len(cases), "prior vector count")
    require(len(matched) == len(cases), "matched vector count")
    for i, (args, prior, row) in enumerate(
        zip(cases, pair["vectors"], matched, strict=True)
    ):
        expected = oracle(task, args)
        require(
            identical(prior["input"], list(args))
            and identical(prior["expected"], expected)
            and identical(prior["semaprax"], expected)
            and identical(prior["kodo"], expected)
            and prior["outcome"] == "equal",
            "prior observation drift",
        )
        require(len(prior["programs"]) == len(expected), "missing historical element")
        for n, (want, program) in enumerate(
            zip(expected, prior["programs"], strict=True)
        ):
            index = None if n == 0 else n - 1
            source = vectors.source_for(fixture, vectors.main_source(task, args, index))
            require(
                program["source_sha256"] == sha(source)
                and program["stdout_sha256"] == sha(encode([want]))
                and type(program["build_status"]) is int
                and program["build_status"] == 0
                and type(program["run_status"]) is int
                and program["run_status"] == 0
                and valid_hash(program["binary_sha256"]),
                "historical element proof",
            )
        base = vectors.source_for(fixture, vectors.main_source(task, args))
        other = single_source(ko, task, args)
        require(
            row["task"] == task
            and type(row["index"]) is int
            and row["index"] == i
            and row["observation"] == "length"
            and row["semaprax"] == cost(counter, base)
            and row["kodo"] == cost(counter, other)
            and row["kodo_stdout"] == sha(encode(expected[:1]))
            and valid_hash(row["kodo_binary"]),
            "matched driver drift",
        )


def run(args):
    require(
        args.compiler.is_absolute() and args.compiler.is_file(),
        "absolute compiler required",
    )
    require(
        args.kodo.is_absolute() and args.kodo.is_dir(),
        "absolute Kodo checkout required",
    )
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(),
        "absolute scratch directory required",
    )
    # native_pairs also uses tempfile; put all transient native builds on SSD.
    tempfile.tempdir = str(args.scratch)
    compiler_hash = file_sha(args.compiler)
    pair_bytes = (PARENT / "local-collection-pairs.json").read_bytes()
    matched_bytes = (PARENT / "local-matched.json").read_bytes()
    pairs = decode(pair_bytes)
    matched = decode(matched_bytes)
    require(
        pairs["schema"] == "semaprax.kodo-native-collections.v1"
        and pairs["commit"] == PIN,
        "prior receipt identity",
    )
    require(
        matched["schema"] == "semaprax.kodo-matched-driver-cost.v1"
        and matched["pairs_sha256"] == sha(pair_bytes),
        "matched receipt identity",
    )
    counter = TokenCounter()
    pins = [counter.identity(t) for t in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins)
        and pins == matched["tokenizers"],
        "tokenizer identity",
    )
    rows = []
    with tempfile.TemporaryDirectory(prefix="collection-alt-") as temp:
        work = Path(temp)
        path = work / "probe.spx"
        for task in ("v019", "v020"):
            slug, cases = vectors.TASKS[task]
            _, ko, _, identity = inputs(args.kodo, slug)
            original_path = vectors.HERE / (task + ".spx")
            candidate_path = HERE / (task + ".spx")
            original, candidate = (
                original_path.read_bytes(),
                candidate_path.read_bytes(),
            )
            require(
                declaration_parts(original) == declaration_parts(candidate),
                "signature, contracts or entry drift",
            )
            refusal = (
                verify_nested_refusal(args.compiler, work, original)
                if task == "v019"
                else None
            )
            pair = next(x for x in pairs["tasks"] if x["case"] == task)
            require(
                all(pair[key] == value for key, value in identity.items()),
                "upstream identity drift",
            )
            matching = [r for r in matched["rows"] if r["task"] == task]
            check_prior(task, original, cases, pair, matching, ko, counter)
            graph_hashes = []
            for source in (original, candidate):
                path.write_bytes(source)
                call([str(args.compiler), "fmt", path.name, "--check"], work)
                graph = call([str(args.compiler), "graph", path.name], work)
                parsed = json.loads(graph)
                ids = [
                    row.get("id")
                    for row in parsed["nodes"]
                    if row.get("kind") == "function"
                ]
                require(
                    ids.count(task + "." + vectors.NAMES[task]) == 1
                    and ids.count("app.main") == 1,
                    "graph identity",
                )
                graph_hashes.append(sha(graph))
            observations = []
            for case_index, arguments in enumerate([*cases, *EXTRA[task]]):
                expected = oracle(task, arguments)
                programs = []
                for n, want in enumerate(expected):
                    index = None if n == 0 else n - 1
                    source = vectors.source_for(
                        candidate, vectors.main_source(task, arguments, index)
                    )
                    path.write_bytes(source)
                    output = call([str(args.compiler), "run", path.name], work)
                    require(output == encode([want]), "interpreter mismatch")
                    native, proof = observe(args, "semaprax", source, [want])
                    require(native == [want], "native mismatch")
                    programs.append(
                        {
                            "source_sha256": sha(source),
                            "interpreter_stdout_sha256": sha(output),
                            "native": proof,
                        }
                    )
                observations.append(
                    {
                        "input": arguments,
                        "expected": expected,
                        "historical": case_index < len(cases),
                        "programs": programs,
                    }
                )
            require(
                original_path.read_bytes() == original
                and candidate_path.read_bytes() == candidate,
                "fixture drift",
            )
            drivers = []
            for arguments in cases:
                base = vectors.main_source(task, arguments)
                drivers.append(
                    {
                        "original": cost(counter, vectors.source_for(original, base)),
                        "candidate": cost(counter, vectors.source_for(candidate, base)),
                        "kodo": cost(counter, single_source(ko, task, arguments)),
                    }
                )
            rows.append(
                {
                    **identity,
                    "original": cost(counter, original),
                    "candidate": cost(counter, candidate),
                    "kodo": cost(counter, ko),
                    "graph_sha256": graph_hashes,
                    "drivers": drivers,
                    "observations": observations,
                    "nested_refusal": refusal,
                }
            )
    require(
        file_sha(args.compiler) == compiler_hash
        and (PARENT / "local-collection-pairs.json").read_bytes() == pair_bytes
        and (PARENT / "local-matched.json").read_bytes() == matched_bytes,
        "tool or receipt drift",
    )
    return {
        "schema": "semaprax.kodo-collection-alternatives.v1",
        "upstream": PIN,
        "compiler_sha256": compiler_hash,
        "pairs_sha256": sha(pair_bytes),
        "matched_sha256": sha(matched_bytes),
        "tokenizers": pins,
        "tasks": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodo", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(run(parser.parse_args()), sort_keys=True, indent=2))
