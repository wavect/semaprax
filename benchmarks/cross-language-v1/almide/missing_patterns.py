"""#3104. Run python3 -B missing_patterns.py OLD NEW. Only check --json."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

FILE = "case.spx"
PREFIX = """module trial;

@id("trial.choice")
variant Choice {
    @id("trial.start") Start,
    @id("trial.none") None,
    @id("trial.number") Number { @id("trial.number.value") value: i64, },
    @id("trial.flag") Flag { @id("trial.flag.value") value: bool, },
}

@id("trial.choose")
fn choose(choice: Choice) -> i64 {
    match choice {
        Choice::Start {} => 7,
"""
SUFFIX = """    }
}

@id("trial.main")
fn main() -> i64 {
    choose(Choice::Start {})
}
"""
# The author knows the declaration and bodies. Legacy witnesses require
# filling in payloads by hand. The new pattern heads are pasted verbatim.
ARMS = {
    "None": ("{}", "0"),
    "Number": ("{ value: arg1 }", "arg1"),
    "Flag": ("{ value: arg1 }", "if arg1 { 1 } else { 0 }"),
}


def arm(head):
    name = head.split(" ", 1)[0].removeprefix("Choice::")
    return f"        {head} => {ARMS[name][1]},\n"


def heads(row, new):
    first = re.fullmatch(r"non-exhaustive match; missing case `Choice::(\w+) (\{\}|\{ \.\. \})`",
                         row["message"])
    if not first:
        raise ValueError(row)
    name, shape = first.groups()
    payload = ARMS[name][0]
    if shape != ("{}" if payload == "{}" else "{ .. }"):
        raise ValueError(row)
    if not new:
        return [f"Choice::{name} {payload}"]
    help_text = row["help"]
    patterns = re.findall(r"`([^`]+)`", help_text)
    if help_text != "missing patterns: " + ", ".join(f"`{p}`" for p in patterns):
        raise ValueError(row)
    if not patterns or patterns[0] != f"Choice::{name} {payload}":
        raise ValueError(row)
    return patterns


def trial(binary, new, missing, directory):
    known = [f"Choice::{name} {payload}" for name, (payload, _) in ARMS.items()]
    prefix = PREFIX + "".join(map(arm, known[:-missing]))
    pending = known[-missing:]
    requests = responses = calls = 0
    while True:
        source = (prefix + SUFFIX).encode()
        (directory / FILE).write_bytes(source)
        run = subprocess.run([binary, "check", FILE, "--json"], cwd=directory,
                             env=dict(os.environ, TMPDIR=str(directory)),
                             capture_output=True, timeout=60)
        calls += 1
        requests += len(source)
        responses += len(run.stdout) + len(run.stderr)
        if run.stderr or len(run.stdout.splitlines()) != 1:
            raise ValueError((run.stdout, run.stderr))
        row = json.loads(run.stdout)
        if row.get("path") != FILE:
            raise ValueError(row)
        if not pending:
            if run.returncode or row.get("status") != "verified" or "code" in row:
                raise ValueError(row)
            return source, dict(calls=calls, source_bytes=requests, response_bytes=responses,
                                total_bytes=requests + responses)
        if (run.returncode != 1 or row.get("severity") != "error"
                or row.get("code") != "SPX-M101" or "status" in row):
            raise ValueError(row)
        offered = heads(row, new)
        if offered != (pending if new else pending[:1]):
            raise ValueError(row)
        prefix += "".join(map(arm, offered))
        pending = pending[len(offered):]


if __name__ == "__main__":
    old, new = (Path(arg).resolve(strict=True) for arg in sys.argv[1:])
    for missing in (1, 2, 3):
        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp) / "old", Path(tmp) / "new"
            a.mkdir()
            b.mkdir()
            before, left = trial(old, False, missing, a)
            after, right = trial(new, True, missing, b)
            if before != after:
                raise ValueError("final sources differ")
            print(json.dumps(dict(missing=missing, old=left, new=right, identical=True)))
