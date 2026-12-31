"""Induction for pure functions that call themselves on a smaller Copy record."""

import z3

import record_contracts as records
import record_replay
from regression import require


def calls(tree):
    pending = [tree]
    while pending:
        item = pending.pop()
        if type(item) is list:
            pending.extend(item)
        elif type(item) is dict:
            if item.get("kind") in ("call", "call_instance"):
                yield item
            pending.extend(item.values())


class Incomplete(Exception):
    pass


class Candidate(Exception):
    pass


class Reproduced(Exception):
    pass


class Concrete(records.Lower):
    """Expand only the executed branches of a small concrete witness."""

    def expr(self, node, env):
        if self.remaining <= 0 or len(self.events) >= 64:
            raise Incomplete("recursive_replay_limit")
        return super().expr(node, env)

    def branch(self, condition, node, env, ty):
        if z3.is_false(z3.simplify(condition)):
            return z3.BoolVal(False) if ty == "bool" else z3.IntVal(0)
        if not z3.is_true(z3.simplify(condition)):
            raise Incomplete("unresolved_replay_branch")
        return super().branch(condition, node, env, ty)

    def fail_if(self, condition, overflow=None):
        value = z3.simplify(condition)
        if z3.is_true(value):
            super().fail_if(condition, overflow)
            raise Reproduced(self.faults[-1][1].trace(z3.Model()))
        if not z3.is_false(value):
            raise Incomplete("unresolved_replay_fault")

    def call(self, callee, args, env):
        if len(self.stack) >= 12:
            raise Incomplete("recursive_replay_limit")
        return self.expand_call(callee, args, env)


def reproduce(node, nodes, inputs, values):
    fields = {}
    for key, value in zip(inputs.row["fields"], values, strict=True):
        ty = nodes[key]["type_id"]
        literal = z3.BoolVal(value == "true") if ty == "bool" else z3.IntVal(value)
        fields[key] = records.Term(ty, literal)
    lower = Concrete(nodes, node)
    env = {node["params"][0]["id"]: records.Term(inputs.term.kind, fields)}
    try:
        for guard in node["requires_graph"]:
            if not z3.is_true(
                z3.simplify(lower.evaluate(guard, env, "requires").value)
            ):
                return None
        result = lower.evaluate(node["body"], env, "body")
        records.bind(env, node["result"], result)
        for clause in node["ensures_graph"]:
            lower.evaluate(clause, env, "ensures")
    except Reproduced as fault:
        return fault.args[0]
    return None


class Induction(records.Lower):
    def __init__(self, nodes, node, inputs, field, row):
        super().__init__(nodes, node)
        self.node = node
        self.inputs = inputs
        self.field = field
        self.rank = inputs.term.value[field].value
        self.domain = list(inputs.constraints)
        self.row = row

    def query(self, extra=(), faults=()):
        state, values, _ = records.solve(
            [*self.domain, *extra], self.inputs.symbols, faults
        )
        if state == "unknown":
            raise Incomplete("solver_unknown")
        return values

    def safe(self):
        if not self.faults:
            return
        if any(fault.overflow is not None for _, fault in self.faults):
            self.row["arithmetic_checks"] += 1
        values = self.query(faults=self.faults)
        if values is not None:
            raise Candidate(values)
        self.faults = []

    def call(self, callee, args, env):
        require(
            self.phase == "body" and callee == self.node["id"] and len(args) == 1,
            "unsupported recursive call",
        )
        arg = self.expr(args[0], env)
        self.safe()
        local = {}
        records.bind(local, self.node["params"][0], arg)
        # Caller expressions and the callee's preconditions must already
        # be safe before any facts about the recursive result are known.
        self.stack += (callee,)
        for pre in self.node["requires_graph"]:
            self.evaluate(pre, local, "requires")
            self.safe()
        self.stack = self.stack[:-1]
        after = arg.value[self.field].value
        if self.query([self.path, z3.Or(after < 0, after >= self.rank)]) is not None:
            raise Incomplete("rank_not_decreasing")
        self.row["induction"]["edges"] += 1
        ty = self.node["return_type_id"]
        key = "recursive_result_" + str(self.row["induction"]["edges"])
        answer = z3.Bool(key) if ty == "bool" else z3.Int(key)
        result = records.Term(ty, answer)
        records.bind(local, self.node["result"], result)
        if ty == "i64":
            self.domain.append(
                z3.Implies(
                    self.path, z3.And(answer >= records.LO, answer <= records.HI)
                )
            )
        # The induction hypothesis covers both definedness and truth.
        # Its contract events never become concrete witness evidence.
        hypothesis = records.Lower(self.nodes, self.node)
        for post in self.node["ensures_graph"]:
            _, faults = hypothesis.segment(post, local, "ensures")
            self.domain.extend(
                z3.Implies(self.path, z3.Not(cond)) for cond, _ in faults
            )
        return result

    def check(self):
        node = self.node
        env = {node["params"][0]["id"]: self.inputs.term}
        for guard in node["requires_graph"]:
            term = self.evaluate(guard, env, "requires")
            self.safe()
            self.domain.append(term.value)
        if self.query() is None:
            raise Incomplete("empty_domain")
        if self.query([self.rank < 0]) is not None:
            raise Incomplete("negative_rank")
        result = self.evaluate(node["body"], env, "body")
        self.safe()
        records.bind(env, node["result"], result)
        for post in node["ensures_graph"]:
            self.evaluate(post, env, "ensures")
            self.safe()
            self.row["proved"] += 1


def prove(compiler, binary, data, nodes, node, inputs, sites):
    require(
        isinstance(inputs, records.Input)
        and node["params"][0]["ownership_mode"] == "value"
        and all(
            t in records.SCALARS and not optional for _, t, optional in inputs.fields
        )
        and 1 <= len(sites) <= 8
        and set(node["calls"]) == {node["id"]}
        and len({site["id"] for site in sites}) == len(sites)
        and all(
            site["kind"] == "call" and site["callee"] == node["id"] for site in sites
        )
        and not list(calls([node["requires_graph"], node["ensures_graph"]])),
        "unsupported recursive record profile",
    )
    field = next(
        (f for f in inputs.row["fields"] if nodes[f]["type_id"] == "i64"), None
    )
    require(field is not None, "unsupported recursive record rank")
    row = dict(
        id=node["id"],
        status="incomplete",
        proved=0,
        clauses=len(node["ensures_graph"]),
        arithmetic_checks=0,
        expanded=[],
        induction=dict(field=field, edges=0, runtime_limits_proved=False),
    )
    try:
        try:
            Induction(nodes, node, inputs, field, row).check()
            require(row["induction"]["edges"] == len(sites), "recursive site coverage")
            return dict(row, status="proved")
        except Candidate as candidate:
            values = candidate.args[0]
            failure = reproduce(node, nodes, inputs, values)
            if failure is None:
                return dict(row, reason="insufficient_induction_hypothesis")
            argument = inputs.literal(values)
            evidence = record_replay.replay(
                compiler, binary, data, node, argument, dependencies=[], **failure
            )
            return dict(
                row, status="refuted", witness=dict(argument=argument, replay=evidence)
            )
    except Incomplete as error:
        return dict(row, reason=str(error))
