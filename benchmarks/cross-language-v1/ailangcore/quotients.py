"""Checked SEMAPRAX division and remainder for the paired signed-integer study."""

import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import execution as e  # noqa: E402

s = e.s
MIN = -(1 << 63)
PAIRS = ((8, 2), (7, 2), (-7, 2), (7, -2), (-7, -2), (7, 0), (MIN, -1))
OPERATORS = {"div": "/", "mod": "%"}
FILES = tuple(name for name in e.FILES if name != "app.aibc1")
WEB = """
import { readFileSync } from 'node:fs';
import { instantiateBytes, semanticStatus } from './web/semaprax.js';
const { instance } = await instantiateBytes(readFileSync('web/app.wasm'));
try {
  const value = instance.exports.semaprax_main();
  if (typeof value !== 'bigint') throw Error('expected i64');
  console.log(value.toString());
} catch (error) {
  const status = semanticStatus(error);
  if (!status) throw error;
  console.error(JSON.stringify(status));
  process.exitCode = 1;
}
"""


def cases():
    for op in OPERATORS:
        for a, b in PAIRS:
            yield f"{op}:{a}:{b}", op, a, b


def oracle(op, a, b):
    if b == 0:
        return "failure:4" if op == "div" else "failure:6"
    if (a, b) == (MIN, -1):
        return "failure:5" if op == "div" else "failure:7"
    # Divide nonnegative magnitudes, then restore the quotient sign. Python's
    # signed // would round toward negative infinity for a mixed-sign pair.
    q = abs(a) // abs(b)
    if (a < 0) != (b < 0):
        q = -q
    return q if op == "div" else a - q * b


def source(op, a, b, enc):
    left = "(-9223372036854775807 - 1)" if a == MIN else str(a)
    expr = f"{left} {OPERATORS[op]} {b}"
    text = (
        'module ratio;\n\n@id("app.main")\nfn main() -> i64\n{\n    ' + expr + "\n}\n"
    )
    return dict(text=text, **s.costs(text.encode(), enc))


def answers(op, a, b):
    result = oracle(op, a, b)
    if isinstance(result, int):
        return {
            mode: dict(exit=0, stdout=f"{result}\n", stderr="")
            for mode in ("interpreter", "native", "web")
        }

    code = int(result.split(":")[1])
    name = "division" if op == "div" else "remainder"
    reason = "by zero" if b == 0 else "overflow"
    tag = dict(
        schema="semaprax.status.v1", domain_id="semaprax.arithmetic.v1", code=code
    )
    cli = (
        "single-file execution failed with language status "
        f"semaprax.status.v1/semaprax.arithmetic.v1/{code} ({name} {reason})\n"
    )
    # Native exposes only the operation and the common arithmetic exit code.
    native = f"SEMAPRAX checked arithmetic failure: invalid {name}\n"
    return {
        "interpreter": dict(exit=1, stdout="", stderr=cli),
        "native": dict(exit=71, stdout="", stderr=native),
        "web": dict(
            exit=1, stdout="", stderr=json.dumps(tag, separators=(",", ":")) + "\n"
        ),
    }


def located(op, a, b):
    """The answers of later interpreters, which also name the failing expression."""
    result = answers(op, a, b)
    if isinstance(oracle(op, a, b), str):
        left = "(-9223372036854775807 - 1)" if a == MIN else str(a)
        result["interpreter"]["stderr"] += (
            f"  fault: {left} {OPERATORS[op]} {b} in app.main\n"
            f"  operands: {a} {OPERATORS[op]} {b}\n  source: main.spx:6:5\n"
        )
    return result


def validate(rows: dict, enc: dict) -> None:
    """Check stored observations without executing a compiler or any archived code."""
    e.require(
        isinstance(rows, dict) and set(rows) == {key for key, *_ in cases()}, "case set"
    )
    for key, op, a, b in cases():
        row = rows[key]
        e.require(
            isinstance(row, dict)
            and set(row) == {"source", "expected", "runs", "artifacts"},
            key,
        )
        for field, value in (
            ("source", source(op, a, b, enc)),
            ("expected", oracle(op, a, b)),
        ):
            # JSON comparison distinguishes 0/1 from false/true.
            e.require(s.encode(row[field]) == s.encode(value), (key, field))
        forms = [s.encode(form(op, a, b)) for form in (answers, located)]
        e.require(s.encode(row["runs"]) in forms, (key, "runs"))
        artifacts = row["artifacts"]
        e.require(
            isinstance(artifacts, dict) and set(artifacts) == set(FILES), (key, "files")
        )
        for name, info in artifacts.items():
            e.require(
                isinstance(info, dict)
                and set(info) == {"bytes", "sha256"}
                and type(info["bytes"]) is int
                and info["bytes"] > 0
                and isinstance(info["sha256"], str)
                and re.fullmatch("[0-9a-f]{64}", info["sha256"]),
                (key, name),
            )


def run(compiler: Path, node: Path, work: Path, enc: dict) -> dict:
    rows = {}
    for number, (key, op, a, b) in enumerate(cases()):
        folder = work / str(number)
        folder.mkdir()
        program = source(op, a, b, enc)
        path = folder / "main.spx"
        raw = program["text"].encode()
        path.write_bytes(raw)
        e.observation([compiler, "fmt", path.name], folder, 0, "")
        e.require(path.read_bytes() == raw, (key, "canonical source"))
        e.observation([compiler, "fmt", path.name, "--check"], folder, 0, "")
        for target, label in (("native", "native executable"), ("web", "web package")):
            e.observation(
                [compiler, "build", path.name, "--target", target, "-o", target],
                folder,
                0,
                f"built {label} {target}\n",
            )
        artifacts = {name: e.file_info(folder / name) for name in FILES}
        runs = {}
        plain, position = answers(op, a, b), located(op, a, b)
        for mode, command in (
            ("interpreter", [compiler, "run", path.name]),
            ("native", ["./native"]),
            ("web", [node, "--input-type=module", "-e", WEB]),
        ):
            want, later = plain[mode], position[mode]
            args = (command, folder, want["exit"], want["stdout"])
            try:
                runs[mode], _ = e.observation(*args, err=later["stderr"])
            except ValueError:
                runs[mode], _ = e.observation(*args, err=want["stderr"])
        e.require(path.read_bytes() == raw, (key, "source drift"))
        e.require(
            artifacts == {name: e.file_info(folder / name) for name in FILES},
            (key, "artifact drift"),
        )
        rows[key] = dict(
            source=program, expected=oracle(op, a, b), runs=runs, artifacts=artifacts
        )
    validate(rows, enc)
    return rows
