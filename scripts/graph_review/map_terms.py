"""Bounded symbolic terms for checked i64 and string-keyed map expressions."""

from dataclasses import dataclass
import operator

import z3
import record_utf8
from regression import require

MAP = "nominal:22:core.collection.map.v2:2:3:i643:i64"
TEXT_MAP = "map:string:i64:v1"
LO, HI = -(1 << 63), (1 << 63) - 1
MAX_USIZE = (1 << 64) - 1
MAX_PAIRS = 64


@dataclass(frozen=True)
class Table:
    # Input pairs are each present; added symbolic pairs may be conditional.
    pairs: list
    capacity: int | None
    present: tuple | None = None
    text: bool = False

    def flags(self):
        return (
            self.present
            if self.present is not None
            else (z3.BoolVal(True),) * len(self.pairs)
        )


def term(expr, env, safety, path):
    require(
        type(env) is dict and type(safety) is list and z3.is_bool(path),
        "unsupported map environment",
    )
    remaining = [512]

    def need(ok):
        require(ok, "unsupported map expression")

    def safe(guard, condition):
        need(z3.is_bool(condition))
        safety.append(z3.Implies(guard, condition))

    def integer(value):
        need(z3.is_int(value))
        return value

    def boolean(value):
        need(z3.is_bool(value))
        return value

    def string(value):
        need(z3.is_string(value))
        return value

    def table(value):
        need(
            isinstance(value, Table)
            and type(value.pairs) is list
            and len(value.pairs) <= MAX_PAIRS
            and type(value.text) is bool
            and (
                value.capacity is None
                or type(value.capacity) is int
                and 0 <= value.capacity <= (1048576 if value.text else 65536)
            )
        )
        flags = value.flags()
        need(len(flags) == len(value.pairs) and all(z3.is_bool(flag) for flag in flags))
        for pair in value.pairs:
            need(
                type(pair) is tuple
                and len(pair) == 2
                and (z3.is_string(pair[0]) if value.text else z3.is_int(pair[0]))
                and z3.is_int(pair[1])
            )
        return value

    def length(value):
        flags = table(value).flags()
        return z3.Sum(*[z3.If(flag, 1, 0) for flag in flags]) if flags else z3.IntVal(0)

    def has(value, key):
        value = table(value)
        return z3.Or(
            *[
                z3.And(flag, old == key)
                for (old, _), flag in zip(value.pairs, value.flags(), strict=True)
            ]
        )

    def lookup(value, key, fallback):
        value = table(value)
        result = fallback
        for (old, item), flag in reversed(
            list(zip(value.pairs, value.flags(), strict=True))
        ):
            result = z3.If(z3.And(flag, old == key), item, result)
        return result

    def lower(node, scope, guard, depth):
        remaining[0] -= 1
        need(
            remaining[0] >= 0
            and depth <= 80
            and type(node) is dict
            and type(node.get("id")) is str
            and bool(node["id"])
        )
        kind, ty, ownership = (
            node.get("kind"),
            node.get("type_id"),
            node.get("ownership_mode"),
        )
        need(ty in ("i64", "usize", "bool", "string", MAP, TEXT_MAP))
        need(
            ownership
            in (("own", "borrow") if ty in (MAP, TEXT_MAP, "string") else ("value",))
        )

        def sub(child, branch=guard):
            return lower(child, scope, branch, depth + 1)

        if kind in ("int", "usize"):
            need(
                ty == ("i64" if kind == "int" else "usize")
                and type(node.get("value")) is str
            )
            text = node["value"]
            try:
                value = int(text)
            except ValueError:
                need(False)
            need(
                str(value) == text
                and (LO <= value <= HI if ty == "i64" else 0 <= value <= MAX_USIZE)
            )
            return z3.IntVal(value)
        if kind == "string":
            need(ty == "string" and type(node.get("value")) is str)
            return record_utf8.encode(node["value"])
        if kind == "bool":
            need(ty == "bool" and type(node.get("value")) is bool)
            return z3.BoolVal(node["value"])
        if kind == "place":
            place = node.get("place")
            need(
                type(place) is dict
                and set(place) == {"root", "projections"}
                and place["projections"] == []
                and place["root"] in scope
            )
            value = scope[place["root"]]
            return (
                table(value)
                if ty in (MAP, TEXT_MAP) and table(value).text == (ty == TEXT_MAP)
                else string(value)
                if ty == "string"
                else boolean(value)
                if ty == "bool"
                else integer(value)
            )
        if kind == "block":
            statements = node.get("statements")
            need(type(statements) is list and len(statements) <= 64)
            local = dict(scope)
            original = set(scope)
            for statement in statements:
                need(type(statement) is dict)
                if statement.get("kind") == "let":
                    need(
                        set(statement)
                        in (
                            {"kind", "binding", "value"},
                            {"kind", "binding", "value", "mutable"},
                        )
                        and ("mutable" not in statement or statement["mutable"] is True)
                    )
                    binding = statement["binding"]
                    need(
                        type(binding) is dict
                        and type(binding.get("id")) is str
                        and binding["id"]
                        and binding["id"] not in local
                        and binding.get("type_id") == statement["value"].get("type_id")
                        and binding.get("ownership_mode") in ("value", "own")
                    )
                    local[binding["id"]] = lower(
                        statement["value"], local, guard, depth + 1
                    )
                elif statement.get("kind") == "assign":
                    need(set(statement) == {"kind", "target", "value"})
                    target = statement["target"]
                    need(
                        type(target) is dict
                        and target.get("id") in local
                        and target["id"] not in original
                        and target.get("type_id") == statement["value"].get("type_id")
                    )
                    local[target["id"]] = lower(
                        statement["value"], local, guard, depth + 1
                    )
                else:
                    need(False)
            return lower(node["tail"], local, guard, depth + 1)
        if kind == "unary":
            if node.get("op") == "!" and ty == "bool":
                return z3.Not(boolean(sub(node["value"])))
            need(
                node.get("op") == "-"
                and ty == "i64"
                and node["value"].get("type_id") == "i64"
            )
            value = integer(sub(node["value"]))
            safe(guard, value != LO)
            return -value
        if kind == "if":
            condition = boolean(sub(node["condition"]))
            left_scope, right_scope = dict(scope), dict(scope)
            left = lower(node["then"], left_scope, z3.And(guard, condition), depth + 1)
            right = lower(
                node["else"], right_scope, z3.And(guard, z3.Not(condition)), depth + 1
            )
            need(
                all(
                    left_scope[k] is scope[k] and right_scope[k] is scope[k]
                    for k in scope
                )
            )
            need(not isinstance(left, Table) and not isinstance(right, Table))
            return z3.If(condition, left, right)
        if kind == "binary":
            op = node.get("op")
            left = sub(node["left"])
            if op in ("&&", "||"):
                need(ty == "bool")
                left = boolean(left)
                right = boolean(
                    sub(
                        node["right"],
                        z3.And(guard, left if op == "&&" else z3.Not(left)),
                    )
                )
                return z3.And(left, right) if op == "&&" else z3.Or(left, right)
            right = sub(node["right"])
            operand = node["left"].get("type_id")
            need(operand == node["right"].get("type_id"))
            if op in ("+", "-"):
                need(ty == operand and ty in ("i64", "usize"))
                result = (
                    integer(left) + integer(right)
                    if op == "+"
                    else integer(left) - integer(right)
                )
                safe(
                    guard,
                    z3.And(
                        result >= (LO if ty == "i64" else 0),
                        result <= (HI if ty == "i64" else MAX_USIZE),
                    ),
                )
                return result
            need(ty == "bool" and op in ("==", "!=", "<", "<=", ">", ">="))
            if operand == "bool":
                need(op in ("==", "!="))
                left, right = boolean(left), boolean(right)
            elif operand == "string":
                need(op in ("==", "!="))
                left, right = string(left), string(right)
            else:
                need(operand in ("i64", "usize"))
                left, right = integer(left), integer(right)
            return {
                "==": operator.eq,
                "!=": operator.ne,
                "<": operator.lt,
                "<=": operator.le,
                ">": operator.gt,
                ">=": operator.ge,
            }[op](left, right)
        if kind == "call":
            name, args = node.get("callee"), node.get("args")
            need(type(args) is list)
            signatures = {
                "core.collection.map.new.v2": (["usize"], MAP),
                "core.collection.map.set.v2": ([MAP, "i64", "i64"], MAP),
                "core.collection.map.len.v2": ([MAP], "usize"),
                "core.collection.map.has.v2": ([MAP, "i64"], "bool"),
                "core.collection.map.get_or.v2": ([MAP, "i64", "i64"], "i64"),
                "core.collection.map.key_at.v2": ([MAP, "usize"], "i64"),
                "core.collection.map.value_at.v2": ([MAP, "usize"], "i64"),
                "core.map.new": (["usize"], TEXT_MAP),
                "core.map.set": ([TEXT_MAP, "string", "i64"], TEXT_MAP),
                "core.map.len": ([TEXT_MAP], "usize"),
                "core.map.has": ([TEXT_MAP, "string"], "bool"),
                "core.map.get_or": ([TEXT_MAP, "string", "i64"], "i64"),
                "core.map.key_at": ([TEXT_MAP, "usize"], "string"),
                "core.map.value_at": ([TEXT_MAP, "usize"], "i64"),
            }
            need(signatures.get(name) == ([a.get("type_id") for a in args], ty))
            values = [sub(arg) for arg in args]
            textual = name.startswith("core.map.")
            if name in ("core.collection.map.new.v2", "core.map.new"):
                capacity = z3.simplify(integer(values[0]))
                need(z3.is_int_value(capacity))
                number = capacity.as_long()
                need(0 <= number <= (1048576 if textual else 65536))
                return Table([], number, text=textual)
            source = table(values[0])
            need(source.text == textual)
            if name in ("core.collection.map.len.v2", "core.map.len"):
                return length(source)
            indexed = name in (
                "core.collection.map.key_at.v2",
                "core.collection.map.value_at.v2",
                "core.map.key_at",
                "core.map.value_at",
            )
            key = integer(values[1]) if indexed or not textual else string(values[1])
            if indexed:
                # The index is the number of present, strictly smaller keys.
                # Ignore inactive insertion slots left by replacements.
                need(len(source.pairs) <= 8)
                safe(guard, z3.And(key >= 0, key < length(source)))
                entries = list(zip(source.pairs, source.flags(), strict=True))
                is_key = name in ("core.collection.map.key_at.v2", "core.map.key_at")
                item = record_utf8.encode("") if textual and is_key else z3.IntVal(0)
                for (candidate, value), present in entries:
                    rank = z3.Sum(
                        *[
                            z3.If(z3.And(active, other < candidate), 1, 0)
                            for (other, _), active in entries
                        ]
                    )
                    selected = candidate if is_key else value
                    item = z3.If(z3.And(present, key == rank), selected, item)
                return item
            if name in ("core.collection.map.has.v2", "core.map.has"):
                return has(source, key)
            if name in ("core.collection.map.get_or.v2", "core.map.get_or"):
                return lookup(source, key, integer(values[2]))
            need(source.capacity is not None and len(source.pairs) < MAX_PAIRS)
            value = integer(values[2])
            found = has(source, key)
            safe(guard, z3.Or(found, length(source) < source.capacity))
            pairs = [
                (old, z3.If(z3.And(flag, old == key), value, item))
                for (old, item), flag in zip(source.pairs, source.flags(), strict=True)
            ]
            return Table(
                pairs + [(key, value)],
                source.capacity,
                tuple(source.flags()) + (z3.Not(found),),
                text=textual,
            )
        need(False)

    try:
        return lower(expr, env, path, 0)
    except (
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ) as error:
        raise ValueError("unsupported map expression") from error
