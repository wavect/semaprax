"""Bounded symbolic lowering of pure scalar functions with direct calls."""

import z3
import body_terms

require = body_terms.require


class Lowerer(body_terms.Lowerer):
    max_active = 1

    def argument(self, i, t):
        return (
            z3.BitVec(
                f"x{i}{'u' if t in ('u8', 'usize') else ''}",
                {"i64": 64, "i32": 32, "u8": 8, "usize": 64}[t],
            )
            if t in ("i64", "i32", "u8", "usize")
            else z3.Bool(f"x{i}")
        )

    def __init__(self, nodes, *, allow_bitwise=False):
        super().__init__(allow_bitwise=allow_bitwise)
        self.nodes = nodes
        self.stack = []
        self.binding_count = 0

    def binding(self, b, env, value):
        self.binding_count += 1
        require(self.binding_count <= 512, "binding limit")
        super().binding(b, env, value)

    def expr(self, e, env, expected, depth=0):
        if type(e) is not dict or e.get("kind") != "call":
            return super().expr(e, env, expected, depth)
        if (
            e.get("callee") in body_terms.INTEGER_CASTS
            and e.get("callee") not in self.nodes
        ):
            return super().expr(e, env, expected, depth)
        if self.allow_bitwise and e.get("callee") not in self.nodes:
            # The inventory validated the builtin. The scalar lowerer
            # checks the exact identity and lowers arguments through self.
            return super().expr(e, env, expected, depth)
        self.count += 1
        require(
            self.count <= 512
            and depth <= 80
            and e.get("type_id") == expected
            and e.get("ownership_mode") == "value",
            "invalid call",
        )
        key = e.get("callee")
        require(type(key) is str and key in self.nodes, "invalid callee")
        node = self.nodes[key]
        require(
            type(node) is dict
            and type(node.get("params")) is list
            and type(e.get("args")) is list
            and len(e["args"]) == len(node["params"]) <= 4
            and node.get("return_type_id") == expected,
            "invalid call signature",
        )
        values, safety = [], []
        for arg, param in zip(e["args"], node["params"]):
            require(
                type(param) is dict and param.get("type_id") in self.value_types,
                "invalid parameter",
            )
            value, safe = self.expr(arg, env, param["type_id"], depth + 1)
            values.append(value)
            safety.append(safe)
        terms = self.function(key, values)
        for value, safe in terms.pre:
            safety.extend((safe, value))
        safety.append(terms.body[1])
        for value, safe in terms.post:
            safety.extend((safe, value))
        return terms.body[0], z3.And(*safety)

    def function(self, key, values=None):
        require(
            type(key) is str
            and key in self.nodes
            and self.stack.count(key) < self.max_active
            and len(self.stack) < 32,
            "recursive or excessive call",
        )
        node = self.nodes[key]
        require(
            type(node) is dict
            and node.get("kind") == "function"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and len(node["params"]) <= 4,
            "invalid function",
        )
        self.stack.append(key)
        previous = self.bindings
        self.bindings = set()
        try:
            env, args = {}, []
            for i, param in enumerate(node["params"]):
                require(
                    type(param) is dict and param.get("type_id") in self.value_types,
                    "invalid parameter",
                )
                value = (
                    values[i]
                    if values is not None
                    else self.argument(i, param["type_id"])
                )
                self.binding(param, env, value)
                args.append(value)
            result = node["result"]
            require(
                type(result) is dict
                and result.get("id") == node.get("result_id")
                and result.get("type_id") == node.get("return_type_id")
                and result.get("type_id") in self.value_types,
                "invalid result",
            )

            def clauses(name):
                items = node[name]
                require(type(items) is list and len(items) <= 8, "invalid clauses")
                return [self.expr(item, env, "bool") for item in items]

            pre = clauses("requires_graph")
            body = self.expr(node["body"], env, result["type_id"])
            self.binding(result, env, body[0])
            post = clauses("ensures_graph")
            return body_terms.Terms(args, pre, body, post)
        finally:
            self.bindings = previous
            self.stack.pop()


def lower(nodes, root, *, allow_bitwise=False):
    try:
        require(type(nodes) is dict, "invalid functions")
        return Lowerer(nodes, allow_bitwise=allow_bitwise).function(root)
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as exc:
        raise ValueError("invalid function graph") from exc
