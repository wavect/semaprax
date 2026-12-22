"""Per-linked-image translation validation for the production countdown family."""

import z3 as z
from decode import decode
from macho import require
from state import State, bv, offset, size

HELPER = "_spx_decl_6c69622e646f776e"
CONTRACT = "_spx_rt_contract_with_arguments"
PUSH = "_spx_status_arena_push"
FORMAT = (
    b"SEMAPRAX runtime failure: call depth exceeded (%u frames)\n"
    b"  help: a direct self call in tail position has no frame limit in a scalar function without effects or `ensures`; otherwise use a `while` loop\n"
)
DOMAIN = b"semaprax.runtime.v1"


def check_import(image, name):
    require(name in image.stubs and name in image.got, "missing import")
    pc = image.stubs[name]
    a = decode(pc, image.word(pc))
    b = decode(pc + 4, image.word(pc + 4))
    require(
        a[:2] == ("adrp", 16)
        and b[:4] == ("ldr", 64, 16, 16)
        and a[2] + b[4] == image.got[name]
        and image.word(pc + 8) == 0xD61F0200,
        "bad import stub",
    )
    return pc


class Frame(State):
    def __init__(self, img, case, assumptions, argument, domain):
        self.main = case == "entry"
        self.case = case
        self.n = argument
        self.domain = domain
        self.helper = img.symbols[HELPER]
        self.contract = img.symbols[CONTRACT]
        self.push = img.symbols[PUSH]
        require(
            img.entry < self.helper < self.contract and self.push >= self.contract,
            "unexpected layout",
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
        require(
            {"___stack_chk_guard", "___stderrp"} <= img.got.keys(),
            "missing data imports",
        )
        self.x, self.ctx, self.out, self.guard, self.current, self.stderr = z.BitVecs(
            "x ctx result guard current stderr", 64
        )
        self.depth, self.token = z.BitVecs("depth token", 32)
        super().__init__(
            img,
            img.entry if self.main else self.helper,
            self.helper if self.main else self.contract,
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
        if not self.main and offset(a, self.ctx) == 80 and w == 32:
            if v is None:
                return self.depth
            self.depth = v
            self.depth_writes.append(v)
            return
        if not self.main and offset(a, self.out) == 0 and w == 64 and v is not None:
            require(
                not self.published and self.case in ("base", "step"),
                "unauthorized publication",
            )
            self.check(v == 0, "incorrect result")
            self.check(self.get(0, 32) == 0, "status pending at publication")
            self.check(
                self.depth == z.BitVec("depth", 32), "depth pending at publication"
            )
            self.published = True
            return
        require(v is None, "unmodeled write")
        for name, value in (
            ("___stack_chk_guard", self.guard),
            ("___stderrp", self.stderr),
        ):
            ptr = z.BitVec(name, 64)
            if w == 64 and offset(a, self.slide) == self.image.got[name]:
                return ptr
            if w == 64 and offset(a, ptr) == 0:
                if name == "___stack_chk_guard":
                    self.guards += 1
                    return self.guard if self.guards == 1 else self.current
                return value
        addr = offset(a, self.slide)
        require(addr is not None, "unmodeled read")
        return bv(int.from_bytes(self.image.read(addr, w // 8), "little"), w)

    def branch(self, p, target):
        if self.guards == 2 and not self.checked:
            self.check(p == (self.guard != self.current), "missing guard comparison")
            ins = decode(target, self.image.word(target))
            require(
                ins[0] == "bl" and self.imports.get(ins[1]) == "___stack_chk_fail",
                "bad guard failure target",
            )
            self.solver.add(self.guard == self.current)
            self.checked = True
        super().branch(p, target)

    def string(self, ptr, expected):
        a = offset(ptr, self.slide)
        require(
            a is not None and self.image.read(a, len(expected) + 1) == expected + b"\0",
            "constant mismatch",
        )
        return a

    def slot(self, k, w=64):
        return self.transfer(self.sp + k, w)

    def store(self, k, v):
        self.transfer(self.sp + k, v.size(), v)

    def arg(self, r, v, w=64):
        self.check(self.get(r, w) == v, f"wrong x{r} argument")

    def enter(self):
        for r, v in enumerate((self.sp + 32, bv(self.n), self.sp + 120)):
            self.arg(r, v)
        for k, w, v in (
            (32, 64, 0x53505843),
            (40, 64, 1),
            (48, 64, 1),
            (56, 64, self.sp + 128),
            (64, 64, 1),
            (72, 128, 0),
            (88, 128, 0),
            (104, 64, 0),
            (112, 64, 1),
            (120, 64, 0),
        ):
            self.check(self.slot(k, w) == v, "invalid entry context")
        if self.n < 255:
            self.store(120, bv(0))
            return bv(0, 32)
        # One free arena slot. Model the runtime's first token and only the
        # fields subsequently read by the wrapper. Other bytes remain unknown.
        self.store(68, bv(1, 32))
        self.store(136, self.slide + self.domain)
        self.store(144, bv(1, 32))
        self.store(148, bv(5, 32))
        self.store(128 + 0x540, bv(0, 8))
        return bv(1, 32)

    def recurse(self):
        d = z.BitVec("depth", 32)
        self.arg(0, self.ctx)
        self.arg(1, self.x - 1)
        self.arg(2, self.sp + 24)
        self.check(self.slot(24) == 0, "child slot initialization")
        child = self.get(1)
        self.check(
            z.And(
                self.depth == d + 1, z.ULE(self.depth, 256), child >= 0, child < self.x
            ),
            "descent",
        )
        success = self.case == "step"
        self.check((child < 256 - size(self.depth)) == success, "child bound")
        if success:
            self.store(24, bv(0))
            return bv(0, 32)
        return self.token

    def runtime(self, name):
        if name == PUSH:
            self.arg(0, self.ctx)
            self.arg(1, self.sp + 24)
            self.arg(2, self.sp + 20)
            self.check(self.slot(20, 32) == 0, "pending token")
            self.string(self.slot(24), b"semaprax.status.v1")
            self.domain = self.string(self.slot(32), DOMAIN)
            self.check(self.slot(40, 128) == 1 + (5 << 32) + (1 << 64), "depth status")
            self.store(20, self.token)
            return bv(1, 32)
        if name == "_snprintf":
            self.arg(0, self.sp + 24)
            self.arg(1, 1024)
            self.string(self.get(2), b"x = %lld")
            self.check(self.slot(0) == self.x, "wrong failure argument")
            self.rendered = self.sp + 24
            for k in range(24, 1048):
                self.stack.pop(k - self.frame, None)
            count = z.BitVec("count", 32)
            self.solver.add(z.ULE(count, 24))
            return count
        if name == CONTRACT:
            self.arg(0, self.ctx)
            self.arg(1, 1, 32)
            for i, s in enumerate((b"requires", b"lib.down", b"x >= 0"), 2):
                self.string(self.get(i), s)
            require(self.rendered is not None, "missing argument detail")
            self.arg(5, self.rendered)
            return self.token
        if name == "_printf":
            self.string(self.get(0), b"%lld\n")
            self.check(self.slot(0) == 0, "incorrect printed value")
        elif name == "_strcmp":
            for i in (0, 1):
                self.string(self.get(i), DOMAIN)
            return bv(0, 32)
        elif name == "_fprintf":
            self.arg(0, self.stderr)
            self.string(self.get(1), FORMAT)
            self.check(self.slot(0, 32) == 256, "incorrect reported depth")
        else:
            raise ValueError("unexpected external call")
        return z.BitVec("printed", 32)

    def call(self, target):
        require(self.frame == (2560 if self.main else 1120), "call frame size")
        name = {
            self.helper: HELPER,
            self.contract: CONTRACT,
            self.push: PUSH,
            **self.imports,
        }.get(target)
        require(
            name is not None
            and self.expected[: len(self.calls) + 1] == self.calls + [name],
            "call target or order",
        )
        self.calls.append(name)
        if not self.main:
            d = z.BitVec("depth", 32)
            self.check(
                self.depth == (d if name == PUSH else d + 1), "incorrect active depth"
            )
        ret = (
            (self.enter() if self.main else self.recurse())
            if name == HELPER
            else self.runtime(name)
        )
        for i in range(18):
            self.regs[i] = z.BitVec(f"volatile_{self.pc}_{i}", 64)
        self.regs[30] = self.slide + self.pc
        self.vec.clear()
        self.flags = None
        self.regs[0] = z.Concat(z.BitVec(f"upper_{self.pc}", 32), ret)

    def prove(self):
        self.expected = {
            "entry": [HELPER, "_printf"]
            if self.n < 255
            else [HELPER, "_strcmp", "_fprintf"],
            "base": [],
            "step": [HELPER],
            "propagate": [HELPER],
            "negative": ["_snprintf", CONTRACT],
            "ceiling": [PUSH],
        }[self.case]
        self.run()
        require(
            self.guards == 2 and self.checked and self.calls == self.expected,
            "missing call or guard",
        )
        if self.main:
            self.arg(0, 0 if self.n < 255 else 73, 32)
        else:
            success = self.case in ("step", "base")
            require(self.published == success, "publication mismatch")
            self.arg(0, 0 if success else self.token, 32)
            d = z.BitVec("depth", 32)
            self.check(self.depth == d, "unrestored depth")
            writes = [] if self.case == "ceiling" else [d + 1, d]
            require(len(self.depth_writes) == len(writes), "depth writes")
            for actual, expected in zip(self.depth_writes, writes):
                self.check(actual == expected, "incorrect depth transition")
        return dict(
            case=self.case,
            instructions=len(self.trace),
            calls=self.calls,
            solver_queries=self.queries,
        )


def verify(image, argument):
    require(type(argument) is int and 1 <= argument <= 65535, "unsupported argument")
    x = z.BitVec("x", 64)
    d = z.BitVec("depth", 32)
    left = 256 - size(d)
    admitted = z.And(z.UGE(d, 1), z.ULT(d, 256))
    cases = {
        "ceiling": d == 256,
        "negative": z.And(admitted, x < 0),
        "base": z.And(admitted, x == 0),
        "step": z.And(admitted, x > 0, x < left),
        "propagate": z.And(admitted, x > 0, x >= left),
    }
    solver = z.SolverFor("QF_BV")
    solver.set(timeout=3000)
    solver.add(z.UGE(d, 1), z.ULE(d, 256), z.Not(z.Or(*cases.values())))
    require(solver.check() == z.unsat, "incomplete partition")
    domain = None
    rows = []
    for case, pre in [*cases.items(), ("entry", z.BoolVal(True))]:
        frame = Frame(image, case, [pre], argument, domain)
        try:
            rows.append(frame.prove())
        except ValueError as exc:
            raise ValueError(f"{case} at {frame.trace[-1]:#x}: {exc}") from exc
        domain = frame.domain
    return dict(argument=argument, exit=0 if argument < 255 else 73, paths=rows)
