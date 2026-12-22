"""Symbolic execution of the single reviewed Darwin arm64 distance entry."""

import hashlib
import struct
import z3 as z
from decode import decode
from macho import Image, require
from machine import Frame, PUSH, check_import
from state import State, bv, offset, size

BASE = 1 << 32
CALL = "_distance_call"
START = BASE + 0x4E0
END = BASE + 0x704
# Pinned Mach-O header/load command layout and raw nlist, indirect and
# string tables. The solver still checks executed instructions and data.
HEADER = "4c3aca9e8f9b86ea41143981221ceb8feea617c6b4960d2b88a0474b61096d73"
TABLES = "ac04fa02f8c608a38e5ce91ac88ac5f533f198cf961f948fa0733726f9289945"
BODY = "5eebf115824698c2c7e8f268526df739781183ebd8bf8aa7aa24a84e1ac65aa5"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def extract(raw):
    require(
        len(raw) == 34184 and digest(raw[:1200]) == HEADER, "image header/layout drift"
    )
    require(digest(raw[33128:33768]) == TABLES, "link table drift")

    def symbol(i):
        require(0 <= i < 18, "symbol index")
        name, kind, section, _, address = struct.unpack_from(
            "<IBBHQ", raw, 33128 + i * 16
        )
        return (
            raw[33496 + name : 33768].split(b"\0")[0].decode("ascii"),
            kind,
            section,
            address,
        )

    funcs = {}
    for i in [0, 4, 5]:
        name, kind, section, address = symbol(i)
        require(section == 1 and kind == (14 if i == 0 else 15), "unexpected function")
        funcs[name] = address
    require(
        funcs == {CALL: START, "_main": END, PUSH: BASE + 0x898}, "bad function symbols"
    )
    indices = struct.unpack_from("<19I", raw, 33416)

    def imports(table, base, stride):
        return {symbol(i)[0]: BASE + base + k * stride for k, i in enumerate(table)}

    return Image(
        END,
        funcs,
        imports(indices[:8], 0xB68, 12),
        imports(indices[8:], 0x4000, 8),
        BASE + 0x4B0,
        BASE + 0xB68,
        raw,
        ((BASE + 0x4B0, BASE + 0xBC8, 0x4B0),),
        ((BASE + 0xBD0, BASE + 0xD2E, 0xBD0),),
    )


def arms():
    a, b = z.BitVecs("a b", 64)
    depth = z.BitVec("depth", 32)
    difference = z.SignExt(1, a) - z.SignExt(1, b)
    lo = -(1 << 63)
    hi = (1 << 63) - 1
    return (
        a,
        b,
        depth,
        difference,
        {
            "depth": z.UGE(depth, 256),
            "sub": z.And(z.ULT(depth, 256), z.Or(difference < lo, difference > hi)),
            "neg": z.And(z.ULT(depth, 256), difference == lo),
            "negative": z.And(z.ULT(depth, 256), difference > lo, difference < 0),
            "nonnegative": z.And(z.ULT(depth, 256), difference >= 0, difference <= hi),
        },
    )


class Distance(State):
    slot = Frame.slot
    store = Frame.store
    arg = Frame.arg
    string = Frame.string

    def __init__(self, img, case):
        a, b, self.d0, self.difference, paths = arms()
        self.depth = self.d0
        self.case = case
        self.success = case in ("negative", "nonnegative")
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
        self.regs[:4] = [self.ctx, a, b, self.out]
        self.record = self.records + size(self.token - 1) * 0x548
        self.calls = []
        self.details = []
        self.published = False
        self.flags_v = None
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
            require(self.success and not self.published, "unexpected output write")
            self.arg(0, 0, 32)
            self.check(self.depth == self.d0, "depth before output")
            self.check(
                z.SignExt(1, v)
                == z.If(self.difference < 0, -self.difference, self.difference),
                "incorrect distance",
            )
            self.published = True
            return
        if self.case in ("sub", "neg") and self.calls:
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
                    self.string(
                        v,
                        b"subtraction overflow"
                        if self.case == "sub"
                        else b"negation overflow",
                    )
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
            code = {"sub": 2, "neg": 8, "depth": 1}[self.case]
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
        for _ in range(140):
            pc = self.pc
            require(START <= pc < END and pc not in self.trace, "bad path")
            self.trace.append(pc)
            word = self.image.word(pc)
            self.pc += 4
            if pc == BASE + 0x56C:
                require(word == 0xEB020028, "expected SUBS X8,X1,X2")
                a, b = self.get(1), self.get(2)
                self.put(8, a - b)
                self.flags_v = z.And((a < 0) != (b < 0), (a < 0) != ((a - b) < 0))
                self.flags = None
            elif pc == BASE + 0x570:
                require(
                    decode(pc, word) == ("b.cond", 7, BASE + 0x61C)
                    and self.flags_v is not None,
                    "expected B.VC",
                )
                self.branch(z.Not(self.flags_v), BASE + 0x61C)
            elif pc == BASE + 0x6C8:
                require(word == 0xCB0803E8, "expected NEG X8,X8")
                self.put(8, -self.get(8))
            else:
                ins = decode(pc, word)
                if ins == ("ret", 30):
                    break
                self.step(ins)
        else:
            raise ValueError("no RET")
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
        require(
            self.calls
            == (
                []
                if self.success
                else [PUSH]
                if self.case == "depth"
                else [PUSH, "_bzero"]
            ),
            "calls",
        )
        require(
            self.details
            == ([32, 40, 48, 56, 0x540] if self.case in ("sub", "neg") else []),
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
    traces = {k: Distance(img, k).prove() for k in paths}
    require(digest(raw[START - BASE : END - BASE]) == BODY, "unreviewed entry")
    return dict(entry=START, body=BODY, paths=traces)
