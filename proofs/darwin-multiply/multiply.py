"""One reviewed linked multiply entry, under the runtime contracts in README."""

import struct

import z3 as z
from decode import decode
from linked import digest
from machine import Frame, PUSH, check_import
from macho import Image, require
from state import State, bv, offset, size

BASE = 1 << 32
CALL = "_multiply_call"
START = BASE + 0x4E0
END = BASE + 0x664
# The last four blocks abort on a violation of the runtime invariants.
ABORTS = BASE + 0x634
HEADER = "3fca584fc8c592e00213a11d276918488ee79dabb2bb24ed1730d239d07156a5"
TABLES = "a19aa381e7b0e1938b18d9b816a22d2a42d607b407361f06166970133d0253ed"
BODY = "a78f69cd6808e3013d0196737abb959fd17e76d2a257a38880277ed296633039"
IMAGE = "1741d0e5f619cbae8e9274784c78386b065e21e6952095d0ba6ec767b1029d32"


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
        funcs == {CALL: START, "_main": END, PUSH: BASE + 0x81C}, "function symbols"
    )
    indices = struct.unpack_from("<21I", raw, 33448)

    def imports(table, base, stride):
        return {symbol(i)[0]: BASE + base + k * stride for k, i in enumerate(table)}

    return Image(
        END,
        funcs,
        imports(indices[:9], 0xAEC, 12),
        imports(indices[9:], 0x4000, 8),
        BASE + 0x4B0,
        BASE + 0xAEC,
        raw,
        ((BASE + 0x4B0, BASE + 0xB58, 0x4B0),),
        ((BASE + 0xB60, BASE + 0xC9F, 0xB60),),
    )


def low(p):
    return z.Extract(63, 0, p)


def arms():
    # Universal over-approximation: prove the control flow for *any* wide
    # product. Instantiate with Multiply.wide only after checking both words
    # read precisely the original signed operands. Each actual pair is covered.
    product = z.BitVec("product", 128)
    depth = z.BitVec("depth", 32)
    entered = z.ULT(depth, 256)
    fits = z.SignExt(64, low(product)) == product
    return (
        product,
        depth,
        {
            "depth": z.Not(entered),
            "overflow": z.And(entered, z.Not(fits)),
            "success": z.And(entered, fits),
        },
    )


class Multiply(State):
    slot = Frame.slot
    store = Frame.store
    arg = Frame.arg
    string = Frame.string

    def __init__(self, img, case):
        self.a, self.b = z.BitVecs("a b", 64)
        self.product, self.d0, paths = arms()
        self.depth = self.d0
        self.case = case
        self.success = case == "success"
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
        self.parts = []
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
                self.success and self.parts == [8, 10] and not self.published,
                "unexpected output write",
            )
            self.arg(20, 0, 32)
            self.check(self.depth == self.d0, "depth before output")
            self.check(v == low(self.product), "wrong product")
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
                    self.string(v, b"multiplication overflow")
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
            code = 1 if depth else 3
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
            if pc in (BASE + 0x568, BASE + 0x56C):
                # MUL and SMULH read X1,X2. They emit the low and high
                # halves of precisely the same signed 128-bit product.
                self.check(self.depth == self.d0 + 1, "inactive frame")
                self.check(self.get(1) == self.a, "left operand drift")
                self.check(self.get(2) == self.b, "right operand drift")
                if pc == BASE + 0x568:
                    require(word == 0x9B027C28, "expected MUL X8,X1,X2")
                    self.put(8, low(self.product))
                    self.parts.append(8)
                else:
                    require(word == 0x9B427C2A, "expected SMULH X10,X1,X2")
                    self.put(10, z.Extract(127, 64, self.product))
                    self.parts.append(10)
            elif pc == BASE + 0x570:
                require(
                    word == 0xEB88FD5F
                    and self.parts == [8, 10]
                    and decode(self.pc, self.image.word(self.pc))
                    == ("b.cond", 0, BASE + 0x620),
                    "expected CMP X10,X8,ASR #63 and B.EQ",
                )
                # Only the Z bit is consumed by the adjacent branch.
                self.flags = (self.get(10), self.get(8) >> 63)
            else:
                ins = decode(pc, word)
                if ins == ("ret", 30):
                    break
                self.step(ins)
        require(
            self.frame == 0
            and self.published == self.success
            and self.parts == ([] if self.case == "depth" else [8, 10]),
            "output or stack drift",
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
    traces = {k: Multiply(img, k).prove() for k in paths}
    visited = {off for t in traces.values() for off in t["offsets"]}
    require(visited == set(range(0, ABORTS - START, 4)), "incomplete code coverage")
    require(digest(raw[START - BASE : END - BASE]) == BODY, "unreviewed entry")
    require(digest(raw) == IMAGE, "unreviewed linked image")
    return dict(entry=START, body=BODY, paths=traces, covered=len(visited))
