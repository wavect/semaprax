"""Replay AILANG counterexamples with `ailang run --verify-contracts`.

`execute(path, checked)` is supplied by the caller and returns the process
observation produced by compare.invoke.
"""
from pathlib import Path
import re

VIOLATION = re.compile(
    rb"Error: execution failed: contract violation: (requires|ensures) failed in (\w+)"
    rb" at ([^\n]+):(\d+):(\d+): ([^\n]+)\n")
NUMBER = r"(-?\d+|\(- \d+\))"
SIGNATURE = r"(?m)^export pure func %s\(([^)\n]*)\) -> (\w+)\s*$"


def warning(path):
    """The complete MOD010 diagnostic for a module in a temporary directory."""
    canonical = str(path.with_suffix("")).lstrip("/")
    return (
        f"WARNING MOD010 (temp-path): module '{path.stem}' does not match canonical path '{canonical}'\n"
        "  Auto-relaxed for temporary directory. For strict checking, move file outside temp directory.\n"
    ).encode()


def diagnostics(stderr, path):
    expected = warning(path)
    return stderr[len(expected):] if stderr.startswith(expected) else stderr


def outcome(run, path):
    if run.get("category") == "incomplete":
        return {"kind": "incomplete", "reason": run["reason"]}
    err = diagnostics(run["stderr"], path)
    if run["exit"] == 0 and not err and re.fullmatch(rb"-?\d+\n", run["stdout"]):
        return {"kind": "returned", "value": int(run["stdout"])}
    if run["exit"] == 1 and not run["stdout"]:
        found = VIOLATION.fullmatch(err)
        if found and Path(found[3].decode()).name == path.name:
            return {"kind": "violated", "phase": found[1].decode(), "function": found[2].decode(),
                    "clause": found[6].decode()}
        if re.fullmatch(rb"Error: execution failed: [^\n]*(division by zero|overflow)[^\n]*\n", err):
            return {"kind": "runtime_failure", "reason": err.decode(errors="replace").replace(str(path.parent), "$SCRATCH").strip()}
    return {"kind": "other", "exit": run["exit"], "stdout_bytes": len(run["stdout"]), "stderr_bytes": len(err)}


def program(source, expression):
    if b"func main" in source:
        raise ValueError("source already has an entry point")
    return source.rstrip() + f"\nexport func main() -> int ! {{}} {{ {expression} }}\n".encode()


def integer(text):
    return int(re.sub(r"[() ]", "", text))


def model_rows(row):
    rows = row.get("model")
    if type(rows) is not list or not all(
            type(r) is dict and type(r.get("name")) is str and type(r.get("value")) is str for r in rows):
        return None
    values = {r["name"]: r["value"] for r in rows}
    return values if len(values) == len(rows) else None


def scalar_call(source, function, row):
    """Build a call from a reported model, or None when any part is ambiguous."""
    found = re.findall(SIGNATURE % re.escape(function), source.decode())
    values = model_rows(row)
    if len(found) != 1 or values is None or found[0][1] not in ("int", "bool"):
        return None
    arguments = []
    for part in found[0][0].split(", "):
        name, _, kind = part.partition(": ")
        value = values.get(name, "")
        if kind == "int" and re.fullmatch(NUMBER, value) and -(1 << 63) <= integer(value) < 1 << 63:
            arguments.append(f"({integer(value)})" if integer(value) < 0 else str(integer(value)))
        elif kind == "bool" and value in ("true", "false"):
            arguments.append(value)
        else:
            return None
    call = f"{function}({', '.join(arguments)})"
    return call if found[0][1] == "int" else f"if {call} then 1 else 0"


def replay_scalar(execute, source, function, row, path):
    call = scalar_call(source, function, row)
    if call is None:
        return {"status": "not_replayed", "reason": "model not decoded to scalar arguments"}
    path.write_bytes(program(source, call))
    seen = outcome(execute(path, True), path)
    text = source.decode()
    start = re.search(r"(?m)^export pure func " + re.escape(function) + r"\(", text)
    tail = text[start.start():] if start else ""
    next_function = re.search(r"(?m)^export (?:pure )?func ", tail[1:])
    if next_function:
        tail = tail[:next_function.start() + 1]
    clauses = re.findall(r"ensures\s*\{([^{}]+)\}", tail)
    normalize = lambda value: re.sub(r"\s+", "", value.strip().strip("()"))
    if (seen["kind"] == "violated" and seen["phase"] == "ensures"
            and seen["function"] == function and len(clauses) == 1
            and normalize(seen["clause"]) == normalize(clauses[0])):
        status = "confirmed"
    elif seen["kind"] == "returned":
        status = "disagreement"
    else:
        status = "inconclusive"
    return {"status": status, "call": call, "observed": seen}


def square_count(row):
    """Read count from one unambiguous model representation; otherwise None."""
    values = model_rows(row)
    if values is None:
        return None
    found = [values[key] for key in ("d.count", "d_count", "count")
             if key in values and re.fullmatch(NUMBER, values[key])]
    record = re.fullmatch(r"\([^\s()]+ " + NUMBER + r"\)|\{ ?count: " + NUMBER + r" ?\}", values.get("d", ""))
    if record:
        found.append(record[1] or record[2])
    return integer(found[0]) if len(found) == 1 else None


def replay_square(execute, false, exact, row, path):
    """Replay `result > 0` at count=0 with controls for the check itself.

    The precondition has 201 integer inputs. Enumerating the squares shows that
    zero is the only falsifier, so the replayed input does not depend on guessing
    the encoding of AILANG's record model.
    """
    falsifiers = [n for n in range(-100, 101) if not n * n > 0]
    if falsifiers != [0]:
        raise ValueError("square domain changed")
    for source, clause in ((false, b"ensures { result > 0 }"), (exact, b"ensures { result == d.count * d.count }")):
        if (source.count(clause) != 1 or source.count(b"{ d.count * d.count }\n") != 1
                or source.count(b"requires { d.count >= -100 && d.count <= 100 }") != 1):
            raise ValueError("square fixture changed")
    reported = square_count(row)
    runs = {}
    for label, source, count, checked in (
            ("witness", false, 0, True), ("unchecked", false, 0, False),
            ("neighbor", false, 1, True), ("exact_guarantee", exact, 0, True)):
        path.write_bytes(program(source, f"bounded({{count: {count}}})"))
        runs[label] = outcome(execute(path, checked), path)
    witness = runs["witness"]
    failed = (witness["kind"] == "violated" and witness["phase"] == "ensures"
              and witness["function"] == "bounded" and witness["clause"].strip("()") == "result > 0")
    controls = (runs["unchecked"] == {"kind": "returned", "value": 0}
                and runs["neighbor"] == {"kind": "returned", "value": 1}
                and runs["exact_guarantee"] == {"kind": "returned", "value": 0})
    if witness["kind"] == "returned" or reported not in (None, 0):
        status = "disagreement"
    else:
        status = "confirmed" if failed and controls else "inconclusive"
    return {"status": status, "input": {"count": 0}, "reported_count": reported,
            "input_origin": "only falsifier in the enumerated domain", "observed": runs}
