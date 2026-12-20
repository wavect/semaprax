"""Run every bounded collection vector through both native compilers."""

import argparse
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from audit_pairs import collection_value  # noqa: E402
from collections_spx import check as vectors  # noqa: E402
from native_pairs import inputs, native  # noqa: E402
from verify import PIN, file_sha, require, sha  # noqa: E402

MARKER = b"    fn main() -> Int {\n"


def literal(value):
    require(type(value) is int and -1000 <= value <= 1000, "invalid collection literal")
    return f"0 - {-value}" if value < 0 else str(value)


def kodo_driver(source, task, cases):
    require(source.count(MARKER) == 1, "missing or ambiguous main")
    prefix, old = source.split(MARKER)
    require(
        old.endswith(b"        return 0\n    }\n}\n") and b"fn " not in old,
        "unsupported main",
    )
    lines = []
    for i, arguments in enumerate(cases):
        names = []
        for j, arg in enumerate(arguments):
            if type(arg) is list:
                require(len(arg) <= 32, "input limit")
                name = f"items_{i}_{j}"
                lines.append(f"let {name}: List<Int> = list_new()")
                lines.extend(f"list_push({name}, {literal(x)})" for x in arg)
                names.append(name)
            else:
                names.append(literal(arg))
        call = f"{vectors.NAMES[task]}({', '.join(names)})"
        if task in ("v019", "v020"):
            out = f"out_{i}"
            lines.extend(
                [
                    f"let {out}: List<Int> = {call}",
                    f"print_int(list_length({out}))",
                    f"for item_{i} in {out} {{",
                    f"    print_int(item_{i})",
                    "}",
                ]
            )
        else:
            lines.append(f"print_int({call})")
    return (
        prefix
        + MARKER
        + "".join(f"        {line}\n" for line in lines).encode("ascii")
        + b"        return 0\n    }\n}\n"
    )


def oracle(task, args):
    result = collection_value(task, args)
    return [len(result), *result] if isinstance(result, list) else [result]


def encode(values):
    return "".join(f"{n}\n" for n in values).encode("ascii")


def observe(args, lang, source, expected):
    row = native(args, lang, source, encode(expected))
    # A mismatch still has a real, successful execution. Parse exact integer
    # lines before deciding whether a different duplicate index is legitimate.
    require(
        row["outcome"] in ("matched", "mismatch")
        and row["build_status"] == 0
        and row["run_status"] == 0
        and not row["stderr"],
        f"{lang} execution refused: {row}",
    )
    raw = row["stdout"]
    require(
        re.fullmatch(r"(?:[0-9]+\n|-[0-9]+\n)+", raw) is not None,
        "invalid integer stream",
    )
    values = [int(s) for s in raw.splitlines()]
    require(
        len(values) == len(expected) and encode(values) == raw.encode(),
        "output framing",
    )
    return values, dict(
        source_sha256=row["source_sha256"],
        binary_sha256=row["binary_sha256"],
        stdout_sha256=sha(raw.encode()),
        build_status=0,
        run_status=0,
    )


def classify(task, args, expected, ko, spx):
    require(spx == expected, f"{task} SEMAPRAX mismatch on {args}: {spx} vs {expected}")
    if ko == expected:
        return "equal"
    if task == "v018" and len(ko) == 1:
        items, needle = args
        if 0 <= ko[0] < len(items) and items[ko[0]] == needle:
            return "other_matching_duplicate"
    raise ValueError(f"{task} Kodo mismatch on {args}: {ko} vs {expected}")


def run(args):
    tools = {
        k: getattr(args, k) for k in ("compiler", "kodoc", "runtime", "z3_library")
    }
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values()),
        "absolute artifacts required",
    )
    before = {name: file_sha(path) for name, path in tools.items()}
    tasks = []
    for task, (slug, cases) in vectors.TASKS.items():
        _, ko, _, identity = inputs(args.kodo, slug)
        path = vectors.HERE / (task + ".spx")
        source = path.read_bytes()
        expected = [oracle(task, a) for a in cases]
        actual, program = observe(
            args,
            "kodo",
            kodo_driver(ko, task, cases),
            [x for group in expected for x in group],
        )
        offset = 0
        comparisons = []
        for case, (arguments, answers) in enumerate(zip(cases, expected, strict=True)):
            values = []
            programs = []
            for n, want in enumerate(answers):
                index = n - 1 if n else None
                body = vectors.main_source(task, arguments, index)
                value, record = observe(
                    args, "semaprax", vectors.source_for(source, body), [want]
                )
                values.extend(value)
                programs.append(record)
            found = actual[offset : offset + len(answers)]
            offset += len(answers)
            outcome = classify(task, arguments, answers, found, values)
            comparisons.append(
                dict(
                    input=arguments,
                    prompt=case < vectors.PROMPT_COUNTS[task],
                    expected=answers,
                    kodo=found,
                    semaprax=values,
                    outcome=outcome,
                    programs=programs,
                )
            )
        require(
            offset == len(actual) and source == path.read_bytes(),
            "source or observation drift",
        )
        tasks.append(
            dict(
                **identity,
                fixture_sha256=sha(source),
                kodo_program=program,
                vectors=comparisons,
            )
        )
    require(
        before == {name: file_sha(path) for name, path in tools.items()}, "tool drift"
    )
    return dict(
        schema="semaprax.kodo-native-collections.v1",
        commit=PIN,
        tools=before,
        tasks=tasks,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("compiler", "kodo", "kodoc", "runtime", "z3-library"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(run(parser.parse_args()), sort_keys=True, indent=2))
