"""Bounded concrete execution of admitted countdown folds, without summaries."""

import call_eval


class ReplayLimit(ValueError):
    """Concrete replay exhausted its shared expression and call budget."""


class Evaluator(call_eval.BitwiseEvaluator):
    def __init__(self, nodes, summaries):
        if type(nodes) is not dict or type(summaries) is not dict:
            raise ValueError("invalid fold replay inputs")
        super().__init__(nodes)
        self.summaries = summaries

    def tick(self):
        self.steps += 1
        if self.steps > 10000:
            raise ReplayLimit("execution limit")

    def expr(self, e, env, expected, depth=0):
        if not (
            self.stack
            and self.phase == "body"
            and self.stack[-1] in self.summaries
            and e is self.nodes[self.stack[-1]]["body"]
        ):
            return super().expr(e, env, expected, depth)
        self.tick()
        if (
            depth > 80
            or type(e) is not dict
            or e.get("kind") != "block"
            or e.get("type_id") != expected
            or e.get("ownership_mode") != "value"
            or type(e.get("statements")) is not list
            or len(e["statements"]) != 3
        ):
            raise ValueError("invalid fold body")
        scope = dict(env)
        first, second, loop = e["statements"]
        for stmt in (first, second):
            if (
                type(stmt) is not dict
                or stmt.get("kind") != "let"
                or stmt.get("mutable") is not True
                or type(stmt.get("binding")) is not dict
            ):
                raise ValueError("invalid fold binding")
            binding = stmt["binding"]
            value = super().expr(stmt["value"], scope, binding["type_id"], depth + 1)
            self.bind(scope, binding, value)
        if type(loop) is not dict or loop.get("kind") != "while":
            raise ValueError("invalid fold loop")
        body = loop["body"]
        if (
            type(body) is not dict
            or body.get("kind") != "block"
            or body.get("type_id") != "i64"
            or body.get("ownership_mode") != "value"
            or type(body.get("statements")) is not list
            or len(body["statements"]) != 2
        ):
            raise ValueError("invalid fold loop body")
        while super().expr(loop["condition"], scope, "bool", depth + 1):
            self.tick()  # The loop body is a separately evaluated block expression.
            if depth + 1 > 80:
                raise ValueError("invalid expression")
            local = dict(scope)
            for stmt in body["statements"]:
                if (
                    type(stmt) is not dict
                    or stmt.get("kind") != "assign"
                    or type(stmt.get("target")) is not dict
                ):
                    raise ValueError("invalid fold assignment")
                target = stmt["target"]
                identity, ty = target["id"], target["type_id"]
                if (
                    identity not in local
                    or local[identity][0] != ty
                    or target.get("ownership_mode") != "value"
                ):
                    raise ValueError("invalid fold assignment target")
                value = super().expr(stmt["value"], local, ty, depth + 2)
                if not self.typed(value, ty):
                    raise ValueError("invalid fold assignment value")
                local[identity] = (ty, value)
                scope[identity] = (ty, value)
            super().expr(body["tail"], local, "i64", depth + 2)
        return super().expr(e["tail"], scope, expected, depth + 1)
