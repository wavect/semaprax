"""Score one micro-edit answer offline with an explicit Semaprax compiler.

An answer is executed only when it equals one of the task's own choices. An
unexpected tool result raises ValueError: it is never recorded as a model failure.
"""

from functools import lru_cache
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from calibrate import check_verdict, passed, require  # noqa: E402

HOLE, INPUT = "@HOLE@", "@INPUT@"
SCHEMAS = ("semaprax.interpret.v1", "semaprax.interpret.internal-strings.v1")
STOPPED = ("failed", "fuel_exhausted", "call_depth_exceeded")
# Diagnostic code family to calibrate.py failure category.
FAMILIES = dict(P="syntax", T="type", M="type", C="contract", O="ownership", E="capability")
LITERAL = re.compile(r'-?[0-9]+(?:u8|i32|usize)?|"[^"\\\n]+"')
MAX_STEPS = "100000"
TIMEOUT = 30
NOT_RUN = dict(compile="failed", public="not_run", withheld="not_run")


def _identity(compiler):
    require(compiler.is_absolute() and compiler.is_file(), "compiler: absolute file")
    path = compiler.resolve()
    stat = path.stat()
    return str(path), stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns


def _tool(tool, scratch, source, command, *flags):
    """Run one compiler command on a fresh private file; return the file too."""
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        path = Path(root) / "task.spx"
        path.write_bytes(source.encode())
        result = subprocess.run(
            [tool[0], command, str(path), *flags],
            cwd=root,
            env={"LC_ALL": "C", "TMPDIR": root},
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=TIMEOUT,
        )
        text = path.read_bytes().decode()
    require(command == "fmt" or text == source, f"{command}: changed its input")
    require(result.returncode in (0, 1), f"{command}: exit {result.returncode}")
    return result.returncode, result.stdout.decode(), result.stderr.decode(), text


@lru_cache(maxsize=None)
def _format(tool, scratch, source):
    """The formatted source, or None when the formatter refuses the program."""
    status, _, stderr, text = _tool(tool, scratch, source, "fmt")
    if status == 0:
        return text
    code = re.search(r"^error\[SPX-([A-Z]+)[0-9]+\]", stderr, re.MULTILINE)
    # I and J codes are file and project errors, not properties of the answer.
    require(code and code[1] not in ("I", "J"), "fmt: unexpected failure")
    return None


@lru_cache(maxsize=None)
def _observe(tool, scratch, source):
    """(compile failure or None, value of main or None) for one exact source."""
    status, stdout, _, _ = _tool(tool, scratch, source, "check", "--json")
    rows = [json.loads(line) for line in stdout.splitlines()]
    if status == 1:
        codes = [row["code"] for row in rows if row.get("severity") == "error"]
        require(codes, "check: failed without an error")
        family = re.fullmatch(r"SPX-([A-Z]+)[0-9]+", codes[0])
        require(family and family[1] not in ("I", "J"), f"check: {codes[0]}")
        return FAMILIES.get(family[1], "other_compile"), None
    require(rows and rows[-1].get("status") == "verified", "check: no verification")

    status, stdout, _, _ = _tool(
        tool, scratch, source, "run", "--json", "--max-steps", MAX_STEPS
    )
    lines = stdout.splitlines()
    report = json.loads(lines[-1]) if lines else {}
    # A command with effects, or a backend refusal, has no such payload.
    payload = report.get("payload", {})
    require(payload.get("schema") in SCHEMAS, "run: not a pure interpreted result")
    outcome = payload["outcome"]
    if outcome["kind"] == "returned":
        require(status == 0 and outcome["type"] == "i64", "run: unexpected result")
        return None, int(outcome["value"])
    require(status == 1 and outcome["kind"] in STOPPED, "run: unknown outcome")
    return None, None


def _stage(tool, scratch, sources, expected):
    """One raw or formatted stage and its compile failure category."""
    if None in sources:
        require(sources == [None, None], "fmt: the input literal changed admission")
        return dict(NOT_RUN), None
    seen = [_observe(tool, scratch, source) for source in sources]
    failures = [failure for failure, _ in seen]
    require(
        (failures[0] is None) == (failures[1] is None),
        "check: the input literal changed admission",
    )
    if failures[0]:
        return dict(NOT_RUN), failures[0]
    states = [
        "passed" if value == want else "failed"
        for (_, value), want in zip(seen, expected, strict=True)
    ]
    return dict(compile="passed", public=states[0], withheld=states[1]), None


def _check_task(task):
    where = task["id"]
    source, choices = task["source"], task["choices"]
    require(source.count(HOLE) == 1 and source.count(INPUT) == 1, f"{where}: markers")
    require(
        type(choices) is list and len(choices) == 3 and len(set(choices)) == 3,
        f"{where}: three distinct choices",
    )
    for choice in choices:
        require(
            choice
            and choice == choice.strip()
            and choice.isascii()
            and choice.isprintable()
            and not set(choice) & set("\"'`")
            and HOLE not in choice
            and INPUT not in choice,
            f"{where}: invalid choice",
        )
    require(type(task["correct"]) is int and 0 <= task["correct"] < 3, f"{where}: correct")
    require(
        type(task["expected"]) is list and [type(v) for v in task["expected"]] == [int, int],
        f"{where}: expected",
    )
    for key in ("public", "withheld"):
        require(
            type(task[key]) is str and LITERAL.fullmatch(task[key]), f"{where}: {key}"
        )
    shown = "\n".join([task["request"], source, task["public"], *choices])
    require(task["withheld"].strip('"') not in shown, f"{where}: withheld input is shown")
    require(
        not re.search(r"\b(?:permit|uses|unsafe)\b", "\n".join([source, *choices])),
        f"{where}: effects are not admitted",
    )


def score(compiler, scratch, task, answer):
    """Return the calibrate.py verdict and failure for one exact answer."""
    _check_task(task)
    if answer not in task["choices"]:
        return dict(raw=dict(NOT_RUN), formatted=dict(NOT_RUN)), "malformed_answer"
    tool = _identity(compiler)
    # fmt refuses a path through a symlink, such as /tmp on macOS.
    scratch = str(scratch.resolve(strict=True))
    raw_sources = [
        task["source"].replace(INPUT, task[key]).replace(HOLE, answer)
        for key in ("public", "withheld")
    ]
    raw, failure = _stage(tool, scratch, raw_sources, task["expected"])
    formatted, _ = _stage(
        tool,
        scratch,
        [_format(tool, scratch, source) for source in raw_sources],
        task["expected"],
    )
    if passed(raw):
        failure = None
    elif passed(formatted):
        failure = "formatting"
    elif raw["compile"] == "passed":
        failure = "public_behavior" if raw["public"] == "failed" else "withheld_behavior"
    verdict = dict(raw=raw, formatted=formatted)
    check_verdict(dict(status="answered", verdict=verdict, failure=failure), task["id"])
    return verdict, failure


def validate_task(compiler, scratch, task):
    """Require that only the correct choice passes; return all three results."""
    results = [score(compiler, scratch, task, choice) for choice in task["choices"]]
    for index, (verdict, _) in enumerate(results):
        stages = [passed(verdict["raw"]), passed(verdict["formatted"])]
        require(
            stages == [index == task["correct"]] * 2,
            f"{task['id']}: choice {index} has the wrong result",
        )
    return results
