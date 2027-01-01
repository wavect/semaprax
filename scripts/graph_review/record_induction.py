"""Induction for pure functions over decreasing Copy record fields."""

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


def groups(nodes, targets, pairs):
    """Authenticate explicit field selections and complete recursive groups."""
    if not pairs:
        return {}
    roots = {n["id"]: n for n in targets}
    ranks = {}
    for key, field in pairs:
        require(key in roots and field in nodes, "unknown record rank identity")
        selected = ranks.setdefault(key, [])
        require(
            field not in selected and len(selected) < 8,
            "duplicate or excessive record rank",
        )
        selected.append(field)

    reachable = {}
    for key, fields in ranks.items():
        node = roots[key]
        inputs = records.proof_input(nodes, node)
        sites = list(calls(node["body"]))
        check_member(node, inputs, sites, ranks)
        for field in fields:
            decl = nodes[field]
            require(
                field in inputs.row["fields"]
                and decl["type_id"] == "i64"
                and decl["persistent"]
                and decl["identity_origin"] == "explicit",
                "expected an explicit signed rank field on this parameter",
            )
        edges = {site["callee"] for site in sites}
        require(edges and edges <= ranks.keys(), "missing record rank for callee")
        reachable[key] = edges

    # Only calls internal to one strongly connected component can use
    # these hypotheses. Independently selected cycles need not share arity.
    for via in sorted(ranks):
        for edges in reachable.values():
            if via in edges:
                edges.update(reachable[via])
    result = {}
    for key, edges in reachable.items():
        require(
            key in edges and all(reachable[other] == edges for other in edges),
            "record ranks require a closed recursive group",
        )
        require(
            all(len(ranks[other]) == len(ranks[key]) for other in edges),
            "record rank arity mismatch",
        )
        result[key] = {other: ranks[other] for other in sorted(edges)}
    return result


def discharge(rows, selected):
    # A local step is conditional on every member of its group. Never
    # publish a proof about a peer of an incomplete or refuted step.
    failed = {r["id"] for r in rows if r["status"] != "proved"}
    for row in rows:
        blocked = sorted(failed.intersection(selected.get(row["id"], ())))
        if blocked and row["status"] == "proved":
            row.update(
                status="incomplete",
                proved=0,
                reason="unproved_recursive_group",
                blocked_by=blocked,
            )


def smaller(after, before):
    less = z3.BoolVal(False)
    for a, b in reversed(list(zip(after, before, strict=True))):
        less = z3.Or(a < b, z3.And(a == b, less))
    return z3.And(less, *[x >= 0 for x in after])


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
        if records.record_results.admitted(ty):
            raise Incomplete("unsupported_replay_result")
        if z3.is_false(z3.simplify(condition)):
            if ty in records.tuple_float.KINDS:
                return records.constant(ty, records.tuple_float.zero(ty))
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
        fields[key] = records.Term(ty, records.constant(ty, value))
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
    def __init__(self, nodes, node, inputs, ranks, row):
        super().__init__(nodes, node)
        self.node = node
        self.inputs = inputs
        self.ranks = ranks
        self.rank = [inputs.term.value[field].value for field in ranks[node["id"]]]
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

    def lower(self, site, env):
        if site["kind"] != "call":
            return super().lower(site, env)
        callee, args = site["callee"], site["args"]
        require(
            self.phase == "body" and callee in self.ranks and len(args) == 1,
            "unsupported recursive call",
        )
        target = self.nodes[callee]
        arg = self.expr(args[0], env)
        self.safe()
        local = {}
        records.bind(local, target["params"][0], arg)
        # Caller expressions and the callee's preconditions must already
        # be safe before any facts about the recursive result are known.
        self.stack += (callee,)
        for pre in target["requires_graph"]:
            self.evaluate(pre, local, "requires")
            self.safe()
        self.stack = self.stack[:-1]
        after = [arg.value[field].value for field in self.ranks[callee]]
        if self.query([self.path, z3.Not(smaller(after, self.rank))]) is not None:
            raise Incomplete("rank_not_decreasing")
        info = self.row["induction"]
        info["edges"] += 1
        if "checked_edges" in info:
            info["checked_edges"].append(
                dict(site=site["id"], callee=callee, fields=self.ranks[callee])
            )
        ty = target["return_type_id"]
        key = "recursive_result_" + str(self.row["induction"]["edges"])
        answer = z3.Bool(key) if ty == "bool" else z3.Int(key)
        result = records.Term(ty, answer)
        records.bind(local, target["result"], result)
        if ty == "i64":
            self.domain.append(
                z3.Implies(
                    self.path, z3.And(answer >= records.LO, answer <= records.HI)
                )
            )
        # The induction hypothesis covers both definedness and truth.
        # Its contract events never become concrete witness evidence.
        hypothesis = records.Lower(self.nodes, target)
        for post in target["ensures_graph"]:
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
        if self.query([z3.Or(*[v < 0 for v in self.rank])]) is not None:
            raise Incomplete("negative_rank")
        result = self.evaluate(node["body"], env, "body")
        self.safe()
        records.bind(env, node["result"], result)
        for post in node["ensures_graph"]:
            self.evaluate(post, env, "ensures")
            self.safe()
            self.row["proved"] += 1


def check_member(node, inputs, sites, members):
    require(
        isinstance(inputs, records.Input)
        and node["return_type_id"] in records.SCALARS
        and node["params"][0]["ownership_mode"] == "value"
        and all(
            t in records.SCALARS and not optional for _, t, optional in inputs.fields
        )
        and 1 <= len(sites) <= 8
        and set(node["calls"]) == {site["callee"] for site in sites}
        and len({site["id"] for site in sites}) == len(sites)
        and all(site["kind"] == "call" and site["callee"] in members for site in sites)
        and not list(calls([node["requires_graph"], node["ensures_graph"]])),
        "unsupported recursive record profile",
    )


def prove(compiler, binary, data, nodes, node, inputs, sites, group=None):
    key = node["id"]
    if not group:
        check_member(node, inputs, sites, {key})
    field = next(
        (f for f in inputs.row["fields"] if nodes[f]["type_id"] == "i64"), None
    )
    require(field is not None, "unsupported recursive record rank")
    ranks = group or {key: [field]}
    info = dict(edges=0, runtime_limits_proved=False)
    if group:
        info.update(fields=ranks[key], group=list(group), checked_edges=[])
    else:
        info["field"] = field
    row = dict(
        id=key,
        status="incomplete",
        proved=0,
        clauses=len(node["ensures_graph"]),
        arithmetic_checks=0,
        expanded=[],
        induction=info,
    )
    try:
        try:
            Induction(nodes, node, inputs, ranks, row).check()
            require(row["induction"]["edges"] == len(sites), "recursive site coverage")
            return dict(row, status="proved")
        except Candidate as candidate:
            values = candidate.args[0]
            failure = reproduce(node, nodes, inputs, values)
            if failure is None:
                return dict(row, reason="insufficient_induction_hypothesis")
            argument = inputs.literal(values)
            evidence = record_replay.replay(
                compiler,
                binary,
                data,
                node,
                argument,
                dependencies=[nodes[other] for other in ranks if other != key],
                **failure,
            )
            return dict(
                row, status="refuted", witness=dict(argument=argument, replay=evidence)
            )
    except Incomplete as error:
        return dict(row, reason=str(error))
