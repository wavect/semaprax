"""Checked direct calls over flat nominal Copy variants, with concrete replay."""

from dataclasses import dataclass, field

import z3

import body_terms
import call_eval
import call_terms
import review
import variant_terms
from regression import require

MAX_ACTIVE = 8


def within_bound(safety, cutoff):
    """Project just the guarded frame checks for witness selection."""
    memo = {}

    def visit(term):
        key = term.get_id()
        if key in memo:
            return memo[key]
        # Safety is a conjunction. Keep branch and short-circuit guards
        # intact, ignoring checks unrelated to the recursive boundary.
        if term.eq(cutoff):
            value = z3.BoolVal(False)
        elif z3.is_and(term):
            value = z3.And(*[visit(x) for x in term.children()])
        elif z3.is_implies(term):
            value = z3.Implies(term.arg(0), visit(term.arg(1)))
        elif term.decl().kind() == z3.Z3_OP_ITE and z3.is_bool(term):
            value = z3.If(term.arg(0), visit(term.arg(1)), visit(term.arg(2)))
        else:
            value = z3.BoolVal(True)
        memo[key] = value
        return value

    return z3.simplify(visit(safety))


def profile(graph):
    types = variant_terms.layouts(graph)
    result = Profile(
        types,
        {
            n["id"]: n["name"]
            for n in graph["nodes"]
            if n["kind"] in ("variant", "variant_case", "case_field")
        },
    )
    if any(n["kind"] == "function" and result.structured(n) for n in graph["nodes"]):
        return result
    return None


@dataclass
class Profile:
    types: dict
    names: dict
    max_active: int = field(default=1, compare=False)
    allow_bitwise: bool = field(default=False, compare=False)

    def admit_recursion(self, nodes):
        import induction
        import prove_calls

        # Reuse the call-free contract, site identity, and component checks.
        _, components, _ = induction.inventory(nodes)
        for key, members in components.items():
            require(len(members) == 1, "mutual variant recursion unsupported")
            node = nodes[key]
            for call in prove_calls.call_expressions(node["body"]):
                if call["callee"] == key:
                    pairs = zip(call["args"], node["params"], strict=True)
                    require(
                        any(
                            a["kind"] != "place" or a["place"]["root"] != p["id"]
                            for a, p in pairs
                        ),
                        "unchanged self call",
                    )
        self.max_active = MAX_ACTIVE

    def structured(self, node):
        return node["return_type_id"] in self.types or any(
            p["type_id"] in self.types for p in node["params"]
        )

    def check_layouts(self, graph):
        # Dictionary equality alone ignores declaration order. The tag and
        # witness slot encodings both depend on that order.
        other = profile(graph)
        require(other == self, "wrapper changed variant layout")
        for t, (_, cases) in self.types.items():
            wrapped = other.types[t][1]
            require(
                list(cases) == list(wrapped)
                and all(
                    list(fields) == list(wrapped[c]) for c, fields in cases.items()
                ),
                "wrapper changed variant member order",
            )

    def lowerer(self, nodes):
        worker = Lowerer(nodes, self.types, allow_bitwise=self.allow_bitwise)
        worker.max_active = self.max_active
        return worker

    def lower(self, nodes, root):
        worker = self.lowerer(nodes)
        terms = worker.function(root)
        # Reuse the scalar solver and domain/core checks. Every assignment
        # denotes a real value, so there is no hidden tag premise to drop.
        terms.args = worker.slots
        if worker.cutoff is not None:
            terms.preferred_body_inputs = within_bound(terms.body[1], worker.cutoff)
        return terms

    def witness(self, node, slots):
        values = iter(slots)

        def slot():
            value = next(values, None)
            require(type(value) is str, "missing witness slot")
            return value

        args = []
        for p in node["params"]:
            t = p["type_id"]
            if t not in self.types:
                args.append(slot())
                continue
            owner, cases = self.types[t]
            tag = int(slot())
            ids = list(cases)
            selected = ids[tag] if 0 <= tag < len(ids) else ids[-1]
            fields = {}
            for case, layout in cases.items():
                for field_id in layout:
                    value = slot()
                    if case == selected:
                        fields[field_id] = value
            args.append(dict(variant=owner, case=selected, fields=fields))
        require(next(values, None) is None, "extra witness slots")
        return args

    def worker(self, nodes):
        evaluator = WordEvaluator if self.allow_bitwise else Evaluator
        worker = evaluator(nodes, self.types)
        worker.max_active = self.max_active
        return worker

    def caller(self, source, node, args):
        # The scalar CLI cannot take or display this signature. Construct
        # validated literals and discard a variant result only after the call.
        def name(s):
            require(s.isascii() and s.isidentifier(), "unsupported name")
            return s

        literals = []
        worker = self.worker({})
        for p, arg in zip(node["params"], args, strict=True):
            worker.argument(p["type_id"], arg)
            if type(arg) is str:
                literals.append(arg)
                continue
            case = arg["case"]
            fields = ", ".join(
                f"{name(self.names[f])}: {arg['fields'][f]}"
                for f in self.types[p["type_id"]][1][case]
            )
            owner = name(self.names[arg["variant"]])
            literals.append(f"{owner}::{name(self.names[case])} {{ {fields} }}")
        call = f"{name(node['name'])}({', '.join(literals)})"
        if node["return_type_id"] in self.types:
            call = "match " + call + " { _ => 0, }"
        elif node["return_type_id"] == "bool":
            call = "if " + call + " { 1 } else { 0 }"
        suffix = review.digest(source)[7:23]
        identity = f"proof.replay.{suffix}"
        extra = f'\n@id("{identity}") fn spxReplay{suffix}() -> i64 {{ {call} }}\n'
        return source + extra.encode(), identity


def members(node, layout):
    owner, cases = layout
    case = node["case"]
    require(node["variant"] == owner and case in cases, "wrong variant case")
    pending = dict(cases[case])
    for pair in node["fields"]:
        f = pair["field"]
        require(f in pending, "unknown or duplicate field")
        yield f, pending.pop(f), pair
    require(not pending, "missing field")


@dataclass
class Value:
    tag: object
    fields: dict


class Lowerer(call_terms.Lowerer):
    def __init__(self, nodes, types, *, allow_bitwise=False):
        super().__init__(nodes, allow_bitwise=allow_bitwise)
        self.types = types
        self.value_types = (*variant_terms.SCALARS, *types)
        self.slots = []
        self.cutoff = None

    def default(self, t):
        if t in self.types:
            fields = {
                f: self.default(ty)
                for fs in self.types[t][1].values()
                for f, ty in fs.items()
            }
            return Value(z3.BitVecVal(0, 64), fields)
        require(t in variant_terms.SCALARS, "unsupported recursive result")
        return z3.BoolVal(False) if t == "bool" else z3.BitVecVal(0, 64)

    def function(self, key, values=None):
        if self.max_active > 1 and self.stack.count(key) >= self.max_active:
            # Call arguments have already been lowered. A reached cutoff
            # forces safety false, even if the caller ignores the result.
            # Concrete replay distinguishes exhaustion from an earlier fault.
            dummy = self.default(self.nodes[key]["return_type_id"])
            # A distinct, unconditionally false leaf in the safety tree.
            self.cutoff = z3.And(False, z3.Bool("variant.frame.available"))
            return body_terms.Terms([], [], (dummy, self.cutoff), [])
        return super().function(key, values)

    def slot(self, t):
        require(len(self.slots) < 64, "variant parameter limit")
        value = super().argument(len(self.slots), t)
        self.slots.append(value)
        return value

    def argument(self, i, t):
        if t not in self.types:
            return self.slot(t)
        _, cases = self.types[t]
        raw = self.slot("i64")
        # A total surjection onto the declared cases, including singleton
        # variants. Inactive slots cannot be read outside their own arm.
        tag = z3.If(z3.ULT(raw, len(cases)), raw, len(cases) - 1)
        fields = {f: self.slot(ty) for fs in cases.values() for f, ty in fs.items()}
        return Value(tag, fields)

    def select(self, condition, yes, no):
        if not isinstance(yes, Value):
            return z3.If(condition, yes, no)
        return Value(
            z3.If(condition, yes.tag, no.tag),
            {f: z3.If(condition, v, no.fields[f]) for f, v in yes.fields.items()},
        )

    def expr(self, e, env, expected, depth=0):
        k = e["kind"]
        if k not in ("construct_variant", "match"):
            return super().expr(e, env, expected, depth)
        self.count += 1
        require(
            self.count <= 512
            and depth <= 80
            and e["type_id"] == expected
            and expected in self.value_types
            and e["ownership_mode"] == "value",
            "invalid variant expression",
        )
        if k == "construct_variant":
            require(expected in self.types, "unexpected constructor")
            layout = self.types[expected]
            cases = layout[1]
            value = self.default(expected)
            value.tag = z3.BitVecVal(list(cases).index(e["case"]), 64)
            safe = z3.BoolVal(True)
            for f, t, pair in members(e, layout):
                value.fields[f], ok = self.expr(pair["value"], env, t, depth + 1)
                safe = z3.And(safe, ok)
            return value, safe

        source = e["scrutinee"]
        ty = source["type_id"]
        require(ty in self.types and 1 <= len(e["arms"]) <= 32, "unsupported match")
        layout = self.types[ty]
        cases = list(layout[1])
        value, safe = self.expr(source, env, ty, depth + 1)
        remaining = z3.BoolVal(True)
        covered = set()
        result = None
        for arm in e["arms"]:
            require(arm["kind"] == "match_arm", "invalid arm")
            pattern = arm["pattern"]
            local = dict(env)
            accepted = variant_terms.pattern_cases(pattern, layout)
            hit = remaining
            if pattern["kind"] != "wildcard_pattern":
                tags = [value.tag == cases.index(case) for case in accepted]
                hit = z3.And(remaining, tags[0] if len(tags) == 1 else z3.Or(*tags))
            if pattern["kind"] == "variant_pattern":
                for f, t, pair in members(pattern, layout):
                    b = pair["binding"]
                    require(b["type_id"] == t, "wrong payload binding type")
                    self.binding(b, local, value.fields[f])
            # A group has one guard. A false guard leaves all of its cases
            # available to later arms, just like a guarded wildcard.
            if "guard" in arm:
                guard = arm["guard"]
                require(guard["kind"] == "guard", "invalid guard")
                cond, ok = self.expr(guard["condition"], local, "bool", depth + 1)
                safe = z3.And(safe, z3.Implies(hit, ok))
                hit = z3.And(hit, cond)
            else:
                covered.update(accepted)
            branch, ok = self.expr(arm["value"], local, expected, depth + 1)
            safe = z3.And(safe, z3.Implies(hit, ok))
            result = branch if result is None else self.select(hit, branch, result)
            remaining = z3.And(remaining, z3.Not(hit))
        require(covered == set(cases), "missing unguarded case")
        return result, z3.And(safe, z3.Not(remaining))


class Evaluator(call_eval.Evaluator):
    """Concrete replay stores only the active payload. Stop on the first fault."""

    def __init__(self, nodes, types):
        super().__init__(nodes)
        self.types = types

    def typed(self, value, t):
        if t not in self.types:
            return super().typed(value, t)
        cases = self.types[t][1]
        return (
            isinstance(value, Value)
            and value.tag in cases
            and value.fields.keys() == cases[value.tag].keys()
            and all(
                self.typed(value.fields[f], ty) for f, ty in cases[value.tag].items()
            )
        )

    def argument(self, t, arg):
        if t not in self.types:
            return super().argument(t, arg)
        owner, cases = self.types[t]
        require(
            type(arg) is dict
            and set(arg) == {"variant", "case", "fields"}
            and arg["variant"] == owner
            and arg["case"] in cases
            and type(arg["fields"]) is dict
            and arg["fields"].keys() == cases[arg["case"]].keys(),
            "invalid variant argument",
        )
        fields = {
            f: self.argument(ty, arg["fields"][f])
            for f, ty in cases[arg["case"]].items()
        }
        return Value(arg["case"], fields)

    def expr(self, e, env, expected, depth=0):
        k = e["kind"]
        if k not in ("construct_variant", "match"):
            return super().expr(e, env, expected, depth)
        self.tick()
        require(
            depth <= 80 and e["type_id"] == expected and e["ownership_mode"] == "value",
            "invalid variant expression",
        )
        if k == "construct_variant":
            fields = {
                f: self.expr(pair["value"], env, t, depth + 1)
                for f, t, pair in members(e, self.types[expected])
            }
            return Value(e["case"], fields)
        source = e["scrutinee"]
        t = source["type_id"]
        value = self.expr(source, env, t, depth + 1)
        for arm in e["arms"]:
            pattern = arm["pattern"]
            local = dict(env)
            if value.tag not in variant_terms.pattern_cases(pattern, self.types[t]):
                continue
            if pattern["kind"] == "variant_pattern":
                for f, _, pair in members(pattern, self.types[t]):
                    self.bind(local, pair["binding"], value.fields[f])
            if "guard" in arm and not self.expr(
                arm["guard"]["condition"], local, "bool", depth + 1
            ):
                continue
            return self.expr(arm["value"], local, expected, depth + 1)
        raise ValueError("uncovered variant")


class WordEvaluator(Evaluator, call_eval.BitwiseEvaluator):
    """Dispatch variants first, then checked word builtins, then ordinary calls."""
