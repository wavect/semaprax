"""QF_LIA encoding of graph_ir expressions with path-sensitive definedness.

`Encoder.enc` returns (value, ok). `value` is the mathematical term; `ok`
holds exactly when evaluating the expression (once it is reached) raises no
checked fault. Lazy operands and untaken branches contribute obligations only
under their guard, matching left-to-right short-circuit evaluation.
"""

from graph_ir import BOOL, RANGES, Record, Unsupported

MAX_TERM_BYTES = 16 * 1024 * 1024


def num(value):
    return str(value) if value >= 0 else f"(- {-value})"


def conj(*xs):
    xs = [x for x in xs if x != "true"]
    if "false" in xs:
        return "false"
    return "true" if not xs else xs[0] if len(xs) == 1 else "(and " + " ".join(xs) + ")"


def disj(*xs):
    xs = [x for x in xs if x != "false"]
    if "true" in xs:
        return "true"
    return "false" if not xs else xs[0] if len(xs) == 1 else "(or " + " ".join(xs) + ")"


def neg(x):
    return {"true": "false", "false": "true"}.get(x, f"(not {x})")


def implies(a, b):
    if a == "true" or b == "true" or a == "false":
        return b if a == "true" else "true"
    return f"(=> {a} {b})"


def in_range(ty, term):
    lo, hi = RANGES[ty]
    return f"(<= {num(lo)} {term} {num(hi)})"


def ite(c, t, f):
    if isinstance(t, dict):
        return {k: ite(c, t[k], f[k]) for k in t}
    return f"(ite {c} {t} {f})"


def equal(a, b):
    if isinstance(a, dict):
        return conj(*(equal(a[k], b[k]) for k in a))
    return f"(= {a} {b})"


def leaves(prefix, ty, decls):
    """Declare one SMT constant per scalar leaf; return the term structure."""
    if isinstance(ty, Record):
        return {fid: leaves(f"{prefix}_{i}", fty, decls) for i, (fid, _, fty) in enumerate(ty.fields)}
    decls.append((prefix, ty))
    return prefix


def rebuild(prefix, ty, model):
    if isinstance(ty, Record):
        return {fid: rebuild(f"{prefix}_{i}", fty, model) for i, (fid, _, fty) in enumerate(ty.fields)}
    return model[prefix]


class Encoder:
    def __init__(self):
        self.size = 0

    def _bump(self, val, ok):
        for term in (val, ok):
            if isinstance(term, str):
                self.size += len(term)
        if self.size > MAX_TERM_BYTES:
            raise Unsupported("smt_capacity")
        return val, ok

    def enc(self, e, env):
        k = e.kind
        if k == "lit":
            if e.ty == BOOL:
                return ("true" if e.value else "false"), "true"
            return num(e.value), "true"
        if k == "var":
            return env[e.name], "true"
        if k == "proj":
            value, ok = self.enc(e.kids[0], env)
            return value[e.field], ok
        if k == "un":
            value, ok = self.enc(e.kids[0], env)
            if e.op == "!":
                return self._bump(neg(value), ok)
            term = f"(- {value})"
            return self._bump(term, conj(ok, in_range(e.ty, term)))
        if k == "bin":
            a, oka = self.enc(e.kids[0], env)
            b, okb = self.enc(e.kids[1], env)
            op = e.op
            if op == "&&":
                return self._bump(conj(a, b), conj(oka, implies(a, okb)))
            if op == "||":
                return self._bump(disj(a, b), conj(oka, implies(neg(a), okb)))
            if op in ("+", "-", "*"):
                term = f"({op} {a} {b})"
                return self._bump(term, conj(oka, okb, in_range(e.ty, term)))
            if op == "==":
                term = f"(= {a} {b})"
            elif op == "!=":
                term = f"(not (= {a} {b}))"
            else:
                term = f"({op} {a} {b})"
            return self._bump(term, conj(oka, okb))
        if k == "if":
            c, okc = self.enc(e.kids[0], env)
            t, okt = self.enc(e.kids[1], env)
            f, okf = self.enc(e.kids[2], env)
            return self._bump(ite(c, t, f), conj(okc, implies(c, okt), implies(neg(c), okf)))
        if k == "let":
            value, okv = self.enc(e.kids[0], env)
            inner = dict(env)
            inner[e.name] = value
            body, okb = self.enc(e.kids[1], inner)
            return self._bump(body, conj(okv, okb))
        if k == "rec":
            parts = [self.enc(kid, env) for kid in e.kids]
            return {fid: v for fid, (v, _) in zip(e.field, parts)}, conj(*(ok for _, ok in parts))
        raise ValueError(k)

    def clauses(self, clauses, env):
        return [(slot, *self.enc(expr, env)) for slot, expr in clauses]


def accepted(terms):
    return conj(*(conj(ok, v) for _, v, ok in terms))


def rejected(terms):
    """Some clause evaluates without fault to false after all earlier ones held."""
    out, prefix = [], []
    for _, v, ok in terms:
        out.append(conj(*prefix, ok, neg(v)))
        prefix += [ok, v]
    return disj(*out)


def faulted(terms):
    out, prefix = [], []
    for _, v, ok in terms:
        out.append(conj(*prefix, neg(ok)))
        prefix += [ok, v]
    return disj(*out)


def script(decls, assertions, extra_ranges=()):
    """Render a deterministic SMT-LIB2 script ending in check-sat/get-value."""
    lines = ["(set-option :produce-models true)", "(set-logic QF_LIA)"]
    for name, ty in decls:
        lines.append(f"(declare-const {name} {'Bool' if ty == BOOL else 'Int'})")
    for name, ty in decls:
        if ty != BOOL:
            lines.append(f"(assert {in_range(ty, name)})")
    for name, lo, hi in extra_ranges:
        lines.append(f"(assert (<= {num(lo)} {name} {num(hi)}))")
    for assertion in assertions:
        lines.append(f"(assert {assertion})")
    lines.append("(check-sat)")
    if decls:
        lines.append("(get-value (" + " ".join(name for name, _ in decls) + "))")
    text = "\n".join(lines) + "\n"
    if len(text) > MAX_TERM_BYTES:
        raise Unsupported("smt_capacity")
    return text
