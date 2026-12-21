"""Translation validation for the production Darwin arm64 sum fixture."""

import z3 as z
from decode import decode
from macho import require
from machine import HELPER, CONTRACT, PUSH, DOMAIN, Frame, check_import
from state import State, bv, offset, size


# Helper-relative addresses. Refuse a different layout even if its arithmetic
# happens to match. The countdown image reader requires the retained lib.down ID.
ADD, CLEAR, OVERFLOW, OK = 0xE4, 0xE8, 0xEC, 0x1D0


def addition(image, pc, left, right):
    """ADDS X8,X21,X8 followed by B.VC. Derive V from operand/result signs."""
    word = image.word(pc)
    require(
        word & 0xFFE0FC00 == 0xAB000000
        and (word & 31, (word >> 5) & 31, (word >> 16) & 31) == (8, 21, 8),
        "unexpected unshifted ADDS",
    )
    branch = decode(pc + 4, image.word(pc + 4))
    require(branch == ("b.cond", 7, pc + OK - ADD), "unexpected B.VC")
    value = left + right
    overflow = z.And((left < 0) == (right < 0), (left < 0) != (value < 0))
    return value, overflow


def prove_add(image, start):
    """The instruction pair accepts arbitrary words, even unreachable inputs."""
    left, right = z.BitVecs("lhs rhs", 64)
    value, overflow = addition(image, start + ADD, left, right)
    # Independent reference, widen by one signed bit before adding.
    exact = z.SignExt(1, left) + z.SignExt(1, right)
    outside = z.Or(exact < -(1 << 63), exact >= 1 << 63)
    solver = z.SolverFor("QF_BV")
    solver.set(timeout=3000)
    solver.add(
        z.Or(overflow != outside, z.And(z.Not(overflow), z.SignExt(1, value) != exact))
    )
    require(solver.check() == z.unsat, "checked addition not established")
    return dict(
        offset=ADD,
        words=[image.word(start + k) for k in (ADD, CLEAR)],
        condition="vc",
        success=OK,
        overflow=OVERFLOW,
        reference="signed-65-bit",
    )


class SumFrame(Frame):
    """Reuse the countdown memory model, canary, argument and return checks."""

    def __init__(self, img, case, assumptions, argument, domain):
        self.main = case == "entry"
        self.case, self.n, self.domain = case, argument, domain
        self.helper, self.contract, self.push = (
            img.symbols[k] for k in (HELPER, CONTRACT, PUSH)
        )
        require(
            img.entry < self.helper
            and self.helper + 512 == self.push < self.contract
            and {"___stack_chk_guard", "___stderrp"} <= img.got.keys(),
            "unexpected sum layout",
        )
        self.imports = {
            check_import(img, s): s
            for s in (
                "_printf",
                "_snprintf",
                "_fprintf",
                "_strcmp",
                "___stack_chk_fail",
            )
        }
        self.x, self.ctx, self.out, self.guard, self.current, self.stderr = z.BitVecs(
            "x ctx result guard current stderr", 64
        )
        self.depth, self.token = z.BitVecs("depth token", 32)
        self.child = z.BitVec("child", 64)
        State.__init__(
            self,
            img,
            img.entry if self.main else self.helper,
            self.helper if self.main else self.push,
            [*assumptions, self.token != 0, z.UGE(z.BitVec("sp", 64), 4096)],
        )
        if not self.main:
            self.regs[:3] = [self.ctx, self.x, self.out]
        self.calls = []
        self.published = False
        self.guards = 0
        self.checked = False
        self.depth_writes = []
        self.rendered = None

    def external(self, a, w, v):
        if not self.main and offset(a, self.out) == 0 and w == 64 and v is not None:
            require(
                not self.published and self.case in ("step", "base"),
                "unauthorized publication",
            )
            self.check(
                v == (self.x + self.child if self.case == "step" else 0), "sum result"
            )
            self.arg(0, 0, 32)
            self.check(
                self.depth == z.BitVec("depth", 32), "depth pending at publication"
            )
            self.published = True
            return
        return super().external(a, w, v)

    def enter(self):
        result = super().enter()
        if self.n < 255:
            self.store(120, bv(self.n * (self.n + 1) // 2))
        return result

    def recurse(self):
        self.arg(0, self.ctx)
        self.arg(1, self.x - 1)
        self.arg(2, self.sp + 8)
        self.check(self.slot(8) == 0, "child slot initialization")
        child = self.get(1)
        self.check(
            z.And(z.ULE(self.depth, 256), child >= 0, child < self.x),
            "descent",
        )
        success = self.case == "step"
        self.check((child < 256 - size(self.depth)) == success, "child bound")
        if success:
            self.store(8, self.child)
            return bv(0, 32)
        return self.token

    def runtime(self, name):
        if name == PUSH:
            self.arg(0, self.ctx)
            self.arg(1, self.sp + 24)
            self.arg(2, self.sp + 8)
            self.check(self.slot(8, 32) == 0, "pending token")
            self.string(self.slot(24), b"semaprax.status.v1")
            self.domain = self.string(self.slot(32), DOMAIN)
            self.check(self.slot(40, 128) == 1 + (5 << 32) + (1 << 64), "depth status")
            self.store(8, self.token)
            return bv(1, 32)
        if name == "_printf":
            self.string(self.get(0), b"%lld\n")
            self.check(self.slot(0) == self.n * (self.n + 1) // 2, "printed sum")
            return z.BitVec("printed", 32)
        return super().runtime(name)

    def call(self, target):
        require(self.frame == (1536 if self.main else 1120), "call frame size")
        name = {self.helper: HELPER, self.push: PUSH, **self.imports}.get(target)
        require(
            name is not None
            and len(self.calls) < len(self.expected)
            and self.expected[len(self.calls)] == name,
            "call target or order",
        )
        self.calls.append(name)
        if not self.main:
            d = z.BitVec("depth", 32)
            self.check(self.depth == (d if name == PUSH else d + 1), "active depth")
        if name == HELPER:
            ret = self.enter() if self.main else self.recurse()
        else:
            ret = self.runtime(name)
        for i in range(18):
            self.regs[i] = z.BitVec(f"volatile_{self.pc}_{i}", 64)
        self.regs[30] = self.slide + self.pc
        self.vec.clear()
        self.flags = None
        self.regs[0] = z.Concat(z.BitVec(f"upper_{self.pc}", 32), ret)

    def run(self):
        for _ in range(180):
            pc = self.pc
            require(
                self.start <= pc < self.end and pc not in self.trace, "control flow"
            )
            self.trace.append(pc)
            if pc == self.helper + ADD:
                value, overflow = addition(self.image, pc, self.get(21), self.get(8))
                self.check(z.Not(overflow), "reachable overflow")
                self.put(8, value)
                self.trace.append(pc + 4)
                self.pc = self.helper + OK
                self.flags = None
                continue
            ins = decode(pc, self.image.word(pc))
            self.pc += 4
            if ins == ("ret", 30):
                require(self.frame == 0, "SP not restored")
                for i in range(18, 31):
                    self.check(self.get(i) == self.initial[i], "register not restored")
                require(
                    (self.helper + ADD in self.trace) == (self.case == "step"),
                    "addition path",
                )
                return
            self.step(ins)
        raise ValueError("path bound exceeded")

    def overflow_request(self):
        # The overflow branch is unreachable in the bounded recurrence. Check
        # its status request separately, starting immediately after B.VC.
        self.put(31, self.sp0 - 1120, True)
        self.put(20, self.ctx)
        self.pc = self.helper + OVERFLOW
        for _ in range(12):
            ins = decode(self.pc, self.image.word(self.pc))
            self.pc += 4
            require(
                ins[0] in ("adrp", "add", "str", "stp", "ldr", "mov"), "overflow setup"
            )
            self.step(ins)
        require(
            decode(self.pc, self.image.word(self.pc)) == ("bl", self.push),
            "status target",
        )
        self.arg(0, self.ctx)
        self.arg(1, self.sp + 24)
        self.arg(2, self.sp + 20)
        self.check(self.slot(20, 32) == 0, "pending arithmetic token")
        self.string(self.slot(24), b"semaprax.status.v1")
        self.string(self.slot(32), b"semaprax.arithmetic.v1")
        self.check(self.slot(40, 128) == 1 + (2 << 32) + (1 << 64), "arithmetic status")


def verify(image, argument):
    require(type(argument) is int and 1 <= argument <= 65535, "unsupported argument")
    start = image.symbols[HELPER]
    arithmetic = prove_add(image, start)
    SumFrame(image, "overflow", [], argument, None).overflow_request()
    x, child = z.BitVecs("x child", 64)
    d = z.BitVec("depth", 32)
    left = 256 - size(d)
    admitted = z.And(z.UGE(d, 1), z.ULT(d, 256))
    cases = {
        "ceiling": d == 256,
        "base": z.And(admitted, x == 0),
        "step": z.And(admitted, x > 0, x < left, z.ULE(child, 32385)),
        "propagate": z.And(admitted, x > 0, x >= left),
    }
    solver = z.SolverFor("QF_BV")
    solver.set(timeout=3000)
    solver.add(
        x >= 0,
        z.UGE(d, 1),
        z.ULE(d, 256),
        z.ULE(child, 32385),
        z.Not(z.Or(*cases.values())),
    )
    require(solver.check() == z.unsat, "incomplete partition")
    domain = None
    rows = []
    for case, pre in [*cases.items(), ("entry", z.BoolVal(True))]:
        frame = SumFrame(image, case, [pre], argument, domain)
        try:
            rows.append(frame.prove())
        except ValueError as exc:
            raise ValueError(f"{case} at {frame.trace[-1]:#x}: {exc}") from exc
        domain = frame.domain
    return dict(
        argument=argument,
        helper=start,
        checked_add=arithmetic,
        exit=0 if argument < 255 else 73,
        paths=rows,
    )
