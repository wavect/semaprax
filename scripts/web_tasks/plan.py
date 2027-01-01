"""Derive a browser task plan from one decoded SEMAPRAX module graph.

`plan(graph)` reads graph data only. It admits a module whose `main` is exactly
one `tasks { ... }` scope over i64 constants and earlier results, and raises
`PlanError` for everything else. The plan grants no authority.

The graph does not record a Project's `web_exports`. This module checks what
the graph can show (a monomorphic function with an explicit persistent identity
and an effect-free i64 signature). The caller must still check every planned
function against the manifest's `web_exports`, and bind the plan to the same
graph revision as the Wasm module.

Node shapes follow `src/graph.rs`, `src/graph/expression.rs` and
`src/graph/task_scopes.rs`. Graph v15 is selected only when a function contains
a `while` loop. A module without one has the same node shapes under v10.
"""

import re

SCHEMAS = ("semaprax.graph.v10", "semaprax.graph.v15")
MAX_TASKS = 32
MAX_ARGUMENTS = 8
I64_MIN = -(2**63)
I64_MAX = 2**63 - 1

_DECIMAL = re.compile(r"(?:0|-?[1-9][0-9]{0,18})", re.ASCII)
_NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*", re.ASCII)
# Checked facts that neither grant authority nor change how a call executes.
_TOP_LEVEL = {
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
    "laws",
    "test_inputs",
    "derived_equality",
}


class PlanError(ValueError):
    """The graph is outside the restricted browser task profile."""


def _require(condition, message):
    if not condition:
        raise PlanError(message)


def _object(value, what):
    _require(type(value) is dict, f"{what} must be an object")
    return value


def _array(value, what):
    _require(type(value) is list, f"{what} must be an array")
    return value


def _text(value, what):
    _require(type(value) is str and value != "", f"{what} must be a nonempty string")
    return value


def _empty(owner, key, what):
    _require(_array(owner.get(key), f"{what} {key}") == [], f"{what} has {key}")


def _expression(value, kind, keys, what):
    """Check one i64 by-value expression with exactly the expected fields."""
    value = _object(value, what)
    _require(value.get("kind") == kind, f"{what} must be a {kind} expression")
    _require(
        set(value) == {"id", "type_id", "ownership_mode", "kind"} | keys,
        f"{what} has unexpected fields",
    )
    _text(value["id"], f"{what} id")
    _require(
        value["type_id"] == "i64" and value["ownership_mode"] == "value",
        f"{what} must be an i64 value",
    )
    return value


def _place(value, what):
    """Return the value ID of an unprojected read."""
    place = _object(_expression(value, "place", {"place"}, what)["place"], what)
    _require(set(place) == {"root", "projections"}, f"{what} has unexpected fields")
    _empty(place, "projections", what)
    return _text(place["root"], f"{what} root")


def _functions(graph):
    functions = {}
    names = set()
    for node in _array(graph.get("nodes"), "graph nodes"):
        node = _object(node, "graph node")
        # Every module carries the compiler's Option and Result declarations.
        if (
            node.get("kind") in ("variant", "variant_case", "case_field")
            and node.get("identity_origin") == "compiler_owned"
        ):
            continue
        # Authored type, interface, import and generic nodes are outside this
        # profile.
        _require(node.get("kind") == "function", "graph has a non-function declaration")
        _require("owner" not in node, "graph has a method")
        identity = _text(node.get("id"), "function id")
        name = _text(node.get("name"), "function name")
        _require(_NAME.fullmatch(name) is not None, "invalid function name")
        _require(
            identity not in functions and name not in names,
            "duplicate function identity or name",
        )
        functions[identity] = node
        names.add(name)
    return functions


def _signature(function, what):
    """Check an effect-free by-value i64 signature and return its arity."""
    _empty(function, "effects", what)
    _require(function.get("return_type_id") == "i64", f"{what} must return i64")
    result = _object(function.get("result"), f"{what} result")
    _require(
        result.get("type_id") == "i64" and result.get("ownership_mode") == "value",
        f"{what} must return an i64 value",
    )
    params = _array(function.get("params"), f"{what} params")
    _require(len(params) <= MAX_ARGUMENTS, f"{what} has too many parameters")
    for param in params:
        param = _object(param, f"{what} parameter")
        _require(
            param.get("type_id") == "i64" and param.get("ownership_mode") == "value",
            f"{what} parameters must be i64 values",
        )
    return len(params)


def _target(functions, callee, entrypoint):
    _require(callee in functions, "task target is not a function in this graph")
    _require(callee != entrypoint, "a task cannot call main")
    function = functions[callee]
    what = f"task target {function['name']}"
    _require(
        function.get("identity_origin") == "explicit"
        and function.get("persistent") is True,
        f"{what} needs an explicit @id",
    )
    return function["name"], _signature(function, what)


def _argument(value, results, what):
    """Return one plan argument and the task value ID it reads, if any."""
    kind = _object(value, what).get("kind")
    if kind == "int":
        text = _expression(value, "int", {"value"}, what)["value"]
        _require(
            type(text) is str
            and _DECIMAL.fullmatch(text) is not None
            and I64_MIN <= int(text) <= I64_MAX,
            f"{what} is not a canonical i64 constant",
        )
        return {"constant": text}, None
    _require(kind == "place", f"{what} must be a constant or an earlier task")
    root = _place(value, what)
    _require(root in results, f"{what} does not read an earlier task")
    return {"task": results[root]}, root


def _check_fact(fact, binding, call, reads, what):
    """Cross-check the derived task fact against the executable body."""
    fact = _object(fact, f"{what} fact")
    _require(
        fact.get("id") == binding["id"]
        and fact.get("name") == binding["name"]
        and fact.get("call") == call["id"]
        and fact.get("callee") == call["callee"]
        and fact.get("type") == "i64",
        f"{what} disagrees with its task fact",
    )
    edges = []
    for edge in _array(fact.get("dependencies"), f"{what} dependencies"):
        edge = _object(edge, f"{what} dependency")
        # bool is an int subclass, so test the exact type.
        _require(type(edge.get("argument")) is int, f"{what} has an invalid dependency")
        edges.append((edge["argument"], edge.get("task")))
    _require(edges == reads, f"{what} disagrees with its dependencies")


def plan(graph):
    """Return `{"tasks": [...], "join": index}` or raise `PlanError`.

    Tasks keep source order, which is the reference order for selecting a
    failure. Constants stay decimal strings because JSON numbers in JavaScript
    cannot hold every i64.
    """
    graph = _object(graph, "graph")
    _require(graph.get("schema") in SCHEMAS, "unsupported graph schema")
    _require(set(graph) <= _TOP_LEVEL, "graph has facts outside this profile")
    _require(graph.get("view") == {"kind": "module"}, "graph must be a module view")
    _empty(graph, "permits", "module")

    functions = _functions(graph)
    entrypoint = _text(graph.get("entrypoint"), "graph entrypoint")
    _require(entrypoint in functions, "graph has no entrypoint function")
    main = functions[entrypoint]
    _require(main["name"] == "main", "the entrypoint must be main")
    _require(_signature(main, "main") == 0, "main must take no parameters")
    _empty(main, "requires_graph", "main")
    _empty(main, "ensures_graph", "main")

    # The task marker exists only in `task_scopes`. An ordinary block with the
    # same lets has an identical body, so the fact is required, not optional.
    scopes = _array(main.get("task_scopes"), "main task_scopes")
    _require(len(scopes) == 1, "main must have exactly one tasks scope")
    scope = _object(scopes[0], "task scope")
    _require(
        scope.get("schema") == "semaprax.task-scope.v1"
        and scope.get("schedule") == "source_order",
        "unsupported task scope",
    )

    block_keys = {"statements", "tail"}
    body = _expression(main.get("body"), "block", block_keys, "main body")
    _empty(body, "statements", "main body")
    block = _expression(body["tail"], "block", block_keys, "main tail")
    _require(scope.get("id") == block["id"], "main tail is not its tasks scope")

    statements = _array(block["statements"], "task statements")
    facts = _array(scope.get("tasks"), "task facts")
    _require(1 <= len(statements) <= MAX_TASKS, "task count is out of range")
    _require(len(facts) == len(statements), "task facts disagree with the body")

    tasks = []
    results = {}
    for index, (statement, fact) in enumerate(zip(statements, facts)):
        what = f"task {index}"
        statement = _object(statement, what)
        # A mutable binding carries an additional `mutable` field.
        _require(
            set(statement) == {"kind", "binding", "value"}
            and statement["kind"] == "let",
            f"{what} must be an immutable let",
        )
        binding = _object(statement["binding"], f"{what} binding")
        value_id = _text(binding.get("id"), f"{what} binding id")
        _text(binding.get("name"), f"{what} binding name")
        _require(
            binding.get("type_id") == "i64"
            and binding.get("ownership_mode") == "value",
            f"{what} must bind an i64 value",
        )
        _require(value_id not in results, f"{what} repeats a value id")

        call = _expression(
            statement["value"], "call", {"callee", "args"}, f"{what} call"
        )
        callee = _text(call["callee"], f"{what} callee")
        name, arity = _target(functions, callee, entrypoint)
        arguments = _array(call["args"], f"{what} arguments")
        _require(len(arguments) == arity, f"{what} has the wrong argument count")

        planned = []
        reads = []
        for position, argument in enumerate(arguments):
            item, root = _argument(argument, results, f"{what} argument {position}")
            planned.append(item)
            if root is not None:
                reads.append((position, root))
        _check_fact(fact, binding, call, reads, what)
        tasks.append({"name": name, "args": planned})
        # Publish after the arguments so a task cannot read itself.
        results[value_id] = index

    joined = _place(block["tail"], "join")
    _require(joined in results, "join does not name a task")
    _require(scope.get("join") == joined, "join disagrees with its task fact")
    return {"tasks": tasks, "join": results[joined]}
