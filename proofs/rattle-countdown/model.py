"""Compiler-validated countdown shape, symbolic obligations, and fuel mirror.

Everything here consumes the compiler's own Graph JSON (resolved HIR); no
SEMAPRAX source text is parsed. A construct outside the closed profile is
refused with the graph node identity that caused it.
"""
from __future__ import annotations

import re
from dataclasses import dataclass

I64_MIN = -(1 << 63)
I64_MAX = (1 << 63) - 1
MAX_DOMAIN = 1_000_000
MAX_PATHS = 256
EXPLORE_PREFIX = 64
EXPLORE_ITERATIONS = 10_000
EXPLORE_STEPS = 300_000

# The interpreter's actual charging, restated as data so that its digest pins
# every report derived from it. A change here is cost-model drift.
COST_MODEL = {
    "id": "semaprax.interpreter.fuel.scalar-countdown.v1",
    "expression_node": 1,
    "while_condition_check": 1,
    "requires_clause": 1,
    "let_or_assign_statement": 0,
    "lazy_right_operand": "charged_only_when_evaluated",
    "if_arm": "selected_arm_only",
    "semantic_work_unit": "separate_unlimited_meter_not_fuel",
    "exhaustion": "charge_precedes_node_and_refuses_when_steps_equal_budget",
    "derived_from": [
        "src/interpreter.rs Evaluator::charge, Evaluator::evaluate",
        "src/interpreter/string_conditions.rs Evaluator::evaluate_while",
        "src/interpreter/call_frame.rs Evaluator::call_frame_inner",
        "src/interpreter/evaluate_control.rs binary, if, call, block",
    ],
}
NODE = COST_MODEL["expression_node"]
CHECK = COST_MODEL["while_condition_check"]
CLAUSE = COST_MODEL["requires_clause"]

ARITH = {"+": "add", "-": "sub", "*": "mul", "/": "div", "%": "rem"}
COMPARE = {"<": "lt", "<=": "le", ">": "gt", ">=": "ge", "==": "eq", "!=": "ne"}
LAZY = ("&&", "||")
MIRRORED = {"<": ">", "<=": ">=", ">": "<", ">=": "<=", "==": "=="}
TRUE, FALSE = ("true",), ("false",)
_LITERAL = re.compile(r"-?(0|[1-9][0-9]*)\Z")
_NAME = re.compile(r"[a-z][a-z0-9_]*\Z")


class Unsupported(Exception):
    """The compiler-checked program lies outside the closed profile."""

    def __init__(self, reason: str, node: object = None) -> None:
        super().__init__(f"{reason} at {node}")
        self.reason, self.node = reason, node


class ProfileError(Exception):
    """The proof profile document itself is malformed."""

    def __init__(self, code: str, detail: str = "") -> None:
        super().__init__(f"{code}: {detail}")
        self.code, self.detail = code, detail


def _need(condition: bool, reason: str, node: object = None) -> None:
    if not condition:
        raise Unsupported(reason, node)


def _literal(e: object) -> int | None:
    if isinstance(e, dict) and e.get("kind") == "int":
        value = e.get("value")
        if isinstance(value, str) and _LITERAL.match(value):
            return int(value)
    return None


def _root(e: object) -> str | None:
    if isinstance(e, dict) and e.get("kind") == "place":
        place = e.get("place")
        if isinstance(place, dict) and place.get("projections") == []:
            root = place.get("root")
            return root if isinstance(root, str) else None
    return None


# --------------------------------------------------------------------------
# Shape admission over Graph JSON


def check_pure(e: object, roots: set[str]) -> None:
    """Admit only the closed call-free Copy-scalar expression fragment."""
    _need(isinstance(e, dict), "malformed_expression")
    kind, node = e.get("kind"), e.get("id")
    _need(e.get("type_id") in ("i64", "bool"), f"non_scalar_type:{e.get('type_id')}", node)
    if kind == "int":
        _need(_literal(e) is not None, "malformed_int_literal", node)
    elif kind == "bool":
        _need(isinstance(e.get("value"), bool), "malformed_bool_literal", node)
    elif kind == "place":
        _need(_root(e) in roots, "place_outside_loop_state", node)
    elif kind == "unary":
        _need(e.get("op") in ("-", "!"), f"operator:{e.get('op')}", node)
        check_pure(e.get("value"), roots)
    elif kind == "binary":
        op = e.get("op")
        _need(op in ARITH or op in COMPARE or op in LAZY, f"operator:{op}", node)
        check_pure(e.get("left"), roots)
        check_pure(e.get("right"), roots)
        if op in ("/", "%"):
            divisor = _literal(e.get("right"))
            _need(divisor is not None, "division_by_nonliteral", node)
            _need(divisor != 0, "division_by_literal_zero", node)
    elif kind == "if":
        for child in ("condition", "then", "else"):
            check_pure(e.get(child), roots)
    elif kind == "block":
        _need(e.get("statements") == [], "statement_inside_nested_block", node)
        check_pure(e.get("tail"), roots)
    else:
        raise Unsupported(f"expression_kind:{kind}", node)


def _bound(clause: dict, param_id: str) -> tuple[int | None, int | None]:
    node = clause.get("id")
    _need(clause.get("kind") == "binary" and clause.get("op") in MIRRORED, "requires_shape", node)
    op, left, right = clause["op"], clause.get("left"), clause.get("right")
    if _root(left) == param_id and _literal(right) is not None:
        k = _literal(right)
    elif _root(right) == param_id and _literal(left) is not None:
        k, op = _literal(left), MIRRORED[op]
    else:
        raise Unsupported("requires_shape", node)
    return {">=": (k, None), ">": (k + 1, None), "<=": (None, k),
            "<": (None, k - 1), "==": (k, k)}[op]


def _let(stmt: dict, name: str) -> str:
    _need(stmt.get("kind") == "let" and stmt.get("mutable") is True, f"let_shape:{name}")
    binding = stmt.get("binding") or {}
    _need(binding.get("name") == name and binding.get("type_id") == "i64"
          and binding.get("ownership_mode") == "value", f"binding_shape:{name}", binding.get("id"))
    return binding["id"]


@dataclass(frozen=True)
class Shape:
    schema: str
    revision: str
    functions: dict
    target: dict
    main: dict
    param_id: str
    param: str
    counter_id: str
    counter: str
    acc_id: str
    acc: str
    acc_init: int
    lo: int
    hi: int
    loop: dict
    main_arg: int


def extract_shape(graph: object, function: str, counter: str, acc: str) -> Shape:
    _need(isinstance(graph, dict) and isinstance(graph.get("nodes"), list)
          and isinstance(graph.get("revision"), str) and isinstance(graph.get("schema"), str),
          "malformed_graph")
    functions: dict[str, dict] = {}
    for n in graph["nodes"]:
        if isinstance(n, dict) and n.get("kind") in ("function", "function_template",
                                                     "function_instance", "import"):
            _need(n["kind"] == "function", f"declaration_kind:{n['kind']}", n.get("id"))
            _need(n.get("id") not in functions, "duplicate_declaration", n.get("id"))
            functions[n["id"]] = n
    target = functions.get(function)
    _need(target is not None, "target_function_missing", function)
    tid = target["id"]
    _need(target.get("persistent") is True, "target_identity_not_persistent", tid)
    _need(target.get("effects") == [], "target_declares_effects", tid)
    _need(target.get("calls") == [], "target_not_call_free", tid)
    _need(target.get("ensures_graph") == [], "ensures_outside_profile", tid)
    _need(target.get("return_type_id") == "i64", "result_type", tid)
    params = target.get("params")
    _need(isinstance(params, list) and len(params) == 1, "parameter_count", tid)
    param = params[0]
    _need(param.get("type_id") == "i64" and param.get("ownership_mode") == "value",
          "parameter_type", param.get("id"))
    _need(len({param.get("name"), counter, acc}) == 3, "names_not_distinct", tid)
    lo = hi = None
    for clause in target.get("requires_graph") or []:
        a, b = _bound(clause, param["id"])
        lo = a if a is not None and (lo is None or a > lo) else lo
        hi = b if b is not None and (hi is None or b < hi) else hi
    _need(lo is not None and hi is not None, "counter_domain_unbounded", tid)
    _need(lo >= 0, "counter_domain_negative", tid)
    _need(hi >= lo, "counter_domain_empty", tid)
    _need(hi - lo + 1 <= MAX_DOMAIN, "counter_domain_too_large", tid)

    body = target.get("body") or {}
    statements = body.get("statements")
    _need(body.get("kind") == "block" and isinstance(statements, list) and len(statements) == 3,
          "body_shape", body.get("id"))
    counter_id = _let(statements[0], counter)
    _need(_root(statements[0].get("value")) == param["id"], "counter_initializer", counter_id)
    acc_id = _let(statements[1], acc)
    acc_init = _literal(statements[1].get("value"))
    _need(acc_init is not None, "accumulator_initializer", acc_id)
    loop = statements[2]
    _need(loop.get("kind") == "while", f"statement_kind:{loop.get('kind')}", body.get("id"))
    _need(set(loop) == {"kind", "condition", "body"}, "while_carries_lexical_control", body.get("id"))
    cond = loop["condition"]
    _need(cond.get("kind") == "binary" and cond.get("op") == ">" and cond.get("type_id") == "bool"
          and _root(cond.get("left")) == counter_id and _literal(cond.get("right")) == 0,
          "loop_condition_shape", cond.get("id"))
    loop_body = loop["body"]
    _need(loop_body.get("kind") == "block" and isinstance(loop_body.get("statements"), list),
          "loop_body_shape", loop_body.get("id"))
    roots = {param["id"], counter_id, acc_id}
    for stmt in loop_body["statements"]:
        _need(stmt.get("kind") == "assign", f"loop_statement_kind:{stmt.get('kind')}", loop_body["id"])
        _need("field" not in stmt, "field_assignment", loop_body["id"])
        _need((stmt.get("target") or {}).get("id") in (counter_id, acc_id),
              "assignment_outside_loop_state", loop_body["id"])
        check_pure(stmt.get("value"), roots)
    check_pure(loop_body.get("tail"), roots)
    _need(_root(body.get("tail")) == acc_id, "function_result_shape", (body.get("tail") or {}).get("id"))

    mains = [n for n in functions.values() if n.get("name") == "main"]
    _need(len(mains) == 1 and mains[0] is not target, "main_missing")
    main = mains[0]
    mid = main["id"]
    _need(main.get("params") == [] and main.get("requires_graph") == []
          and main.get("ensures_graph") == [] and main.get("effects") == []
          and main.get("return_type_id") == "i64", "main_shape", mid)
    mbody = main.get("body") or {}
    call = mbody.get("tail") or {}
    _need(mbody.get("kind") == "block" and mbody.get("statements") == [] and call.get("kind") == "call"
          and call.get("callee") == tid and isinstance(call.get("args"), list)
          and len(call["args"]) == 1 and _literal(call["args"][0]) is not None, "main_shape", mid)
    main_arg = _literal(call["args"][0])
    _need(lo <= main_arg <= hi, "main_argument_outside_domain", mid)
    extra = sorted(set(functions) - {tid, mid})
    _need(not extra, "module_inventory:extra_function", extra[0] if extra else None)
    return Shape(graph["schema"], graph["revision"], functions, target, main, param["id"],
                 param["name"], counter_id, counter, acc_id, acc, acc_init, lo, hi, loop, main_arg)


# --------------------------------------------------------------------------
# Profile terms (mathematical integers; no overflow)

_PROFILE_ARITH = {"+": "add", "-": "sub", "*": "mul"}


def profile_term(t: object, names: set[str], want: str) -> tuple:
    """Translate one exact JSON term, refusing anything outside the grammar."""
    if not (isinstance(t, list) and t and isinstance(t[0], str)):
        raise ProfileError("malformed_term", repr(t))
    head, args = t[0], t[1:]
    if head == "int" and len(args) == 1:
        v = args[0]
        if isinstance(v, str) and _LITERAL.match(v):
            v = int(v)
        if not (isinstance(v, int) and not isinstance(v, bool)):
            raise ProfileError("malformed_int", repr(t))
        kind, term = "int", ("int", v)
    elif head == "var" and len(args) == 1:
        if args[0] not in names:
            raise ProfileError("unknown_variable", repr(args[0]))
        kind, term = "int", ("var", args[0])
    elif head in _PROFILE_ARITH and len(args) == 2:
        kind, term = "int", (_PROFILE_ARITH[head], *(profile_term(a, names, "int") for a in args))
    elif head == "neg" and len(args) == 1:
        kind, term = "int", ("neg", profile_term(args[0], names, "int"))
    elif head in COMPARE and len(args) == 2:
        kind, term = "bool", (COMPARE[head], *(profile_term(a, names, "int") for a in args))
    elif head in ("and", "or") and len(args) >= 2:
        parts = [profile_term(a, names, "bool") for a in args]
        term = parts[0]
        for part in parts[1:]:
            term = (head, term, part)
        kind = "bool"
    elif head == "not" and len(args) == 1:
        kind, term = "bool", ("not", profile_term(args[0], names, "bool"))
    else:
        raise ProfileError("unknown_term", repr(t))
    if kind != want:
        raise ProfileError("term_type", f"expected {want}: {t!r}")
    return term


def subst(t: tuple, env: dict) -> tuple:
    if t[0] == "var":
        return env.get(t[1], t)
    if t[0] in ("int", "true", "false"):
        return t
    if t[0] == "ediv":
        return ("ediv", subst(t[1], env), t[2])
    return (t[0], *(subst(a, env) for a in t[1:]))


def eval_term(t: tuple, env: dict) -> object:
    op = t[0]
    if op == "int":
        return t[1]
    if op == "var":
        return env[t[1]]
    if op in ("true", "false"):
        return op == "true"
    if op == "ediv":
        return eval_term(t[1], env) // t[2]
    if op == "not":
        return not eval_term(t[1], env)
    if op == "neg":
        return -eval_term(t[1], env)
    if op == "and":
        return bool(eval_term(t[1], env)) and bool(eval_term(t[2], env))
    if op == "or":
        return bool(eval_term(t[1], env)) or bool(eval_term(t[2], env))
    a, b = eval_term(t[1], env), eval_term(t[2], env)
    return {"add": lambda: a + b, "sub": lambda: a - b, "mul": lambda: a * b,
            "lt": lambda: a < b, "le": lambda: a <= b, "gt": lambda: a > b,
            "ge": lambda: a >= b, "eq": lambda: a == b, "ne": lambda: a != b}[op]()


# --------------------------------------------------------------------------
# Symbolic execution of one loop iteration, path by path


class Path:
    __slots__ = ("conds", "state", "safety", "branches")

    def __init__(self, conds: tuple, state: dict, safety: tuple, branches: tuple) -> None:
        self.conds, self.state, self.safety, self.branches = conds, state, safety, branches

    def cond(self, c: tuple, branch: str) -> "Path":
        return Path(self.conds + (c,), self.state, self.safety, self.branches + (branch,))

    def require(self, label: str, term: tuple) -> "Path":
        # Failure exits immediately, so later code may assume earlier safety.
        return Path(self.conds + (term,), self.state, self.safety + ((label, self.conds, term),),
                    self.branches)

    def assign(self, key: str, term: tuple) -> "Path":
        return Path(self.conds, {**self.state, key: term}, self.safety, self.branches)


def _cap(out: list, node: object) -> list:
    _need(len(out) <= MAX_PATHS, "path_explosion", node)
    return out


def _in_range(t: tuple) -> tuple:
    return ("and", ("le", ("int", I64_MIN), t), ("le", t, ("int", I64_MAX)))


def sym(e: dict, path: Path) -> list[tuple[Path, tuple]]:
    kind, node = e["kind"], e["id"]
    if kind == "int":
        return [(path, ("int", _literal(e)))]
    if kind == "bool":
        return [(path, TRUE if e["value"] else FALSE)]
    if kind == "place":
        return [(path, path.state[_root(e)])]
    if kind == "block":
        return sym(e["tail"], path)
    if kind == "unary":
        out = []
        for p, v in sym(e["value"], path):
            if e["op"] == "!":
                out.append((p, ("not", v)))
            else:
                out.append((p.require(f"{node}:neg", ("ne", v, ("int", I64_MIN))), ("neg", v)))
        return out
    if kind == "if":
        out = []
        for p, c in sym(e["condition"], path):
            out += sym(e["then"], p.cond(c, f"{node}:then"))
            out += sym(e["else"], p.cond(("not", c), f"{node}:else"))
        return _cap(out, node)
    op, out = e["op"], []
    for p, left in sym(e["left"], path):
        if op in LAZY:
            stop = ("not", left) if op == "&&" else left
            go = left if op == "&&" else ("not", left)
            out.append((p.cond(stop, f"{node}:short"), FALSE if op == "&&" else TRUE))
            out += sym(e["right"], p.cond(go, f"{node}:long"))
            continue
        for q, right in sym(e["right"], p):
            if op in COMPARE:
                out.append((q, (COMPARE[op], left, right)))
            elif op in ("+", "-", "*"):
                t = (ARITH[op], left, right)
                out.append((q.require(f"{node}:{ARITH[op]}", _in_range(t)), t))
            else:
                k = _literal(e["right"])
                if k == -1:
                    q = q.require(f"{node}:{ARITH[op]}_overflow", ("ne", left, ("int", I64_MIN)))
                m = abs(k)
                for branch, guard, quotient in (
                        ("dividend>=0", ("ge", left, ("int", 0)), ("ediv", left, m)),
                        ("dividend<0", ("lt", left, ("int", 0)),
                         ("neg", ("ediv", ("neg", left), m)))):
                    if k < 0:
                        quotient = ("neg", quotient)
                    result = quotient if op == "/" else ("sub", left, ("mul", ("int", k), quotient))
                    out.append((q.cond(guard, f"{node}:{branch}"), result))
    return _cap(out, node)


def body_paths(shape: Shape, state: dict) -> list[Path]:
    loop_body = shape.loop["body"]
    paths = [Path((), state, (), ())]
    for stmt in loop_body["statements"]:
        paths = _cap([q.assign(stmt["target"]["id"], t)
                      for p in paths for q, t in sym(stmt["value"], p)], loop_body["id"])
    return _cap([q for p in paths for q, _ in sym(loop_body["tail"], p)], loop_body["id"])


@dataclass(frozen=True)
class Goal:
    obligation: str
    name: str
    hyps: tuple
    concl: tuple
    post: tuple = ()
    branches: tuple = ()


OBLIGATIONS = ("initialization", "preservation", "arithmetic_safety",
               "rank_nonnegative_at_entry", "strict_decrease",
               "rank_nonnegative_on_back_edge", "rank_bound_at_initialization",
               "exit_condition")
# Obligations whose joint validity justifies the iteration bound.
TERMINATION = ("initialization", "preservation", "rank_nonnegative_at_entry",
               "strict_decrease", "rank_nonnegative_on_back_edge",
               "rank_bound_at_initialization")


def obligations(shape: Shape, invariant: list, rank: tuple, bound: int) -> tuple[list[Goal], int]:
    p, c, a = shape.param, shape.counter, shape.acc
    pre = {shape.param_id: ("var", p), shape.counter_id: ("var", c), shape.acc_id: ("var", a)}

    def view(state: dict) -> dict:
        return {p: state[shape.param_id], c: state[shape.counter_id], a: state[shape.acc_id]}

    base = (("ge", ("var", p), ("int", shape.lo)), ("le", ("var", p), ("int", shape.hi)))
    cond = ("gt", ("var", c), ("int", 0))
    inv = tuple(t for _, t in invariant)
    head = base + inv + (cond,)
    init = {c: ("var", p), a: ("int", shape.acc_init)}
    goals = [Goal("initialization", f"initialization/{n}", base, subst(t, init)) for n, t in invariant]
    goals.append(Goal("rank_bound_at_initialization", "rank_bound_at_initialization", base,
                      ("le", subst(rank, init), ("int", bound))))
    goals.append(Goal("rank_nonnegative_at_entry", "rank_nonnegative_at_entry", head,
                      ("ge", rank, ("int", 0))))
    paths = body_paths(shape, pre)
    for i, path in enumerate(paths):
        tag, post = f"path-{i}", view(path.state)
        info = tuple(sorted(post.items()))
        for label, conds, term in path.safety:
            goals.append(Goal("arithmetic_safety", f"arithmetic_safety/{label}/{tag}",
                              head + conds, term, info, path.branches))
        hyps = head + path.conds
        for n, t in invariant:
            goals.append(Goal("preservation", f"preservation/{n}/{tag}", hyps, subst(t, post),
                              info, path.branches))
        r_post = subst(rank, post)
        goals.append(Goal("strict_decrease", f"strict_decrease/{tag}", hyps, ("lt", r_post, rank),
                          info, path.branches))
        goals.append(Goal("rank_nonnegative_on_back_edge", f"rank_nonnegative_on_back_edge/{tag}",
                          hyps, ("ge", r_post, ("int", 0)), info, path.branches))
    goals.append(Goal("exit_condition", "exit_condition", base + inv + (("not", cond),),
                      ("eq", ("var", c), ("int", 0))))
    return goals, len(paths)


def entry_rank(shape: Shape, rank: tuple, value: int) -> int:
    return eval_term(rank, {shape.param: value, shape.counter: value, shape.acc: shape.acc_init})


def derive_rank_maximum(shape: Shape, rank: tuple) -> int:
    """Exact maximum of the entry rank over the whole admitted domain."""
    return max(0, max(entry_rank(shape, rank, v) for v in range(shape.lo, shape.hi + 1)))


# --------------------------------------------------------------------------
# Static fuel accounting


def cost(e: dict) -> tuple[int, int]:
    kind = e["kind"]
    if kind in ("int", "bool", "place"):
        return NODE, NODE
    if kind == "unary":
        lo, hi = cost(e["value"])
        return NODE + lo, NODE + hi
    if kind == "binary":
        (llo, lhi), (rlo, rhi) = cost(e["left"]), cost(e["right"])
        if e["op"] in LAZY:
            return NODE + llo, NODE + lhi + rhi
        return NODE + llo + rlo, NODE + lhi + rhi
    if kind == "if":
        (clo, chi), (tlo, thi), (elo, ehi) = cost(e["condition"]), cost(e["then"]), cost(e["else"])
        return NODE + clo + min(tlo, elo), NODE + chi + max(thi, ehi)
    if kind == "block":
        lo, hi = cost(e["tail"])
        for stmt in e["statements"]:
            slo, shi = cost(stmt["value"])
            lo, hi = lo + slo, hi + shi
        return NODE + lo, NODE + hi
    if kind == "call":
        lo = hi = NODE
        for arg in e["args"]:
            alo, ahi = cost(arg)
            lo, hi = lo + alo, hi + ahi
        return lo, hi
    raise Unsupported(f"cost_kind:{kind}", e.get("id"))


def fuel_model(shape: Shape) -> dict:
    t = shape.target
    statements = t["body"]["statements"]
    cond, body = cost(shape.loop["condition"]), cost(shape.loop["body"])
    tail = cost(t["body"]["tail"])
    prefix = (sum(CLAUSE + cost(c)[1] for c in t["requires_graph"]) + NODE
              + cost(statements[0]["value"])[1] + cost(statements[1]["value"])[1])
    check = CHECK + cond[1]
    return {
        "prefix": prefix,
        "per_iteration_min": CHECK + cond[0] + body[0],
        "per_iteration_max": check + body[1],
        "exit_check_and_result": check + tail[1],
        "main_overhead": cost(shape.main["body"])[1],
        "fixed_cost": cond[0] == cond[1] and body[0] == body[1] and tail[0] == tail[1],
        "formula": "main_overhead + prefix + iterations * per_iteration_max + exit_check_and_result",
    }


def fuel_bound(model: dict, iterations: int, main: bool = False) -> int:
    total = model["prefix"] + iterations * model["per_iteration_max"] + model["exit_check_and_result"]
    return total + (model["main_overhead"] if main else 0)


# --------------------------------------------------------------------------
# Exact concrete mirror of the interpreter's evaluation and charging


class Exhausted(Exception):
    pass


class LanguageFailure(Exception):
    def __init__(self, case: str, node: str) -> None:
        super().__init__(case)
        self.case, self.node = case, node


class Stop(Exception):
    pass


def _trunc(a: int, b: int) -> int:
    q = abs(a) // abs(b)
    return q if (a >= 0) == (b > 0) else -q


def _checked(op: str, a: int, b: int, node: str) -> int:
    if op in ("/", "%"):
        name = "division" if op == "/" else "remainder"
        if b == 0:
            raise LanguageFailure(f"{name}_by_zero", node)
        if a == I64_MIN and b == -1:
            raise LanguageFailure(f"{name}_overflow", node)
        q = _trunc(a, b)
        return q if op == "/" else a - b * q
    v = {"+": a + b, "-": a - b, "*": a * b}[op]
    if not I64_MIN <= v <= I64_MAX:
        raise LanguageFailure({"+": "addition", "-": "subtraction", "*": "multiplication"}[op]
                              + "_overflow", node)
    return v


class Mirror:
    def __init__(self, functions: dict, budget: int | None = None, hook: object = None) -> None:
        self.functions, self.budget, self.hook = functions, budget, hook
        self.steps = self.iterations = 0

    def charge(self) -> None:
        if self.budget is not None and self.steps >= self.budget:
            raise Exhausted
        self.steps += 1

    def call(self, fn: dict, args: list) -> object:
        env = {p["id"]: v for p, v in zip(fn["params"], args)}
        for clause in fn["requires_graph"]:
            self.charge()
            if not self.ev(clause, env):
                raise LanguageFailure("contract_requires", clause["id"])
        return self.ev(fn["body"], env)

    def ev(self, e: dict, env: dict) -> object:
        self.charge()
        kind = e["kind"]
        if kind == "int":
            return _literal(e)
        if kind == "bool":
            return e["value"]
        if kind == "place":
            return env[_root(e)]
        if kind == "unary":
            v = self.ev(e["value"], env)
            if e["op"] == "!":
                return not v
            if v == I64_MIN:
                raise LanguageFailure("negation_overflow", e["id"])
            return -v
        if kind == "if":
            return self.ev(e["then"] if self.ev(e["condition"], env) else e["else"], env)
        if kind == "call":
            args = [self.ev(a, env) for a in e["args"]]
            return self.call(self.functions[e["callee"]], args)
        if kind == "binary":
            op, left = e["op"], self.ev(e["left"], env)
            if op == "&&":
                return self.ev(e["right"], env) if left else False
            if op == "||":
                return True if left else self.ev(e["right"], env)
            right = self.ev(e["right"], env)
            if op in COMPARE:
                return {"<": left < right, "<=": left <= right, ">": left > right,
                        ">=": left >= right, "==": left == right, "!=": left != right}[op]
            return _checked(op, left, right, e["id"])
        if kind == "block":
            added = []
            for stmt in e["statements"]:
                if stmt["kind"] == "let":
                    env[stmt["binding"]["id"]] = self.ev(stmt["value"], env)
                    added.append(stmt["binding"]["id"])
                elif stmt["kind"] == "assign":
                    env[stmt["target"]["id"]] = self.ev(stmt["value"], env)
                else:
                    self.loop(stmt, env)
            value = self.ev(e["tail"], env)
            for binding in added:
                env.pop(binding, None)
            return value
        raise Unsupported(f"mirror_kind:{kind}", e.get("id"))

    def loop(self, stmt: dict, env: dict) -> None:
        done = 0
        while True:
            if self.hook:
                self.hook.head(done, env)
            self.charge()
            if not self.ev(stmt["condition"], env):
                return
            before = dict(env)
            self.ev(stmt["body"], env)
            done += 1
            self.iterations += 1
            if self.hook:
                self.hook.back_edge(done, before, env)


class Explorer:
    """Bounded concrete exploration: evidence of failure, never of success."""

    def __init__(self, shape: Shape, invariant: list, rank: tuple) -> None:
        self.shape, self.invariant, self.rank = shape, invariant, rank
        self.found: dict = {}
        self.seen: dict = {}
        self.done = 0

    def names(self, env: dict) -> dict:
        s = self.shape
        return {s.param: env[s.param_id], s.counter: env[s.counter_id], s.acc: env[s.acc_id]}

    def head(self, done: int, env: dict) -> None:
        self.done, state = done, self.names(env)
        for name, term in self.invariant:
            if not eval_term(term, state):
                self.found.setdefault("invariant_violated",
                                      {"iteration": done, "conjunct": name, "state": state})
        key = (state[self.shape.counter], state[self.shape.acc])
        if key in self.seen:
            self.found["cycle"] = {"first_seen_iteration": self.seen[key], "iteration": done,
                                   "state": state}
            raise Stop
        self.seen[key] = done
        if done >= EXPLORE_ITERATIONS:
            self.found["iteration_cap"] = {"iteration": done}
            raise Stop

    def back_edge(self, done: int, before: dict, after: dict) -> None:
        b, a = self.names(before), self.names(after)
        rb, ra = eval_term(self.rank, b), eval_term(self.rank, a)
        if not ra < rb:
            self.found.setdefault("rank_not_decreasing", {"iteration": done, "before": b, "after": a})
        if ra < 0:
            self.found.setdefault("rank_negative_on_back_edge", {"iteration": done, "after": a})


def explore(shape: Shape, invariant: list, rank: tuple) -> dict:
    inputs = sorted(set(range(shape.lo, min(shape.hi, shape.lo + EXPLORE_PREFIX - 1) + 1)) | {shape.hi})
    witnesses: dict = {}
    for value in inputs:
        explorer = Explorer(shape, invariant, rank)
        mirror = Mirror(shape.functions, EXPLORE_STEPS, explorer)
        try:
            mirror.call(shape.target, [value])
        except LanguageFailure as failure:
            explorer.found.setdefault("language_failure", {"iteration": explorer.done,
                                                           "case": failure.case, "node": failure.node})
        except Exhausted:
            explorer.found.setdefault("step_cap", {"iteration": explorer.done})
        except Stop:
            pass
        for kind, fact in explorer.found.items():
            witnesses.setdefault(kind, {"input": value, **fact})
    return {"inputs": inputs, "iteration_cap": EXPLORE_ITERATIONS, "step_cap": EXPLORE_STEPS,
            "witnesses": dict(sorted(witnesses.items())),
            "claim": "bounded concrete exploration; failures are reachable witnesses, absence proves nothing"}
