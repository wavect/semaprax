"""Recognize the checked i64 list map/filter loop and two wrong-body controls."""

from regression import require

VEC = "nominal:8:core.vec:1:3:i64"
I64 = {"kind": "primitive", "name": "i64"}
VECTOR = {"kind": "nominal", "declaration": "core.vec", "arguments": [I64]}


def inspect_adapter(instance, operation):
    try:
        return _inspect_adapter(instance, operation)
    except (KeyError, IndexError, TypeError, AttributeError) as error:
        raise ValueError("unsupported list adapter shape") from error


def _inspect_adapter(instance, operation):
    def need(condition):
        require(condition, "unsupported list adapter shape")

    def obj(value):
        need(type(value) is dict)
        return value

    def exp(value, kind, ty, ownership="value", fields=()):
        value = obj(value)
        need(
            set(value) == {"id", "kind", "type_id", "ownership_mode", *fields}
            and type(value["id"]) is str
            and bool(value["id"])
            and value["kind"] == kind
            and value["type_id"] == ty
            and value["ownership_mode"] == ownership
        )
        return value

    def place(value, identity, ty, ownership="value"):
        value = exp(value, "place", ty, ownership, ("place",))
        need(value["place"] == {"root": identity, "projections": []})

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

    def binding(statement, name, ty, ownership, mutable=False):
        statement = obj(statement)
        need(
            set(statement)
            == (
                {"kind", "binding", "value", "mutable"}
                if mutable
                else {"kind", "binding", "value"}
            )
            and statement["kind"] == "let"
            and (not mutable or statement["mutable"] is True)
        )
        item = obj(statement["binding"])
        need(
            set(item) == {"id", "name", "type_id", "ownership_mode"}
            and item["name"] == name
            and item["type_id"] == ty
            and item["ownership_mode"] == ownership
            and type(item["id"]) is str
            and bool(item["id"])
        )
        return item["id"], statement["value"]

    def assign(statement, target, ty, ownership):
        statement = obj(statement)
        need(
            set(statement) == {"kind", "target", "value"}
            and statement["kind"] == "assign"
        )
        dest = obj(statement["target"])
        need(
            set(dest) == {"id", "name", "type_id", "ownership_mode"}
            and dest["id"] == target
            and dest["type_id"] == ty
            and dest["ownership_mode"] == ownership
        )
        return statement["value"]

    def literal(value, kind, ty, expected):
        value = exp(value, kind, ty, fields=("value",))
        need(type(value["value"]) is type(expected) and value["value"] == expected)

    need(operation in ("map", "filter"))
    node = obj(instance)
    template = "std.list." + operation
    key = f"semaprax.function-instance.v1:{len(template)}:{template}:1:3:i64"
    execution = f"semaprax.function-execution.v1:generic:{len(key)}:{key}"
    need(
        node.get("kind") == "function_instance"
        and node.get("persistent") is False
        and node.get("template") == template
        and node.get("instance") == key
        and node.get("id") == execution
        and node.get("type_arguments") == [I64]
        and node.get("return_type") == VECTOR
        and node.get("requires_graph") == []
        and node.get("ensures_graph") == []
        and node.get("effects", []) == []
    )
    params = node.get("params")
    need(type(params) is list and len(params) == 2)
    callback_result = "i64" if operation == "map" else "bool"
    callback_ty = {
        "kind": "function",
        "parameters": [I64],
        "result": {"kind": "primitive", "name": callback_result},
    }
    for param, name, ty, ownership in zip(
        params, ("values", "callback"), (VECTOR, callback_ty), ("own", "value")
    ):
        need(
            type(param) is dict
            and set(param) == {"id", "name", "type", "ownership_mode"}
            and param["name"] == name
            and param["type"] == ty
            and param["ownership_mode"] == ownership
            and type(param["id"]) is str
            and bool(param["id"])
        )
    values, callback = (p["id"] for p in params)
    statements, tail = block(node.get("body"), VEC, "own", 4)
    length, init = binding(statements[0], "length", "usize", "value")
    args = call(init, "core.vec.len", "usize", "value", 1)
    place(args[0], values, VEC, "own")
    output, init = binding(statements[1], "output", VEC, "own", True)
    args = call(init, "core.vec.with-capacity", VEC, "own", 1)
    place(args[0], length, "usize")
    index, init = binding(statements[2], "index", "usize", "value", True)
    literal(init, "usize", "usize", "0")
    need(len({values, callback, length, output, index}) == 5)
    place(tail, output, VEC, "own")

    def comparison(value):
        value = exp(value, "binary", "bool", fields=("op", "left", "right"))
        need(value["op"] == "<")
        place(value["left"], index, "usize")
        place(value["right"], length, "usize")

    loop = obj(statements[3])
    need(set(loop) == {"kind", "condition", "body"} and loop["kind"] == "while")
    comparison(loop["condition"])
    body, tail = block(loop["body"], "bool", "value", 2 if operation == "map" else 3)
    comparison(tail)

    def get(value):
        args = call(value, "core.vec.get", "i64", "value", 2)
        place(args[0], values, VEC, "own")
        place(args[1], index, "usize")

    def invoke(value):
        value = exp(
            value,
            "invoke",
            callback_result,
            fields=("callable", "args", "candidate_targets"),
        )
        need(
            type(value["candidate_targets"]) is list
            and all(type(x) is str and x for x in value["candidate_targets"])
            and type(value["args"]) is list
            and len(value["args"]) == 1
        )
        place(
            value["callable"],
            callback,
            f"function:v1:1:3:i64{len(callback_result)}:{callback_result}",
        )
        return value["args"][0]

    def push(statement):
        args = call(
            assign(statement, output, VEC, "own"), "core.vec.push", VEC, "own", 2
        )
        place(args[0], output, VEC, "own")
        return args[1]

    if operation == "map":
        if obj(body[0]).get("kind") == "assign":
            get(invoke(push(body[0])))
            count = 1
        else:
            discarded, value = binding(body[0], "discarded", "i64", "value")
            need(discarded not in {values, callback, length, output, index})
            get(invoke(value))
            count = 0
    else:
        item, value = binding(body[0], "item", "i64", "value")
        need(item not in {values, callback, length, output, index})
        get(value)
        kept, value = binding(body[1], "kept", "bool", "value")
        need(kept not in {values, callback, length, output, index, item})
        branch = exp(value, "if", "bool", fields=("condition", "then", "else"))
        place(invoke(branch["condition"]), item, "i64")
        then = obj(branch["then"])
        need(type(then.get("statements")) is list and len(then["statements"]) in (1, 2))
        count = len(then["statements"])
        steps, tail = block(then, "bool", "value", count)
        for statement in steps:
            place(push(statement), item, "i64")
        literal(tail, "bool", "bool", True)
        _, tail = block(branch["else"], "bool", "value", 0)
        literal(tail, "bool", "bool", False)
    step = assign(body[-1], index, "usize", "value")
    step = exp(step, "binary", "usize", fields=("op", "left", "right"))
    need(step["op"] == "+")
    place(step["left"], index, "usize")
    literal(step["right"], "usize", "usize", "1")
    return count
