"""Read the swap-loop parameters out of one checked Vec<i64> instance.

Only the instance body decides the result. Declaration, parameter and local
names are ignored, so neither a familiar name nor an unfamiliar one matters.
"""

from typing import NamedTuple

from regression import require

VEC = "nominal:8:core.vec:1:3:i64"
I64 = {"kind": "primitive", "name": "i64"}
VECTOR = {"kind": "nominal", "declaration": "core.vec", "arguments": [I64]}
BUILTINS = frozenset({"core.vec.len", "core.vec.get", "core.vec.set"})
REFUSAL = "unsupported vector swap loop"


class Loop(NamedTuple):
    """`low = start`, then `high -= high_step; swap(low, high); low += low_step`."""

    start: int
    high_step: int
    low_step: int


REVERSAL = Loop(0, 1, 1)


def instance_key(template):
    size = len(template.encode())
    return f"semaprax.function-instance.v1:{size}:{template}:1:3:i64"


def inspect(instance, template):
    try:
        return _inspect(instance, template)
    except (KeyError, IndexError, TypeError, AttributeError) as error:
        raise ValueError(REFUSAL) from error


def _inspect(node, template):
    def need(condition):
        require(condition, REFUSAL)

    def exp(value, kind, ty, ownership="value", fields=()):
        need(
            type(value) is dict
            and set(value) == {"id", "kind", "type_id", "ownership_mode", *fields}
            and value["kind"] == kind
            and value["type_id"] == ty
            and value["ownership_mode"] == ownership
        )
        return value

    def place(value, identity, ty, ownership="value"):
        value = exp(value, "place", ty, ownership, ("place",))
        need(value["place"] == {"root": identity, "projections": []})

    def number(value, allowed):
        value = exp(value, "usize", "usize", fields=("value",))["value"]
        need(type(value) is str and value in allowed)
        return int(value)

    def binary(value, op, ty):
        value = exp(value, "binary", ty, fields=("op", "left", "right"))
        need(value["op"] == op)
        return value["left"], value["right"]

    def call(value, callee, ty, ownership, count):
        value = exp(value, "call", ty, ownership, ("callee", "args"))
        need(
            value["callee"] == callee
            and type(value["args"]) is list
            and len(value["args"]) == count
        )
        return value["args"]

    def block(value, ty, ownership, count):
        value = exp(value, "block", ty, ownership, ("statements", "tail"))
        need(type(value["statements"]) is list and len(value["statements"]) == count)
        return value["statements"], value["tail"]

    identities = set()

    def fresh(identity):
        need(type(identity) is str and identity and identity not in identities)
        identities.add(identity)
        return identity

    def binding(statement, ty, ownership="value", mutable=False):
        need(
            type(statement) is dict
            and set(statement)
            == {"kind", "binding", "value", *(("mutable",) if mutable else ())}
            and statement["kind"] == "let"
            and (not mutable or statement["mutable"] is True)
        )
        item = statement["binding"]
        need(
            set(item) == {"id", "name", "type_id", "ownership_mode"}
            and item["type_id"] == ty
            and item["ownership_mode"] == ownership
        )
        return fresh(item["id"]), statement["value"]

    def assign(statement, target, ty, ownership="value"):
        need(
            type(statement) is dict
            and set(statement) == {"kind", "target", "value"}
            and statement["kind"] == "assign"
        )
        item = statement["target"]
        need(
            set(item) == {"id", "name", "type_id", "ownership_mode"}
            and item["id"] == target
            and item["type_id"] == ty
            and item["ownership_mode"] == ownership
        )
        return statement["value"]

    key = instance_key(template)
    need(
        type(node) is dict
        and node["kind"] == "function_instance"
        and node["template"] == template
        and node["instance"] == key
        and node["id"] == f"semaprax.function-execution.v1:generic:{len(key)}:{key}"
        and node["type_arguments"] == [I64]
        and node["return_type"] == VECTOR
        and node["requires_graph"] == []
        and node["ensures_graph"] == []
        and node.get("effects", []) == []
        and type(node["params"]) is list
        and len(node["params"]) == 1
    )
    param = node["params"][0]
    need(
        set(param) == {"id", "name", "type", "ownership_mode"}
        and param["type"] == VECTOR
        and param["ownership_mode"] == "own"
    )
    values = fresh(param["id"])

    statements, tail = block(node["body"], VEC, "own", 4)
    vector, value = binding(statements[0], VEC, "own", True)
    place(value, values, VEC, "own")
    low, value = binding(statements[1], "usize", mutable=True)
    start = number(value, ("0", "1"))
    high, value = binding(statements[2], "usize", mutable=True)
    place(call(value, "core.vec.len", "usize", "value", 1)[0], vector, VEC, "own")
    place(tail, vector, VEC, "own")

    loop = statements[3]
    need(set(loop) == {"kind", "condition", "body"} and loop["kind"] == "while")
    left, right = binary(loop["condition"], "<", "bool")
    place(right, high, "usize")
    left, right = binary(left, "+", "usize")
    place(left, low, "usize")
    number(right, ("1",))

    body, tail = block(loop["body"], "i64", "value", 6)
    # The parser supplies this discarded zero when the source omits a value.
    need(exp(tail, "int", "i64", fields=("value",))["value"] == "0")

    left, right = binary(assign(body[0], high, "usize"), "-", "usize")
    place(left, high, "usize")
    high_step = number(right, ("1", "2"))

    def read(statement, index):
        item, value = binding(statement, "i64")
        args = call(value, "core.vec.get", "i64", "value", 2)
        place(args[0], vector, VEC, "own")
        place(args[1], index, "usize")
        return item

    first, last = read(body[1], low), read(body[2], high)
    for statement, index, item in ((body[3], low, last), (body[4], high, first)):
        value = assign(statement, vector, VEC, "own")
        args = call(value, "core.vec.set", VEC, "own", 3)
        place(args[0], vector, VEC, "own")
        place(args[1], index, "usize")
        place(args[2], item, "i64")

    left, right = binary(assign(body[5], low, "usize"), "+", "usize")
    place(left, low, "usize")
    return Loop(start, high_step, number(right, ("1", "2")))
