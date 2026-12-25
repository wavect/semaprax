"""Emit constructor evidence for the decoded Wasm layout of a reified program.

The source is the only input to instruction selection. Lean infers the
instruction lists from Layout and checks them against the decoded file.
"""

TYPES = {"i64": ".int", "bool": ".bool"}
ARITH = {"add", "sub", "mul", "div", "mod"}
CMP = {"eq", "ne", "lt", "gt", "le", "ge"}


def require(ok):
    if not ok:
        raise ValueError("invalid scalar layout")


def index(values, i):
    require(type(i) is int and 0 <= i < len(values))
    return values[i]


def body(program, fn):
    locals_ = []
    params = list(enumerate(fn["params"]))

    def visit(expr, env):
        kind, *args = expr
        if kind == "i":
            (x,) = args
            require(type(x) is int and -(1 << 63) <= x < (1 << 63))
            return "i64", f"(.num ({x}) (by unfold fits; decide))"
        if kind == "b":
            (b,) = args
            require(type(b) is bool)
            return "bool", "(.flag true)" if b else "(.flag false)"
        if kind == "var":
            (j,) = args
            i, ty = index(env, j)
            return ty, f"(.read (j := {j}) (i := {i}) (ty := {TYPES[ty]}) rfl)"
        if kind == "call":
            f, actual = args
            callee = index(program, f)
            # Visit in evaluation order before constructing the cons spine.
            terms = [visit(a, env) for a in actual]
            require([ty for ty, _ in terms] == list(callee["params"]))
            pack = ".nil"
            for _, proof in reversed(terms):
                pack = f"(.cons {proof} {pack})"
            return callee["ret"], f"(.call (f := {f}) (fd := fn{f}) rfl {pack})"
        if kind == "letIn":
            init, tail = args
            ty, x = visit(init, env)
            # The first non-parameter slot holds the checked return value.
            i = len(params) + 1 + len(locals_)
            locals_.append(ty)
            ret, y = visit(tail, [(i, ty), *env])
            return ret, f"(.bind (ty := {TYPES[ty]}) {i} rfl (by decide) {x} {y})"
        if kind == "ite":
            test, yes, no = args
            cond, x = visit(test, env)
            left, y = visit(yes, env)
            right, z = visit(no, env)
            require(cond == "bool" and left == right)
            return left, f"(.cond {x} {y} {z})"
        if kind in ("neg", "not"):
            (arg,) = args
            ty, x = visit(arg, env)
            require((kind, ty) in (("neg", "i64"), ("not", "bool")))
            return ty, f"(.neg none nofun {x})" if kind == "neg" else f"(.flip {x})"
        if kind in ("and", "or"):
            a, b = args
            left, x = visit(a, env)
            right, y = visit(b, env)
            require(left == right == "bool")
            return "bool", f"(.conj {x} {y})" if kind == "and" else f"(.disj {x} {y})"
        require(kind in ("arith", "cmp"))
        op, a, b = args
        left, x = visit(a, env)
        right, y = visit(b, env)
        require(type(op) is str and left == right)
        if kind == "arith":
            require(op in ARITH and left == "i64")
            return "i64", f"(.bin .{op} none nofun {x} {y})"
        require(op in CMP and (left == "i64" or op in ("eq", "ne")))
        valid = "(by intro h; cases h)" if left == "i64" else "(fun _ => trivial)"
        return "bool", f"(.cmp (ty := {TYPES[left]}) .{op} {valid} {x} {y})"

    def clauses(phase, env):
        terms = [visit(clause, env) for clause in fn[phase]]
        require(all(ty == "bool" for ty, _ in terms))
        proof = ".nil"
        for _, term in reversed(terms):
            proof = f"(.cons {term} {proof})"
        return proof

    # Locals follow emission order: requires, the body, ensures.
    pre = clauses("requires", params)
    ty, proof = visit(fn["body"], params)
    require(ty == fn["ret"])
    post = clauses("ensures", [(len(params), fn["ret"]), *params])
    return "[" + ",".join(TYPES[t] for t in locals_) + "]", pre, proof, post


def witness(program, main):
    """Emit the structural theorem in the current StackCase namespace."""
    entry = index(program, main)
    require(not entry["params"] and entry["ret"] == "i64")
    lines = ["section", "open Bridge CoreBytes"]
    for i, fn in enumerate(program):
        require(all(ty in TYPES for ty in [*fn["params"], fn["ret"]]))
        lines.append(f"def fn{i} : Fun := program[{i}]'(by decide)")
    for i, fn in enumerate(program):
        locals_, pre, proof, post = body(program, fn)
        context = f"((fn{i}.params ++ fn{i}.ret :: slots{i}).map tag)"
        lines.append(f"""def slots{i} : List Ty := {locals_}
def pre{i} : {{ops : List Op // Demands program {context}
    (paramCtx fn{i}.params) 1 fn{i}.requires ops}} :=
  ⟨_, {pre}⟩
def post{i} : {{ops : List Op // Demands program {context}
    (resultCtx fn{i}) 2 fn{i}.ensures ops}} :=
  ⟨_, {post}⟩
def body{i} : {{ops : List Op // Layout program {context}
    (paramCtx fn{i}.params) fn{i}.body fn{i}.ret ops}} :=
  ⟨_, {proof}⟩
def func{i} : Func :=
  ⟨fn{i}.params.map tag, tag fn{i}.ret, (fn{i}.ret :: slots{i}).map tag,
    framedCode fn{i}.params.length (pre{i}.val ++ body{i}.val) post{i}.val⟩""")
    fs = "[" + ",".join(f"func{i}" for i in range(len(program))) + "]"
    aligned = ".nil"
    for i in reversed(range(len(program))):
        aligned = (
            f"(.cons ⟨slots{i}, pre{i}.val, body{i}.val, post{i}.val, rfl, "
            f"pre{i}.property, body{i}.property, post{i}.property⟩ {aligned})"
        )
    lines.append(f"""theorem structural : Bridge.Bound program {main} file :=
  Bridge.table (fs := {fs}) {aligned} (by rfl)
theorem hasEntry : ∃ fd, program[{main}]? = some fd ∧ fd.params = [] ∧ fd.ret = .int :=
  ⟨fn{main}, rfl, rfl, rfl⟩
end""")
    return "\n".join(lines)
