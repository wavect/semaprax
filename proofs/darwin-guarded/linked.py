"""One reviewed linked guarded-division entry, under the runtime contracts in README."""

import hashlib
import struct

import z3 as z
from decode import decode
from machine import Frame, PUSH, check_import
from macho import Image, require
from state import State, bv, offset, size

BASE = 1 << 32
CALL = "_guarded_call"
START = BASE + 0x4DC
END = BASE + 0x680
# The last four blocks abort on a violation of the runtime invariants.
ABORTS = BASE + 0x650
HEADER = "797846752c66e25a79dc7cb85531eb2294a3a1377793cda3fa6b90aef26e1a4b"
TABLES = "1a87270d3f507b0d59d7a566627f4944bc80d3f4734578fbbfb2c407370c9792"
BODY = "c583e0c85112df98c928891dc0327e2acfc70fb9a9b227ee2b878b1f877dc00d"
IMAGE = "b037155a927d7f0c03e429e8108bcf9d183b1f00cadcbd46324798f5490f3569"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def extract(raw):
    # The reviewed load commands fix these section mappings and table extents.
    require(
        len(raw) == 34232 and digest(raw[:1200]) == HEADER,
        "image header/layout drift",
    )
    require(digest(raw[33144:33816]) == TABLES, "link table drift")

    def symbol(i):
        require(0 <= i < 19, "symbol index")
        name, kind, section, _, address = struct.unpack_from(
            "<IBBHQ", raw, 33144 + i * 16
        )
        return (
            raw[33536 + name : 33816].split(b"\0")[0].decode("ascii"),
            kind,
            section,
            address,
        )

    funcs = {}
    for i in [0, 4, 5]:
        name, kind, section, address = symbol(i)
        require(section == 1 and kind == (14 if i == 0 else 15), "function kind")
        funcs[name] = address
    require(
        funcs == {CALL: START, "_main": END, PUSH: BASE + 0x838}, "function symbols"
    )
    indices = struct.unpack_from("<21I", raw, 33448)

    def imports(table, base, stride):
        return {symbol(i)[0]: BASE + base + k * stride for k, i in enumerate(table)}

    return Image(
        END,
        funcs,
        imports(indices[:9], 0xB08, 12),
        imports(indices[9:], 0x4000, 8),
        BASE + 0x4B0,
        BASE + 0xB08,
        raw,
        ((BASE + 0x4B0, BASE + 0xB74, 0x4B0),),
        ((BASE + 0xB80, BASE + 0xBB0, 0xB80), (BASE + 0xBB0, BASE + 0xCB8, 0xBB0)),
    )


def arms():
    a, b = z.BitVecs("a b", 64)
    depth = z.BitVec("depth", 32)
    entered = z.ULT(depth, 256)
    minimum = a == -(1 << 63)
    return (
        a,
        b,
        depth,
        {
            "depth": z.Not(entered),
            "zero": z.And(entered, b == 0),
            "overflow": z.And(entered, minimum, b == -1),
            "minimum": z.And(entered, minimum, b != 0, b != -1),
            "ordinary": z.And(entered, z.Not(minimum), b != 0),
        },
    )


class Division(State):
    slot = Frame.slot
    store = Frame.store
    arg = Frame.arg
    string = Frame.string

    def __init__(self, img, case):
        self.a, self.b, self.d0, paths = arms()
        self.depth = self.d0
        self.case = case
        self.success = case in ("zero", "minimum", "ordinary")
        self.ctx, self.out, self.records = z.BitVecs("ctx out records", 64)
        self.token = z.BitVec("token", 32)
        super().__init__(
            img,
            START,
            END,
            [
                paths[case],
                self.records != 0,
                self.token != 0,
                z.UGE(z.BitVec("sp", 64), 4096),
            ],
        )
        self.regs[:4] = [self.ctx, self.a, self.b, self.out]
        self.record = self.records + size(self.token - 1) * 0x548
        self.calls = []
        self.details = []
        self.published = False
        self.divided = False
        self.writes = []
        self.zero = check_import(img, "_bzero")

    def external(self, a, w, v):
        if offset(a, self.ctx) == 80 and w == 32:
            if v is None:
                return self.depth
            self.writes.append(v)
            self.depth = v
            return
        if offset(a, self.out) == 0 and w == 64 and v is not None:
            require(
                not self.published and (self.divided or self.case == "zero"),
                "unexpected output write",
            )
            # The store at 0x540 precedes MOV X0,X20 by one instruction.
            self.arg(20, 0, 32)
            self.check(self.depth == self.d0, "depth before output")
            self.check(
                v
                == (
                    bv(0)
                    if self.case == "zero"
                    else z.If(self.a / self.b > 3, bv(1), bv(0))
                ),
                "incorrect guarded result",
            )
            self.published = True
            return
        if self.case == "overflow" and self.calls:
            if v is None and (offset(a, self.ctx), w) == (36, 32):
                return self.token
            if v is None and (offset(a, self.ctx), w) == (24, 64):
                return self.records
            if (
                self.entails(a == self.record + 0x540)
                and w == 8
                and v is None
                and not self.details
            ):
                return bv(0, 8)
            if v is not None:
                require(len(self.details) < 5, "extra status write")
                off = (32, 40, 48, 56, 0x540)[len(self.details)]
                self.check(a == self.record + off, "detail address")
                require(w == (8 if off == 0x540 else 64), "detail width")
                if off == 56:
                    self.string(v, b"invalid division")
                else:
                    self.check(v == int(off == 0x540), "detail value")
                self.details.append(off)
                return
        addr = offset(a, self.slide)
        require(v is None and addr is not None, "unmodeled access")
        return bv(int.from_bytes(self.image.read(addr, w // 8), "little"), w)

    def call(self, target):
        require(self.frame == 96 and not self.success, "call outside failure")
        if target == self.image.symbols[PUSH]:
            require(not self.calls, "repeated push")
            self.arg(0, self.ctx)
            self.arg(1, self.sp + 16)
            self.arg(2, self.sp + 12)
            self.check(self.slot(12, 32) == 0, "token storage")
            self.string(self.slot(16), b"semaprax.status.v1")
            depth = self.case == "depth"
            self.string(
                self.slot(24),
                b"semaprax.runtime.v1" if depth else b"semaprax.arithmetic.v1",
            )
            code = {"zero": 4, "overflow": 5, "depth": 1}[self.case]
            self.check(
                self.slot(32, 128) == code + ((5 if depth else 2) << 32) + (1 << 64),
                "normalized status",
            )
            self.check(self.depth == self.d0 + int(not depth), "bad status depth")
            self.store(12, self.token)
            self.calls.append(PUSH)
        else:
            require(
                target == self.zero
                and self.calls == [PUSH]
                and self.details == [32, 40, 48, 56],
                "invalid bzero",
            )
            self.arg(0, self.record + 64)
            self.arg(1, 1024)
            self.calls.append("_bzero")
        for r in range(18):
            self.regs[r] = z.BitVec(f"after_{self.pc}_{r}", 64)
        self.regs[30] = self.slide + self.pc
        self.vec.clear()
        self.flags = None
        if target == self.image.symbols[PUSH]:
            self.regs[0] = z.Concat(z.BitVec("upper", 32), bv(1, 32))

    def prove(self):
        while True:
            pc = self.pc
            require(START <= pc < ABORTS and pc not in self.trace, "bad path")
            self.trace.append(pc)
            word = self.image.word(pc)
            self.pc += 4
            if pc == BASE + 0x574:
                # CMN X2,#1 followed by B.NE. Only Z is modeled.
                require(
                    decode(pc, word) == ("adds", 64, 31, 2, 1)
                    and decode(self.pc, self.image.word(self.pc))
                    == ("b.cond", 1, BASE + 0x630),
                    "expected CMN/B.NE",
                )
                self.flags = (self.get(2) + 1, bv(0))
            elif pc == BASE + 0x634:
                require(word == 0x9AC20C29, "expected SDIV X9,X1,X2")
                require(self.success, "unexpected division")
                x, y = self.get(1), self.get(2)
                self.check(self.depth == self.d0 + 1, "inactive frame")
                self.check(x == self.a, "dividend drift")
                self.check(y == self.b, "divisor drift")
                # SMT-LIB and A64 differ on zero. Never model this operand.
                self.check(y != 0, "zero divisor")
                self.check(z.Or(x != -(1 << 63), y != -1), "division overflow")
                self.put(9, x / y)
                self.divided = True
            elif pc == BASE + 0x63C:
                # CSET W9,GT is CSINC W9,WZR,WZR,LE after CMP X9,#3.
                require(word == 0x1A9FD7E9 and self.flags is not None, "expected CSET")
                lhs, rhs = self.flags
                self.put(9, z.If(lhs > rhs, bv(1), bv(0)))
            else:
                ins = decode(pc, word)
                if ins == ("ret", 30):
                    break
                self.step(ins)
        require(
            self.frame == 0 and self.published == self.success, "output or stack drift"
        )
        for i in range(18, 31):
            self.check(self.get(i) == self.initial[i], "register drift")
        self.check(self.depth == self.d0, "depth imbalance")
        if self.case == "depth":
            require(not self.writes, "depth writes")
        else:
            require(len(self.writes) == 2, "depth write count")
            self.check(self.writes[0] == self.d0 + 1, "admission")
        self.arg(0, 0 if self.success else self.token, 32)
        arithmetic = self.case == "overflow"
        expected = [] if self.success else [PUSH]
        if arithmetic:
            expected.append("_bzero")
        require(self.calls == expected, "calls")
        require(
            self.divided == (self.case in ("minimum", "ordinary")),
            "short-circuit division",
        )
        require(
            self.details == ([32, 40, 48, 56, 0x540] if arithmetic else []),
            "status attachment",
        )
        return dict(
            offsets=[pc - START for pc in self.trace],
            published=self.published,
            calls=self.calls,
        )


def prove(raw):
    img = extract(raw)
    paths = arms()[-1]
    solver = z.SolverFor("QF_BV")
    solver.set(timeout=3000)
    solver.add(z.Not(z.PbEq([(p, 1) for p in paths.values()], 1)))
    require(solver.check() == z.unsat, "paths not a partition")
    traces = {k: Division(img, k).prove() for k in paths}
    visited = {off for t in traces.values() for off in t["offsets"]}
    require(visited == set(range(0, ABORTS - START, 4)), "incomplete code coverage")
    require(digest(raw[START - BASE : END - BASE]) == BODY, "unreviewed entry")
    require(digest(raw) == IMAGE, "unreviewed linked image")
    return dict(entry=START, body=BODY, paths=traces, covered=len(visited))


def mutation_controls(raw):
    """Re-execute modified words after authenticating the original image only."""
    from dataclasses import replace

    img = extract(raw)
    require(digest(raw) == IMAGE, "unreviewed linked image")
    controls = []
    for name, address, mask, case, divisor, reason in (
        ("invert_zero_guard", 0x564, 1 << 24, "zero", 0, "zero divisor"),
        ("raise_threshold", 0x638, 7 << 10, "ordinary", 1, "incorrect guarded result"),
    ):
        changed = bytearray(raw)
        word = struct.unpack_from("<I", changed, address)[0]
        struct.pack_into("<I", changed, address, word ^ mask)
        mutated = replace(img, _raw=bytes(changed))
        machine = Division(mutated, case)
        machine.solver.add(machine.a == 4, machine.b == divisor)
        require(machine.solver.check() == z.sat, "empty mutation witness")
        try:
            machine.prove()
        except ValueError as exc:
            require(str(exc) == reason, f"unexpected mutation refusal: {exc}")
            controls.append(dict(name=name, args=[4, divisor], reason=reason))
        else:
            raise ValueError(f"mutation escaped semantic checks: {name}")
    return controls
