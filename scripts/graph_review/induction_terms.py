"""One-step symbolic lowering for induction over direct recursive calls."""

import z3
import body_terms
from call_eval import BITWISE, BITWISE_ARITY
import call_terms

require = body_terms.require


def inspect(expr, forbidden_result=None, *, allow_bitwise=False):
    """Check calls and optional result references in a bounded graph subtree."""
    todo = [expr]
    count = 0
    while todo:
        item = todo.pop()
        count += 1
        require(count <= 4096, "contract inspection limit")
        if type(item) is dict:
            require(item.get("kind") != "call_instance", "call in contract")
            if item.get("kind") == "call":
                args = item.get("args")
                require(
                    allow_bitwise
                    and type(item.get("callee")) is str
                    and item["callee"] in BITWISE
                    and type(item.get("id")) is str
                    and bool(item["id"])
                    and item.get("type_id") == "i64"
                    and item.get("ownership_mode") == "value"
                    and type(args) is list
                    and len(args) == BITWISE_ARITY[item["callee"]]
                    and all(
                        type(arg) is dict
                        and arg.get("type_id") == "i64"
                        and arg.get("ownership_mode") == "value"
                        for arg in args
                    ),
                    "call in contract",
                )
            if item.get("kind") == "place" and forbidden_result is not None:
                place = item.get("place")
                require(
                    type(place) is dict and place.get("root") != forbidden_result,
                    "summary depends on result",
                )
            todo.extend(item.values())
        elif type(item) is list:
            todo.extend(item)


def result_place(e, result_id):
    return (
        type(e) is dict
        and e.get("kind") == "place"
        and type(e.get("place")) is dict
        and e["place"].get("root") == result_id
        and e["place"].get("projections") == []
    )


class Lowerer(call_terms.Lowerer):
    def __init__(self, nodes, root, *, allow_bitwise=False, rank_prefix=None):
        require(type(nodes) is dict, "invalid functions")
        require(
            not allow_bitwise or not (BITWISE & nodes.keys()),
            "ambiguous builtin identity",
        )
        super().__init__(nodes, allow_bitwise=allow_bitwise)
        require(
            rank_prefix is None or (type(rank_prefix) is int and 1 <= rank_prefix <= 4),
            "invalid rank prefix",
        )
        self.rank_prefix = rank_prefix
        self.root = root
        self.edges = []
        self.markers = []

    def expr(self, e, env, expected, depth=0):
        if type(e) is not dict or e.get("kind") != "call":
            return super().expr(e, env, expected, depth)
        if (
            self.allow_bitwise
            and type(e.get("callee")) is str
            and e["callee"] in BITWISE
        ):
            require(type(e.get("id")) is str and e["id"], "invalid call identity")
            return super().expr(e, env, expected, depth)
        self.count += 1
        require(
            self.count <= 512
            and depth <= 80
            and e.get("type_id") == expected
            and e.get("ownership_mode") == "value",
            "invalid call",
        )
        site, key = e.get("id"), e.get("callee")
        require(
            type(site) is str and site and type(key) is str and key in self.nodes,
            "invalid call identity",
        )
        target = self.nodes[key]
        require(
            type(target) is dict
            and target.get("kind") == "function"
            and target.get("effects") == []
            and type(target.get("params")) is list
            and type(e.get("args")) is list
            and len(e["args"]) == len(target["params"]) <= 4
            and target.get("return_type_id") == expected
            and expected in ("i64", "bool"),
            "invalid call signature",
        )
        result = target["result"]
        require(
            type(result) is dict
            and result.get("id") == target.get("result_id")
            and result.get("type_id") == expected
            and result.get("ownership_mode") == "value",
            "invalid result",
        )
        pre, post = target["requires_graph"], target["ensures_graph"]
        require(
            type(pre) is list
            and len(pre) <= 8
            and type(post) is list
            and 1 <= len(post) <= 8,
            "missing summary",
        )
        for item in pre + post:
            inspect(item, allow_bitwise=self.allow_bitwise)
        summary = post[0]
        require(
            type(summary) is dict
            and summary.get("kind") == "binary"
            and (
                summary.get("op") == "=="
                or (expected == "i64" and summary.get("op") in (">=", "<="))
            )
            and summary.get("type_id") == "bool"
            and summary.get("ownership_mode") == "value"
            and result_place(summary.get("left"), result["id"]),
            "invalid summary",
        )
        rhs = summary["right"]
        inspect(rhs, result["id"], allow_bitwise=self.allow_bitwise)
        values, safety = [], []
        for arg, param in zip(e["args"], target["params"]):
            require(
                type(param) is dict and param.get("type_id") in ("i64", "bool"),
                "invalid parameter",
            )
            value, safe = self.expr(arg, env, param["type_id"], depth + 1)
            values.append(value)
            safety.append(safe)
        old = self.bindings
        self.bindings = set()
        try:
            scope = {}
            for param, value in zip(target["params"], values):
                self.binding(param, scope, value)
            for clause in pre:
                value, safe = self.expr(clause, scope, "bool", depth + 1)
                safety.extend((safe, value))
            value, safe = self.expr(rhs, scope, expected, depth + 1)
            safety.append(safe)
            if summary["op"] != "==":
                # A different free word at each call. Clamping covers every
                # permitted result, even at signed extrema, without a new
                # assumption that could hide a failed bound or descent.
                candidate = z3.FreshConst(value.sort())
                allowed = (
                    candidate >= value if summary["op"] == ">=" else candidate <= value
                )
                value = z3.If(allowed, candidate, value)
        finally:
            self.bindings = old
        caller = self.nodes[self.root]
        caller_rank = [
            z3.BitVec(f"x{i}", 64)
            for i, p in enumerate(caller["params"])
            if p.get("type_id") == "i64"
        ]
        target_rank = [
            v for p, v in zip(target["params"], values) if p["type_id"] == "i64"
        ]
        descent = None
        # Select the same prefix at every site. A short signature must
        # never silently reduce the requested number of coordinates.
        width = self.rank_prefix
        if width is not None:
            caller_rank = caller_rank[:width]
            target_rank = target_rank[:width]
        if (
            caller_rank
            and len(caller_rank) == len(target_rank)
            and (width is None or len(caller_rank) == width)
        ):
            natural = [x >= 0 for x in caller_rank + target_rank]
            decrease = [
                z3.And(
                    *(target_rank[j] == caller_rank[j] for j in range(i)),
                    target_rank[i] < caller_rank[i],
                )
                for i in range(len(caller_rank))
            ]
            descent = z3.And(*natural, z3.Or(*decrease))
        marker = z3.FreshBool("call")
        self.markers.append(marker)
        self.edges.append(dict(site=site, target=key, guard=None, descent=descent))
        return value, z3.And(*safety, marker)


def lower(nodes, root, *, allow_bitwise=False, rank_prefix=None):
    try:
        require(
            type(nodes) is dict and type(root) is str and root in nodes, "invalid root"
        )
        node = nodes[root]
        require(type(node) is dict, "invalid root")
        for name in ("requires_graph", "ensures_graph"):
            clauses = node[name]
            require(type(clauses) is list and len(clauses) <= 8, "invalid clauses")
            for clause in clauses:
                inspect(clause, allow_bitwise=allow_bitwise)
        worker = Lowerer(
            nodes, root, allow_bitwise=allow_bitwise, rank_prefix=rank_prefix
        )
        terms = worker.function(root)
        safety = terms.body[1]
        all_true = [(marker, z3.BoolVal(True)) for marker in worker.markers]
        base = z3.substitute(safety, *all_true) if all_true else safety
        for i, edge in enumerate(worker.edges):
            substitutions = [
                (marker, z3.BoolVal(i != j)) for j, marker in enumerate(worker.markers)
            ]
            edge["guard"] = z3.Not(z3.substitute(safety, *substitutions))
        terms.body = (terms.body[0], base)
        return terms, worker.edges
    except (KeyError, TypeError, IndexError, RecursionError, z3.Z3Exception) as exc:
        raise ValueError("invalid induction graph") from exc
