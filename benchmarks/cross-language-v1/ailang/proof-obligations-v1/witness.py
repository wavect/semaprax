"""Replay AILANG counterexamples with `ailang run --verify-contracts`.

`execute(path, checked)` is supplied by the caller and returns the process
observation produced by compare.invoke.

Record, nested and division replays are limited to the pairs in PAIRS and need
their controls to agree. Lists, generics, other record renderings and unlisted
nested failures stay unconfirmed. A replay covers one input and proves nothing.
"""
import ast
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


def scalar(kind, value):
    if kind == "int" and re.fullmatch(NUMBER, value) and -(1 << 63) <= integer(value) < 1 << 63:
        return f"({integer(value)})" if integer(value) < 0 else str(integer(value))
    return value if kind == "bool" and value in ("true", "false") else None


def smt_text(value):
    """An AILANG literal for an SMT string with only \\u{hex} escapes, or None."""
    if "\\" in re.sub(r"\\u\{[0-9a-fA-F]{1,5}\}", "", value):
        return None
    text = re.sub(r"\\u\{([0-9a-fA-F]{1,5})\}", lambda m: chr(int(m[1], 16)), value)
    return f'"{text}"' if text.isprintable() and not set(text) & {'"', "\\"} else None


def record(source, kind, value):
    """Decode the three record renderings AILANG 1.10.0 reported in the matrix.

    `mk_T(...)` does not name its fields and does not follow declaration order,
    so it is read only when every field has a different scalar type.
    """
    found = re.findall(r"(?m)^export type %s = \{ ([^{}\n]+) \}\s*$" % re.escape(kind), source.decode())
    if len(found) != 1:
        return None
    fields = dict(part.partition(": ")[::2] for part in found[0].split(", "))
    named = re.fullmatch(r'\{ ([^{}"]+) \}', value)
    positional = re.fullmatch(r'mk_%s\(([^()"]+)\)' % re.escape(kind), value)
    option = re.fullmatch(r'\(mk_%s \(Some "([^"]*)"\)\)' % re.escape(kind), value)
    if option and list(fields.values()) == ["Option[string]"]:
        text = smt_text(option[1])
        decoded = {name: text and f"Some({text})" for name in fields}
    elif named:
        pairs = [part.partition(": ")[::2] for part in named[1].split(", ")]
        if len(pairs) != len(fields) or {name for name, _ in pairs} != set(fields):
            return None
        decoded = {name: scalar(fields[name], item) for name, item in pairs}
    elif positional and len(set(fields.values())) == len(fields):
        items = positional[1].split(", ")
        typed = {"bool" if item in ("true", "false") else "int": item for item in items}
        if len(items) != len(fields) or set(typed) != set(fields.values()):
            return None
        decoded = {name: scalar(field, typed[field]) for name, field in fields.items()}
    else:
        return None
    if None in decoded.values():
        return None
    return "{" + ", ".join(f"{name}: {decoded[name]}" for name in fields) + "}"


def model_call(source, function, row, records=False):
    """Build a call from a reported model, or None when any part is ambiguous."""
    found = re.findall(SIGNATURE % re.escape(function), source.decode())
    values = model_rows(row)
    if len(found) != 1 or values is None or found[0][1] not in ("int", "bool"):
        return None
    parameters = [part.partition(": ")[::2] for part in found[0][0].split(", ")]
    if not set(values) <= {name for name, _ in parameters} | {"result"}:
        return None
    arguments = []
    for name, kind in parameters:
        value = values.get(name, "")
        argument = scalar(kind, value)
        if argument is None and records:
            argument = record(source, kind, value)
        if argument is None:
            return None
        arguments.append(argument)
    call = f"{function}({', '.join(arguments)})"
    return call if found[0][1] == "int" else f"if {call} then 1 else 0"


def scalar_call(source, function, row):
    return model_call(source, function, row)


def normalized(clause):
    """Parenthesis-independent structure of a scalar clause, or None.

    Python and AILANG agree on precedence for this subset. Chained comparisons,
    `!`, calls and strings are refused instead of guessed.
    """
    if re.search(r"!(?!=)", clause) or re.search(r"\b(and|or|not|if|is|in)\b|//|\*\*", clause):
        return None
    try:
        tree = ast.parse(clause.strip().replace("&&", " and ").replace("||", " or "), mode="eval").body
    except (SyntaxError, ValueError):
        return None

    def walk(node):
        if isinstance(node, ast.BoolOp):
            parts = []
            for value in node.values:
                item = walk(value)
                # `&&` and `||` are associative, including their short circuit.
                parts += item[1:] if item[0] == type(node.op).__name__ else [item]
            return (type(node.op).__name__, *parts)
        if isinstance(node, ast.Compare) and len(node.ops) == 1 and isinstance(
                node.ops[0], (ast.Eq, ast.NotEq, ast.Lt, ast.LtE, ast.Gt, ast.GtE)):
            return (type(node.ops[0]).__name__, walk(node.left), walk(node.comparators[0]))
        if isinstance(node, ast.BinOp) and isinstance(node.op, (ast.Add, ast.Sub, ast.Mult, ast.Div, ast.Mod)):
            return (type(node.op).__name__, walk(node.left), walk(node.right))
        if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
            return ("USub", walk(node.operand))
        if isinstance(node, ast.Name):
            return ("Name", node.id)
        if isinstance(node, ast.Attribute):
            return ("Field", walk(node.value), node.attr)
        if isinstance(node, ast.Constant) and type(node.value) is int:
            return ("Int", node.value)
        raise ValueError("unsupported clause")

    try:
        return walk(tree)
    except ValueError:
        return None


def function_span(text, function):
    start = re.search(r"(?m)^export pure func " + re.escape(function) + r"\(", text)
    if not start:
        return 0, 0
    following = re.search(r"(?m)^export (?:pure )?func ", text[start.end():])
    return start.start(), start.end() + following.start() if following else len(text)


def failed_at(seen, source, phase, function):
    """Whether the runtime blamed the function's only authored clause of this phase."""
    text = source.decode()
    start, end = function_span(text, function)
    clauses = re.findall(phase + r"\s*\{([^{}]+)\}", text[start:end])
    if (seen["kind"], seen.get("phase"), seen.get("function")) != ("violated", phase, function) or len(clauses) != 1:
        return False
    expected = normalized(clauses[0])
    return expected is not None and normalized(seen["clause"]) == expected


# Matched pairs whose refutation needs more than one direct scalar failure:
# (module, function) -> (passing neighbor, its value, nested failure sites).
# A site is (reported reason, phase, call path from the function to the blamed helper).
PAIRS = {
    ("calendar", "leap"): ("if leap(4) then 1 else 0", 1, ()),
    ("checkout", "checkout_flags"): ("checkout_flags(19, 101)", 3, (
        ("counterexample", "ensures", ("adult",)), ("counterexample", "ensures", ("discounted",)))),
    ("countdown", "down"): ("if down({count: 0, enabled: true}) then 1 else 0", 1, ()),
    ("division", "share"): ("share(1)", 100, ()),
    ("record_text", "faulty"): ("if faulty({title: None}) then 1 else 0", 1, ()),
    ("shipping", "plan"): ("plan(1)", 1, (("requires_violation", "requires", ("total", "step")),)),
    ("shipping", "total"): ("total({n: 1, enabled: true})", 1, (("requires_violation", "requires", ("step",)),)),
}


def calls_along(source, function, route):
    text = source.decode()
    for callee in route:
        start, end = function_span(text, function)
        # The first match is the declaration, so search only after its name.
        if not re.search(r"\b" + re.escape(callee) + r"\(", text[start:end].partition("(")[2]):
            return False
        function = callee
    return True


def without_guarantees(source, functions):
    text = source.decode()
    for function in functions:
        start, end = function_span(text, function)
        block, count = re.subn(r"(?m)^\s*ensures\s*\{[^{}]+\}\n", "", text[start:end])
        if count != 1:
            return None
        text = text[:start] + block + text[end:]
    return text.encode()


def divided_by_zero(seen, source, row, path):
    """Accept only `100 / parts` at reported parts=0, blamed on that operator."""
    found = re.fullmatch(r"Error: execution failed: RT001: integer division by zero at (?:\$SCRATCH/)?"
                         + re.escape(path.name) + r":(\d+):(\d+)", seen.get("reason", ""))
    value = (model_rows(row) or {}).get("parts", "")
    lines = source.decode().split("\n")
    if (seen["kind"] != "runtime_failure" or not found or not re.fullmatch(NUMBER, value) or integer(value) != 0
            or source.count(b"\n{ 100 / parts }\n") != 1):
        return False
    line, column = int(found[1]), int(found[2])
    return 1 <= line <= len(lines) and lines[line - 1] == "{ 100 / parts }" and column == len("{ 100 /")


def replay_pair(execute, source, function, row, path, call, seen, pair):
    """Confirm a known pair only when its failure site and every control agree."""
    neighbor, value, sites = pair
    controls, caller, failure = {}, None, None
    if failed_at(seen, source, "ensures", function):
        failure = {"kind": "own_guarantee"}
    elif function == "share" and divided_by_zero(seen, source, row, path):
        failure = {"kind": "division_by_zero"}
    for reason, phase, route in sites:
        if (row.get("reason_code") == reason and calls_along(source, function, route)
                and failed_at(seen, source, phase, route[-1])):
            failure = {"kind": "nested_" + phase, "path": [function, *route]}
            if phase == "ensures":
                # A helper's own failure hides the caller. Removing the helper
                # guarantees must expose the caller's guarantee as false too.
                caller = without_guarantees(source, [r[-1] for _, p, r in sites if p == "ensures"])
                if caller is None:
                    failure = None
    if failure is None:
        return {"status": "inconclusive", "call": call, "observed": seen}

    def observe(text, expression, checked):
        path.write_bytes(program(text, expression))
        return outcome(execute(path, checked), path)

    controls["unchecked"] = observe(source, call, False)
    controls["neighbor"] = observe(source, neighbor, True)
    if failure["kind"] == "division_by_zero":
        # The solver's result for a division by zero is arbitrary and not compared.
        agreed = divided_by_zero(controls["unchecked"], source, row, path)
    else:
        reported = model_rows(row).get("result")
        if reported is None and failure["kind"] == "own_guarantee" and normalized(
                seen["clause"]) == normalized("result == true"):
            reported = "false"  # The only boolean that fails this guarantee.
        expected = {"true": 1, "false": 0}.get(reported)
        if expected is None and reported is not None and re.fullmatch(NUMBER, reported):
            expected = integer(reported)
        agreed = expected is not None and controls["unchecked"] == {"kind": "returned", "value": expected}
    agreed = agreed and controls["neighbor"] == {"kind": "returned", "value": value}
    if caller is not None:
        controls["caller_guarantee"] = observe(caller, call, True)
        agreed = agreed and failed_at(controls["caller_guarantee"], caller, "ensures", function)
    return {"status": "confirmed" if agreed else "inconclusive", "call": call, "observed": seen,
            "failure": failure, "controls": controls}


def replay_scalar(execute, source, function, row, path):
    module = re.match(r"module (\w+)\n", source.decode())
    pair = PAIRS.get((module[1], function)) if module else None
    call = model_call(source, function, row, records=pair is not None)
    if call is None:
        return {"status": "not_replayed", "reason": "model not decoded to supported arguments"}
    path.write_bytes(program(source, call))
    seen = outcome(execute(path, True), path)
    if seen["kind"] == "returned":
        return {"status": "disagreement", "call": call, "observed": seen}
    if pair:
        return replay_pair(execute, source, function, row, path, call, seen, pair)
    status = "confirmed" if failed_at(seen, source, "ensures", function) else "inconclusive"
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
    constructor = re.fullmatch(r"mk_Input\(" + NUMBER + r"\)", values.get("d", ""))
    if constructor:
        found.append(constructor[1])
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
