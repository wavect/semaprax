"""Symbolic execution for the small A64 subset emitted by the countdown driver."""

import z3 as z
from decode import decode, signed
from macho import require


def bv(n, w=64):
    return z.BitVecVal(n, w)


def size(v, w=64):
    return (
        z.Extract(w - 1, 0, v)
        if v.size() > w
        else z.ZeroExt(w - v.size(), v)
        if v.size() < w
        else v
    )


def offset(a, b):
    v = z.simplify(a - b)
    return signed(v.as_long(), 64) if z.is_bv_value(v) else None


class State:
    def __init__(self, image, start, end, assumptions):
        self.image = image
        self.start, self.end = start, end
        self.pc = start
        self.trace = []
        self.solver = z.SolverFor("QF_BV")
        self.solver.set(timeout=3000)
        self.solver.add(*assumptions)
        require(self.solver.check() == z.sat, "empty or unknown case")
        self.regs = [z.BitVec(f"in{i}", 64) for i in range(31)]
        self.initial = self.regs.copy()
        self.vec = {}
        self.flags = None
        self.sp0 = z.BitVec("sp", 64)
        self.slide = z.BitVec("slide", 64)
        self.sp = self.sp0
        self.frame = 0
        self.stack = {}
        self.queries = 0

    def entails(self, p):
        p = z.simplify(p)
        if z.is_true(p) or z.is_false(p):
            return z.is_true(p)
        self.queries += 1
        self.solver.push()
        self.solver.add(z.Not(p))
        r = self.solver.check()
        self.solver.pop()
        require(r != z.unknown, "solver timeout")
        return r == z.unsat

    def check(self, p, why):
        require(self.entails(p), why)

    def branch(self, p, target):
        if self.entails(p):
            self.pc = target
        else:
            self.check(z.Not(p), "unresolved branch")

    def get(self, i, w=64, sp=False):
        if w == 128:
            require(i in self.vec, "uninitialized SIMD register")
            return self.vec[i]
        return size(self.regs[i] if i != 31 else self.sp if sp else bv(0), w)

    def put(self, i, v, sp=False):
        v = z.simplify(v)
        if v.size() == 128:
            require(i not in range(8, 16), "preserved vector register")
            self.vec[i] = v
        elif i != 31:
            require(i != 18, "reserved register")
            self.regs[i] = size(v)
        elif sp:
            n = offset(self.sp0, v)
            require(n is not None and 0 <= n <= 4096 and n % 16 == 0, "invalid SP")
            if n < self.frame:
                for k in range(-self.frame, -n):
                    self.stack.pop(k, None)
            self.sp, self.frame = v, n

    def transfer(self, a, w, value=None):
        k = offset(a, self.sp0)
        if k is None:
            return self.external(a, w, value)
        require(-self.frame <= k and k + w // 8 <= 0, "out of frame")
        keys = range(k, k + w // 8)
        if value is not None:
            require(value.size() == w, "store width")
            for j, key in enumerate(keys):
                self.stack[key] = z.Extract(8 * j + 7, 8 * j, value)
            return
        require(all(key in self.stack for key in keys), "uninitialized memory")
        parts = [self.stack[key] for key in reversed(keys)]
        if all(
            z.is_app_of(p, z.Z3_OP_EXTRACT)
            and p.params() == [i * 8 + 7, i * 8]
            and p.arg(0).size() == w
            and p.arg(0).eq(parts[0].arg(0))
            for i, p in enumerate(reversed(parts))
        ):
            return z.simplify(parts[0].arg(0))
        return parts[0] if len(parts) == 1 else z.simplify(z.Concat(*parts))

    def memory(self, op, w, rs, rn, imm, mode=0):
        load = op.startswith("ld")
        require(not mode or rn == 31, "unsupported writeback")
        require(not load or len(set(rs)) == len(rs), "overlapping load")
        base = self.get(rn, sp=True)
        a = base if mode == 1 else base + imm
        if mode == 2:
            self.put(31, a, True)
        for i, r in enumerate(rs):
            addr = a + i * (w // 8)
            if load:
                self.put(r, self.transfer(addr, w))
            else:
                self.transfer(addr, w, self.get(r, w))
        if mode == 1:
            self.put(31, base + imm, True)

    def step(self, ins):
        op, *args = ins
        match op:
            case "stp" | "ldp":
                w, r, s, n, k, m = args
                self.memory(op, w, [r, s], n, k, m)
            case "ldr" | "str":
                w, r, n, k = args
                self.memory(op, w, [r], n, k)
            case "movi_zero":
                self.put(args[0], bv(0, 128))
            case "dup_2d":
                r, n = args
                self.put(r, z.Concat(self.get(n), self.get(n)))
            case "adrp":
                r, page = args
                self.put(r, self.slide + page)
            case "mov":
                w, r, n = args
                self.put(r, self.get(n, w))
            case "movz" | "movk":
                w, r, imm, shift = args
                old = self.get(r, w) if op == "movk" else bv(0, w)
                self.put(r, (old & ~(65535 << shift)) | (imm << shift))
            case "add" | "sub" | "subs":
                w, r, n, imm = args
                a = self.get(n, w, True)
                if op == "subs":
                    self.flags = (a, bv(imm, w))
                self.put(r, a + imm if op == "add" else a - imm, op != "subs")
            case "cmp_reg":
                w, n, m = args
                self.flags = (self.get(n, w), self.get(m, w))
            case "umaddl":
                r, n, m, a = args
                self.put(r, size(self.get(n, 32)) * size(self.get(m, 32)) + self.get(a))
            case "cbz" | "cbnz":
                w, r, target = args
                v = self.get(r, w)
                self.branch(v == 0 if op == "cbz" else v != 0, target)
            case "tbz" | "tbnz":
                r, b, target = args
                self.branch(z.Extract(b, b, self.get(r)) == int(op == "tbnz"), target)
            case "b.cond":
                c, target = args
                require(
                    self.flags is not None and c in (0, 1, 2, 3, 8), "unsupported flags"
                )
                a, b = self.flags
                p = {
                    0: a == b,
                    1: a != b,
                    2: z.UGE(a, b),
                    3: z.ULT(a, b),
                    8: z.UGT(a, b),
                }[c]
                self.branch(p, target)
            case "b":
                self.pc = args[0]
            case "bl":
                self.call(args[0])
            case _:
                raise ValueError("unmodeled instruction")

    def run(self):
        for _ in range(180):
            pc = self.pc
            require(
                self.start <= pc < self.end and pc not in self.trace,
                "invalid control flow",
            )
            self.trace.append(pc)
            ins = decode(pc, self.image.word(pc))
            self.pc += 4
            if ins == ("ret", 30):
                require(self.frame == 0, "SP not restored")
                for i in range(18, 31):
                    self.check(self.get(i) == self.initial[i], "register not restored")
                return
            self.step(ins)
        raise ValueError("path bound exceeded")
