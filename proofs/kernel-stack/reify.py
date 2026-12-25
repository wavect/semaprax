"""Private graph-v10 reader for Kernel-0 proofs.

The caller supplies a freshly rendered module. Revision metadata, the core
prelude and cleanup control flow remain compiler inputs outside this model.
"""

import re


ARITH = {"+": "add", "-": "sub", "*": "mul", "/": "div", "%": "mod"}
CMP = {"==": "eq", "!=": "ne", "<": "lt", "<=": "le", ">": "gt", ">=": "ge"}
PRELUDE = {
    "core.option": "variant",
    "core.option.none": "variant_case",
    "core.option.some": "variant_case",
    "core.option.some.value": "case_field",
    "core.result": "variant",
    "core.result.ok": "variant_case",
    "core.result.ok.value": "case_field",
    "core.result.err": "variant_case",
    "core.result.err.error": "case_field",
}
EXPR_FIELDS = {
    "int": {"value"},
    "bool": {"value"},
    "place": {"place"},
    "unary": {"op", "value"},
    "binary": {"op", "left", "right"},
    "if": {"condition", "then", "else"},
    "block": {"statements", "tail"},
    "call": {"callee", "args"},
}


# Values of a print statement. They occur only in the exact shape of `printed`.
PRINT_TYPES = {"string", "str", "slice-u8", "usize"}
PRINT_CALLS = {"core.string.concat", "core.string.from_i64"}
PRINT_WRITES = {
    "core.host.stdout-write": (False, "call"),
    "core.host.stdout-append": (False, "host_command_call"),
    "core.host.stderr-write": (True, "host_command_call"),
    "core.host.stderr-append": (True, "host_command_call"),
}
EFFECTS = {"process.stdout.write", "process.stderr.write"}
LATCH = {"kind": "condition"}
NEVER = "never:lexical-exit:v1"
CLEANUP = "semaprax.cleanup-plan."


def need(ok, message):
    if not ok:
        raise ValueError(message)


def fields(obj, keys):
    need(type(obj) is dict and obj.keys() == keys, "unexpected graph fields")


def array(value):
    need(type(value) is list, "expected graph array")
    return value


def name(value):
    need(type(value) is str and value, "missing graph identity")
    return value


def scoped(owner, category, path):
    return f"declaration:{len(owner.encode())}:{owner}:{category}:{len(path)}:{path}"


def scalar(obj, expected_id):
    need(obj["id"] == expected_id, "structural identity")
    need(obj["ownership_mode"] == "value", "non-value ownership")
    ty = obj["type_id"]
    need(ty in ("i64", "bool"), "non-Kernel-0 type")
    return ty


def binding(obj, expected_id):
    fields(obj, {"id", "name", "type_id", "ownership_mode"})
    name(obj["name"])
    return obj["id"], scalar(obj, expected_id)


def signature(fn, entry, module, statements=False):
    fields(
        {k: v for k, v in fn.items() if not (statements and k == "loans")},
        {
            "id",
            "kind",
            "name",
            "identity_origin",
            "persistent",
            "params",
            "result_id",
            "result",
            "return_type_id",
            "effects",
            "requires_graph",
            "ensures_graph",
            "calls",
            "body",
            "cleanup",
        },
    )
    owner = fn["id"]
    # A function without `@id` has an identity derived from its module and name.
    derived = fn["identity_origin"] == "automatic"
    need(
        (derived or fn["identity_origin"] == "explicit")
        and fn["persistent"] is not derived
        and type(fn["persistent"]) is bool
        and derived == (owner == f"auto:{module}.{fn['name']}")
        and derived == owner.startswith("auto:"),
        "function identity",
    )
    need(set(array(fn["effects"])) <= (EFFECTS if statements else set()), "effects")
    cleanup = fn["cleanup"]
    need(
        (
            cleanup["schema"] == CLEANUP + "v2"
            # The compiler has another plan for functions with an early exit.
            or (statements and cleanup["schema"] == CLEANUP + "v18")
        )
        and cleanup["kind"] == "cleanup_plan"
        and (statements or cleanup["slots"] == [])
        and cleanup["entry_state"]["live_owned_parameters"] == [],
        "owned cleanup",
    )
    params = array(fn["params"])
    env = [
        binding(p, scoped(owner, "value:param", str(i))) for i, p in enumerate(params)
    ]
    need(len({p["name"] for p in params}) == len(params), "duplicate parameter name")
    fields(fn["result"], {"id", "type_id", "ownership_mode"})
    ret = scalar(fn["result"], scoped(owner, "value:result", ""))
    need(
        fn["result_id"] == fn["result"]["id"] and fn["return_type_id"] == ret,
        "result identity or type",
    )
    need((owner == entry) == (fn["name"] == "main"), "entry name")
    if owner == entry:
        need(not params and ret == "i64", "entry signature")
    return env, ret


def fragments(template):
    """The literals and fields of a `string_format` template, in order."""
    found, text, i = [], "", 0
    while i < len(template):
        pair = template[i : i + 2]
        if pair in ("{{", "}}"):
            text += pair[0]
        elif pair == "{}":
            found += [text] * bool(text) + [None]
            text = ""
        else:
            need(template[i] not in "{}", "format template")
            text += template[i]
            i -= 1
        i += 2
    return found + [text] * bool(text)


def hidden(binding):
    """A name that the compiler gives. It is not one of the source."""
    return re.fullmatch("_if[0-9]+", name(binding["name"])) is not None


def empty(expr):
    """Whether the arms of an `if` have no value."""
    if expr["kind"] == "block":
        return empty(expr["tail"])
    if expr["kind"] == "if":
        return empty(expr["then"]) and empty(expr["else"])
    return expr["type_id"] == NEVER or (expr["kind"] == "int" and expr["value"] == "0")


def ascii_bytes(text):
    need(
        type(text) is str and all(c in "\t\n\r" or " " <= c <= "~" for c in text),
        "literal characters",
    )
    return list(text.encode())


def body(fn, signatures, types, statements=False):
    owner = fn["id"]
    calls = set()

    def message(expr, path, env):
        """The text of a print statement as a tree of literals and numbers."""

        def own(node, at, kind, extra, ty="string", mode="own"):
            fields(node, {"id", "kind", "type_id", "ownership_mode"} | extra)
            need(
                node["kind"] == kind
                and node["id"] == scoped(owner, "expression", at)
                and node["type_id"] == ty
                and node["ownership_mode"] == mode,
                "printed text",
            )

        def number(node, at):
            tree, ty = visit(node, at, env)
            need(ty == "i64", "printed number")
            return tree

        kind = expr["kind"]
        if kind == "string":
            own(expr, path, kind, {"value", "display"})
            return ("text", ascii_bytes(expr["value"]))
        if kind == "literal_format":
            own(expr, path, kind, {"template", "args"})
            args = array(expr["args"])
            parts = fragments(expr["template"])
            need(parts.count(None) == len(args), "format fields")
            numbers = iter(
                [number(a, f"{path}.arg.{i + 1}") for i, a in enumerate(args)]
            )
            return (
                "format",
                [
                    ("num", next(numbers)) if p is None else ("text", ascii_bytes(p))
                    for p in parts
                ],
            )
        own(expr, path, "call", {"callee", "args"})
        callee, args = expr["callee"], array(expr["args"])
        need(callee in PRINT_CALLS, "printed text")
        calls.add(callee)
        if callee == "core.string.from_i64":
            need(len(args) == 1, "conversion operand")
            return ("number", number(args[0], f"{path}.arg.0"))
        need(len(args) == 2, "concatenation operands")
        return (
            "join",
            *(message(a, f"{path}.arg.{i}", env) for i, a in enumerate(args)),
        )

    def printed(expr, path, env):
        """A text, its two views and one write, as the compiler expands a print."""

        def view(node, at, ty, operation, root):
            need(
                node
                == {
                    "id": scoped(owner, "expression", at),
                    "type_id": ty,
                    "ownership_mode": "borrow",
                    "kind": "byte_view",
                    "operation": operation,
                    "place": {"root": root, "projections": []},
                },
                "print view",
            )

        fields(
            expr,
            {"id", "kind", "type_id", "ownership_mode", "statements", "tail"},
        )
        need(
            expr["kind"] == "block"
            and expr["type_id"] == "usize"
            and expr["id"] == scoped(owner, "expression", path),
            "print statement",
        )
        lets = array(expr["statements"])
        # In a loop the bytes have a name as well.
        need(len(lets) in (2, 3), "print statement")
        names = [scoped(owner, "value:local", f"{path}.s{i}") for i in range(3)]
        shapes = (("string", "own"), ("str", "borrow"), ("slice-u8", "borrow"))
        for stmt, known, (ty, mode) in zip(lets, names, shapes):
            fields(stmt, {"kind", "binding", "value"})
            fields(stmt["binding"], {"id", "name", "type_id", "ownership_mode"})
            found = stmt["binding"]
            need(
                stmt["kind"] == "let"
                and (found["id"], found["type_id"], found["ownership_mode"])
                == (known, ty, mode)
                and hidden(found),
                "print binding",
            )
        text, borrowed = lets[:2]
        tree = message(text["value"], f"{path}.s0.value", env)
        view(
            borrowed["value"],
            f"{path}.s1.value",
            "str",
            "core.string.as-str",
            names[0],
        )
        tail = expr["tail"]
        operation = tail.get("operation", tail.get("callee"))
        need(operation in PRINT_WRITES, "print operation")
        stderr, kind = PRINT_WRITES[operation]
        key = "callee" if kind == "call" else "operation"
        fields(tail, {"id", "kind", "type_id", "ownership_mode", key, "args"})
        need(
            tail["kind"] == kind
            and tail["type_id"] == "usize"
            and tail["ownership_mode"] == "value"
            and tail["id"] == scoped(owner, "expression", f"{path}.tail"),
            "print operation",
        )
        if kind == "call":
            calls.add(operation)
        (argument,) = array(tail["args"])
        at = f"{path}.tail.arg.0"
        if len(lets) == 3:
            fields(argument, {"id", "kind", "type_id", "ownership_mode", "place"})
            need(
                argument["kind"] == "place"
                and argument["type_id"] == "slice-u8"
                and argument["id"] == scoped(owner, "expression", at)
                and argument["place"] == {"root": names[2], "projections": []},
                "printed bytes",
            )
            argument, at = lets[2]["value"], f"{path}.s2.value"
        view(argument, at, "slice-u8", "core.str.as-bytes", names[1])
        # The canonical spelling of a final newline is `println`.
        newline = ("text", [10])
        if tree[0] == "text" and tree[1][-1:] == [10]:
            return ("print", stderr, True, ("text", tree[1][:-1]))
        if tree[0] == "join" and tree[2] == newline:
            return ("print", stderr, True, tree[1])
        return ("print", stderr, False, tree)

    def visit(expr, path, env):
        kind = expr["kind"]
        need(kind in EXPR_FIELDS, "unsupported expression")
        fields(expr, {"id", "kind", "type_id", "ownership_mode"} | EXPR_FIELDS[kind])
        ty = scalar(expr, scoped(owner, "expression", path))
        need(ty in types, "missing scalar facts")

        def child(key):
            return visit(expr[key], path + "." + key, env)

        if kind == "int":
            text = expr["value"]
            need(
                type(text) is str and re.fullmatch(r"0|-?[1-9][0-9]{0,18}", text),
                "noncanonical integer",
            )
            n = int(text)
            need(ty == "i64" and -(1 << 63) <= n < 1 << 63, "i64 literal")
            return ("i", n), ty
        if kind == "bool":
            need(ty == "bool" and type(expr["value"]) is bool, "boolean literal")
            return ("b", expr["value"]), ty
        if kind == "place":
            place = expr["place"]
            fields(place, {"root", "projections"})
            need(place["projections"] == [], "projected place")
            for index, (root, bound_type) in enumerate(env):
                if root == place["root"]:
                    need(ty == bound_type, "place type")
                    return ("var", index), ty
            raise ValueError("unbound place")
        if kind == "unary":
            arg, arg_ty = child("value")
            op = expr["op"]
            need(
                ty == arg_ty and (op, ty) in (("-", "i64"), ("!", "bool")), "unary type"
            )
            return ("neg" if op == "-" else "not", arg), ty
        if kind == "binary":
            left, a = child("left")
            right, b = child("right")
            op = expr["op"]
            need(a == b, "operand types")
            if op in ARITH:
                need(a == ty == "i64", "arithmetic type")
                return ("arith", ARITH[op], left, right), ty
            if op in CMP:
                need(
                    ty == "bool" and (a == "i64" or op in ("==", "!=")),
                    "comparison type",
                )
                return ("cmp", CMP[op], left, right), ty
            need(op in ("&&", "||") and a == ty == "bool", "boolean operator")
            return ("and" if op == "&&" else "or", left, right), ty
        if kind == "if":
            cond, c = child("condition")
            yes, y = child("then")
            no, n = child("else")
            need(c == "bool" and y == n == ty, "if type")
            return ("ite", cond, yes, no), ty
        if kind == "block":
            values = []
            for i, stmt in enumerate(array(expr["statements"])):
                fields(stmt, {"kind", "binding", "value"})
                need(stmt["kind"] == "let", "non-let statement")
                slot = f"{path}.s{i}"
                local = binding(stmt["binding"], scoped(owner, "value:local", slot))
                value, value_ty = visit(stmt["value"], slot + ".value", env)
                need(local[1] == value_ty, "initializer type")
                values.append(value)
                env = [local, *env]
            tail, result = child("tail")
            need(result == ty, "block type")
            for value in reversed(values):
                tail = ("letIn", value, tail)
            return tail, ty

        callee = name(expr["callee"])
        need(callee in signatures, "unknown callee")
        index, params, ret = signatures[callee]
        args = array(expr["args"])
        need(ret == ty and len(args) == len(params), "call signature")
        calls.add(callee)
        actual = []
        for i, (arg, (_, expected)) in enumerate(zip(args, params)):
            tree, arg_type = visit(arg, f"{path}.arg.{i}", env)
            need(arg_type == expected, "argument type")
            actual.append(tree)
        return ("call", index, actual), ty

    def condition(expr, path, env):
        tree, ty = visit(expr, path, env)
        need(ty == "bool", "condition type")
        return tree

    def block(expr, path, env, unit, start=0):
        """The statements of a block from `start`, and how it ends. A block without
        a value has the value 0 in the graph."""
        fields(expr, {"id", "kind", "type_id", "ownership_mode", "statements", "tail"})
        need(
            expr["kind"] == "block"
            and expr["id"] == scoped(owner, "expression", path)
            and expr["type_id"] in (NEVER, "i64" if unit else ret),
            "block",
        )
        return chain(expr, path, env, unit, start)

    def chain(expr, path, env, unit, i):
        lines = array(expr["statements"])
        if i == len(lines):
            return ending(expr["tail"], path + ".tail", env, unit)
        stmt, slot, kind = lines[i], f"{path}.s{i}", lines[i]["kind"]

        def rest(env, step=1):
            return chain(expr, path, env, unit, i + step)

        if kind == "assign":
            fields(stmt, {"kind", "target", "value"})
            target = stmt["target"]
            fields(target, {"id", "name", "type_id", "ownership_mode"})
            index = [known for known, _ in env].index(target["id"])
            value, ty = visit(stmt["value"], slot + ".value", env)
            need(target["type_id"] == ty == env[index][1], "assignment type")
            return ("set", index, value, rest(env))
        if kind in ("while", "lexical_while"):
            fields(stmt, {"kind", "condition", "body"} | ({"latch"} & stmt.keys()))
            need(stmt.get("latch", LATCH) == LATCH, "loop latch")
            test = condition(stmt["condition"], slot + ".condition", env)
            body = block(stmt["body"], slot + ".body", env, True)
            return ("loop", test, body, rest(env))
        need(kind == "let", "statement")
        fields(stmt, {"kind", "binding", "value"} | ({"mutable"} & stmt.keys()))
        found, at = stmt["binding"], slot + ".value"
        fields(found, {"id", "name", "type_id", "ownership_mode"})
        need(
            found["id"] == scoped(owner, "value:local", slot)
            and found["ownership_mode"] == "value",
            "binding",
        )
        # The text of the source shows whether a hidden name was guessed right:
        # Lean compares it with the tree. No type matches a read of such a value.
        unread = [(found["id"], None), *env]
        if found["type_id"] == "usize":
            need(hidden(found), "print count")
            return (*printed(stmt["value"], at, env), rest(unread))
        if hidden(found) and stmt.get("mutable"):
            return counted(lines, i, path, env, rest)
        if hidden(found) and stmt["value"]["kind"] == "if" and empty(stmt["value"]):
            return ("when", *arms(stmt["value"], at, env, True), rest(unread))
        value, ty = visit(stmt["value"], at, env)
        need(found["type_id"] == ty, "initializer type")
        if hidden(found):
            return ("act", value, rest(unread))
        return ("bind", value, rest([(found["id"], ty), *env]))

    def counted(lines, i, path, env, rest):
        """`for name in low..high`: the next number, the limit and a `while`."""
        cursor, limit, loop = lines[i : i + 3]
        next_id, limit_id = cursor["binding"]["id"], limit["binding"]["id"]
        need(
            hidden(limit["binding"])
            and limit["kind"] == "let"
            and not limit.get("mutable")
            and limit_id == scoped(owner, "value:local", f"{path}.s{i + 1}"),
            "loop limit",
        )
        low, a = visit(cursor["value"], f"{path}.s{i}.value", env)
        # Nothing in the source can read the next number or the limit.
        inner = [(next_id, None), *env]
        high, b = visit(limit["value"], f"{path}.s{i + 1}.value", inner)
        need(a == b == "i64", "loop range")
        slot = f"{path}.s{i + 2}"
        need(loop["kind"] in ("while", "lexical_while"), "loop")
        inner = [(limit_id, "i64"), (next_id, "i64"), *env]
        test = condition(loop["condition"], slot + ".condition", inner)
        need(test == ("cmp", "lt", ("var", 1), ("var", 0)), "loop condition")
        first, step = array(loop["body"]["statements"])[:2]
        name_id = scoped(owner, "value:local", slot + ".body.s0")
        need(first["kind"] == "let" and first["binding"]["id"] == name_id, "loop name")
        now, _ = visit(first["value"], slot + ".body.s0.value", inner)
        inner = [(name_id, "i64"), *inner]
        need(step["kind"] == "assign" and step["target"]["id"] == next_id, "loop step")
        after, _ = visit(step["value"], slot + ".body.s1.value", inner)
        need(
            now == ("var", 1) and after == ("arith", "add", ("var", 2), ("i", 1)),
            "loop step",
        )
        if "latch" in loop:
            need(loop["latch"] == LATCH, "loop latch")
        unread = [(limit_id, None), (next_id, None), *env]
        body = block(loop["body"], slot + ".body", [(name_id, "i64"), *unread], True, 2)
        return ("count", low, high, body, rest(unread, 3))

    def arms(expr, path, env, unit):
        fields(expr, {"id", "kind", "type_id", "ownership_mode"} | EXPR_FIELDS["if"])
        need(
            expr["id"] == scoped(owner, "expression", path)
            and expr["type_id"] in (NEVER, "i64" if unit else ret),
            "if statement",
        )
        test = condition(expr["condition"], path + ".condition", env)
        return (
            test,
            block(expr["then"], path + ".then", env, unit),
            block(expr["else"], path + ".else", env, unit),
        )

    def ending(expr, path, env, unit):
        if expr["kind"] == "lexical_exit":
            fields(
                expr,
                {"id", "kind", "type_id", "ownership_mode"}
                | {"exit_kind", "target", "value"},
            )
            need(
                expr["type_id"] == NEVER
                and expr["id"] == scoped(owner, "expression", path),
                "exit",
            )
            if expr["exit_kind"] == "return":
                value, ty = visit(expr["value"], path + ".value", env)
                need(ty == ret and expr["target"]["kind"] == "function", "returned")
                return ("give", value)
            need(
                expr["exit_kind"] in ("break", "continue")
                and expr["value"] is None
                and expr["target"]["kind"] == "loop",
                "exit",
            )
            return ("leave", expr["exit_kind"] == "continue")
        if expr["kind"] == "if":
            return ("fork", *arms(expr, path, env, unit))
        value, ty = visit(expr, path, env)
        if unit:
            need(value == ("i", 0), "block without a value")
            return ("close",)
        need(ty == ret, "block type")
        return ("done", value)

    _, params, ret = signatures[owner]
    need(fn["body"]["kind"] == "block", "function body")
    if statements:
        tree = block(fn["body"], "body", params, False)
    else:
        tree, ty = visit(fn["body"], "body", params)
        need(ty == ret, "function type")

    def clauses(phase, env):
        found = []
        for i, clause in enumerate(array(fn[phase + "_graph"])):
            tree, kind = visit(clause, f"{phase}.{i}", env)
            need(kind == "bool", "contract type")
            found.append(tree)
        return found

    # A postcondition reads the result through index zero.
    requires = clauses("requires", params)
    result = (fn["result"]["id"], ret)
    ensures = clauses("ensures", [result, *params])
    need(fn["calls"] == sorted(calls), "call inventory")
    return {
        "id": owner,
        "params": [t for _, t in params],
        "ret": ret,
        "body": tree,
        "requires": requires,
        "ensures": ensures,
    }


def reify(graph: dict, statements: bool = False) -> list[dict]:
    """Preserve graph function order. Resolve all signatures before any call.

    With `statements`, a body is a tree of statements, as in `print/Say.lean`.
    """
    try:
        if statements:
            # Profile constants that the compiler adds for every program with text.
            graph = {
                k: v
                for k, v in graph.items()
                if k != "portable_indexed_byte_data"
                and not re.fullmatch("bounded_[a-z]+(_[a-z]+)*", k)
            }
        fields(
            graph,
            {
                "schema",
                "revision",
                "prelude",
                "view",
                "identity",
                "module",
                "permits",
                "entrypoint",
                "type_facts",
                "nodes",
            },
        )
        need(
            graph["view"] == {"kind": "module"}
            and (
                set(array(graph["permits"])) <= EFFECTS
                if statements
                else graph["schema"] == "semaprax.graph.v10" and graph["permits"] == []
            ),
            "module profile",
        )
        types = set()
        for fact in array(graph["type_facts"]):
            fields(fact, {"id", "type", "facts"})
            ty = fact["id"]
            if statements and ty in PRINT_TYPES:
                continue
            need(ty in ("i64", "bool") and ty not in types, "type inventory")
            need(
                fact["type"] == {"kind": "primitive", "name": ty}
                and fact["facts"]
                == {
                    "copy": True,
                    "contains_resource": False,
                    "sized": True,
                    "needs_drop": False,
                    "layout_key": f"scalar:{ty}",
                },
                "primitive type facts",
            )
            types.add(ty)
        functions, ids, names = [], set(), set()
        for node in array(graph["nodes"]):
            key = name(node["id"])
            need(
                key not in ids and not key.startswith("declaration:"),
                "declaration identity",
            )
            ids.add(key)
            if key in PRELUDE:
                need(
                    node["kind"] == PRELUDE[key]
                    and node["identity_origin"] == "compiler_owned",
                    "core declaration",
                )
                continue
            need(node["kind"] == "function", "non-function declaration")
            display = name(node["name"])
            need(display not in names, "duplicate function name")
            names.add(display)
            functions.append(node)
        entry = name(graph["entrypoint"])
        need(
            entry in ids and entry not in PRELUDE and PRELUDE.keys() <= ids,
            "missing declarations",
        )
        signatures = {
            fn["id"]: (i, *signature(fn, entry, name(graph["module"]), statements))
            for i, fn in enumerate(functions)
        }
        for _, params, ret in signatures.values():
            need(
                ret in types and all(t in types for _, t in params),
                "signature type facts",
            )
        return [body(fn, signatures, types, statements) for fn in functions]
    except (TypeError, KeyError, RecursionError) as exc:
        raise ValueError("malformed Kernel-0 graph") from exc
