"""Measure validated postfix compiler projections and dependency traces."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

from common import (
    CheckedFailure,
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    strict_json,
)
import postfix_oracle
import postfix_replay
import postfix_recipe
import postfix_trace


def require(condition):
    if not condition:
        raise CheckedFailure("postfix_measurement", "invalid trace, closure or compiler response")


def check_trace(wire, source, generated, at):
    require(wire.endswith(b"\n") and wire.count(b"\n") == 1 and len(wire) <= 8192)
    doc = strict_json(wire, "postfix trace")
    rows = postfix_oracle.evaluate(source)
    wanted = set(range(len(rows))) if at is None else {at}
    if at is not None:
        # Independently compute the transitive closure by repeatedly scanning
        # all earlier instructions until the set stops growing.
        previous = -1
        while previous != len(wanted):
            previous = len(wanted)
            for index in tuple(wanted):
                wanted.update(rows[index]["inputs"])
    expected_rows = [
        [row["ordinal"], row["offset"], row["token"], row["inputs"], row["value"]]
        for row in rows
        if row["ordinal"] in wanted
    ]
    expected = {
        "schema": postfix_trace.SCHEMA,
        "binding": postfix_trace.binding(source, generated),
        "total": len(rows),
        "selected": at,
        "rows": expected_rows,
    }
    require(dumps(doc) == dumps(expected))
    return doc


def measure_case(name, source, generated, graph, root, counter):
    rows = postfix_oracle.validate(source, generated)
    require(bool(rows) and len(rows) <= 31)
    selected = min(2, len(rows) - 1)
    final = len(rows) - 1
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        directory = Path(tmp)
        input_path, output_path = directory / "program.postfix", directory / "compiled.spx"
        input_path.write_bytes(source)
        output_path.write_bytes(generated)
        cmd = [
            sys.executable,
            "-B",
            str(Path(postfix_trace.__file__).resolve()),
            str(input_path),
            str(output_path),
        ]
        wires = []
        for at in (None, selected, final):
            args = [] if at is None else ["--at", str(at)]
            result = run([*cmd, *args], directory, timeout=30, max_stdout=8192)
            require(result.status == 0 and not result.stderr)
            check_trace(result.stdout, source, generated, at)
            wires.append(result.stdout)
        original = postfix_trace.binding(source, generated)
        recipe_cmd = [sys.executable, "-B", str(Path(postfix_recipe.__file__).resolve())]
        packed = run(
            [*recipe_cmd, "--pack", str(input_path), str(output_path)],
            directory,
            timeout=30,
            max_stdout=2048,
        )
        require(packed.status == 0 and not packed.stderr)
        rebuilt_source, rebuilt_program, full = postfix_recipe.unpack(packed.stdout, original)
        require((source, generated) == (rebuilt_source, rebuilt_program))
        require(postfix_recipe.encode(full) == wires[0])
        recipe_path = directory / "recipe.json"
        recipe_path.write_bytes(packed.stdout)
        unpacked = run(
            [*recipe_cmd, "--unpack", str(recipe_path), "--expect", original],
            directory,
            timeout=30,
            max_stdout=8192,
        )
        require(unpacked.status == 0 and not unpacked.stderr and unpacked.stdout == wires[0])
        # At the byte ceiling preserve length so this tests identity, not size refusal.
        drift = source + b" " if len(source) < 128 else source[:-1] + b"\t"
        require(source != drift)
        for changed_source, changed_generated in ((drift, generated), (source, generated + b" ")):
            input_path.write_bytes(changed_source)
            output_path.write_bytes(changed_generated)
            stale = run([*cmd, "--expect", original], directory, timeout=30, max_stdout=8192)
            require(stale.status == 1 and not stale.stderr)
            refusal = strict_json(stale.stdout, "stale trace")
            require(
                refusal
                == {"schema": postfix_trace.SCHEMA, "error": "stale_binding", "ordinal": None}
            )

    def cost(wire):
        result = {"bytes": len(wire)}
        if counter is not None:
            result.update({name: counter.count(wire, name) for name in PINNED_TOKENIZERS})
        return result

    return {
        "case": name,
        "instructions": len(rows),
        "focus": selected,
        "input": cost(source),
        "generated": cost(generated),
        "graph": cost(graph),
        "trace": cost(wires[0]),
        "recipe": cost(packed.stdout),
        "focused": cost(wires[1]),
        "final": cost(wires[2]),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("--verify-bytes", action="store_true")
    args = parser.parse_args()
    argv = compiler_argv(args.semaprax)
    counter = None if args.verify_bytes else TokenCounter()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        cases = []

        def capture(name, source, generated, graph):
            cases.append(measure_case(name, source, generated, graph, root, counter))

        replay = postfix_replay.replay(argv, root, on_case=capture)
        require(bool(cases) and len(cases) <= 64)
        doc = {
            "schema": "semaprax.postfix-cost.v1",
            "compiler": compiler_identity(argv, root, 30),
            "tokenizers": {} if counter is None else PINNED_TOKENIZERS,
            "replay": replay,
            "cases": cases,
        }
        require(len(json.dumps(doc, ensure_ascii=True, separators=(",", ":")).encode()) <= 30000)
        print(dumps(doc).decode(), end="")


if __name__ == "__main__":
    main()
