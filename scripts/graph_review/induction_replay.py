"""Replay recursive witnesses only after bounded independent execution fails."""

import json
from pathlib import Path
import tempfile

import body_replay
import call_eval
import call_inventory
import call_replay
import regression
import review

require = regression.require
MAX_STEPS = 10000
MAX_DEPTH = 32
MAX_EVENTS = 512


class Limit(Exception):
    pass


class Events(list):
    def append(self, value):
        if (
            len(self) >= MAX_EVENTS
            or len(value["function"].encode()) > 512
            or len(value["clause"].encode()) > 512
            or sum(
                len(e["function"].encode()) + len(e["clause"].encode()) + 200
                for e in self
            )
            + len(value["function"].encode())
            + len(value["clause"].encode())
            + 200
            > 60000
        ):
            raise Limit()
        super().append(value)


class Evaluator(call_eval.Evaluator):
    def __init__(self, nodes):
        super().__init__(nodes)
        self.events = Events()

    def tick(self):
        self.steps += 1
        if self.steps > MAX_STEPS:
            raise Limit()

    def call(self, key, args):
        self.tick()
        if len(self.stack) >= MAX_DEPTH:
            raise Limit()
        require(key in self.nodes, "unknown function")
        node = self.nodes[key]
        require(
            node.get("kind") == "function"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and len(node["params"]) == len(args) <= 4,
            "invalid function",
        )
        self.stack.append(key)
        old = self.phase, self.index
        try:
            env = {}
            for binding, value in zip(node["params"], args):
                self.bind(env, binding, value)
            for phase in ("requires", "body", "ensures"):
                self.phase = phase
                if phase == "body":
                    self.index = 0
                    result = self.expr(node["body"], env, node["return_type_id"])
                    binding = node["result"]
                    require(
                        binding["id"] == node["result_id"]
                        and binding["type_id"] == node["return_type_id"],
                        "invalid result",
                    )
                    self.bind(env, binding, result)
                    continue
                clauses = node[phase + "_graph"]
                require(type(clauses) is list and len(clauses) <= 32, "invalid clauses")
                for index, clause in enumerate(clauses):
                    self.index = index
                    require(
                        type(clause.get("id")) is str and bool(clause["id"]),
                        "invalid clause",
                    )
                    try:
                        value = self.expr(clause, env, "bool")
                    except call_eval.Fault:
                        self.events.append(
                            dict(
                                function=key,
                                clause=clause["id"],
                                phase=phase,
                                outcome="aborted",
                            )
                        )
                        raise
                    self.events.append(
                        dict(
                            function=key,
                            clause=clause["id"],
                            phase=phase,
                            outcome="passed" if value else "failed",
                        )
                    )
                    if not value:
                        self.fault("contract", 1 if phase == "requires" else 2)
            return result
        finally:
            self.stack.pop()
            self.phase, self.index = old


class BitwiseEvaluator(call_eval.BitwiseEvaluator, Evaluator):
    """Use independent bitwise evaluation with induction's execution bounds."""


def concrete(nodes, root, args, *, allow_bitwise=False):
    require(type(allow_bitwise) is bool, "invalid bitwise profile")
    # caller checks spelling and scalar ranges before parsing.
    body_replay.caller(b"", nodes[root], args)
    values = [
        arg == "true" if p["type_id"] == "bool" else int(arg)
        for p, arg in zip(nodes[root]["params"], args)
    ]
    worker = BitwiseEvaluator(nodes) if allow_bitwise else Evaluator(nodes)
    try:
        worker.call(root, values)
        return None
    except (Limit, RecursionError):
        return None
    except call_eval.Fault as fault:
        return dict(
            events=worker.events,
            outcome=dict(kind="failed", status=fault.status),
            failure=fault.failure,
        )


def replay(
    compiler, source, info, nodes, root, args, *, variants=False, allow_bitwise=False
):
    require(
        type(allow_bitwise) is bool and not (variants and allow_bitwise),
        "invalid bitwise profile",
    )
    require(
        info["schema"]
        in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v16"),
        "unsupported schema",
    )
    expected = concrete(nodes, root, args, allow_bitwise=allow_bitwise)
    if expected is None:
        return None
    failure = expected["failure"]
    require(
        not (
            len(failure["stack"]) == 1
            and failure["phase"] == "requires"
            and expected["outcome"]["status"]["domain_id"] == "semaprax.contract.v1"
        ),
        "false root precondition",
    )
    clause = (
        None
        if failure["phase"] == "body"
        else nodes[failure["function"]][failure["phase"] + "_graph"][failure["index"]][
            "id"
        ]
    )
    wrapped, selector = body_replay.caller(source, nodes[root], args)
    with tempfile.TemporaryDirectory(prefix="induction-witness-") as directory:
        work = Path(directory)
        probe = work / "probe.spx"
        probe.write_bytes(source)
        first = regression.evaluate(
            compiler, work, source, {"revision": info["revision"]}, nodes[root], args
        )
        require(
            review.encode(first["outcome"]) == review.encode(expected["outcome"]),
            "interpreter outcome mismatch",
        )
        wire_graph, binary = review.compile_snapshot(compiler, wrapped)
        require(binary == info["compiler"], "compiler changed")
        graph = review.decode(wire_graph)
        scalar_matches = info["schema"] == "semaprax.graph.v16" and not variants
        if scalar_matches:
            require(
                graph.get("schema") == "semaprax.graph.v16",
                "invalid scalar match profile",
            )
        wrapped_nodes, _ = call_inventory.inventory(
            graph,
            variants=variants,
            allow_bitwise=allow_bitwise,
            scalar_matches=scalar_matches,
        )
        require(
            selector in wrapped_nodes
            and all(
                key in wrapped_nodes
                and review.encode(wrapped_nodes[key]) == review.encode(value)
                for key, value in nodes.items()
            ),
            "wrapper changed original functions",
        )
        pending, calls = [wrapped_nodes[selector]["body"]], []
        while pending:
            part = pending.pop()
            if type(part) is dict:
                if part.get("kind") == "call":
                    calls.append(part.get("callee"))
                pending.extend(part.values())
            elif type(part) is list:
                pending.extend(part)
        require(calls == [root], "wrapper does not call root")
        probe.write_bytes(wrapped)
        code, wire = regression.run(
            work,
            [
                compiler,
                "interpret",
                "probe.spx",
                "--function",
                selector,
                "--contract-trace",
            ],
        )
        require(code == 1 and probe.read_bytes() == wrapped, "trace refused or changed")
        call_replay.check_trace(
            json.loads(wire), wrapped, graph["revision"], selector, expected
        )
        return dict(
            mode="interpreter_trace",
            failure=failure,
            status=expected["outcome"]["status"],
            clause=clause,
            events=review.digest(review.encode(expected["events"])),
            outcome=review.digest(review.encode(expected["outcome"])),
            interpreter=first["interpreter"],
            trace=review.digest(wire),
            wrapper=review.digest(wrapped),
        )
