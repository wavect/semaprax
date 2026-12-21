"""Strict decoder for a closed scalar-export Wasm envelope and expression."""

OPS = {0x51: "eq", 0x52: "ne", 0x53: "lt", 0x55: "gt", 0x57: "le", 0x59: "ge"}
FLIP = {"eq": "ne", "ne": "eq", "lt": "ge", "ge": "lt", "gt": "le", "le": "gt"}
TYPES = bytes.fromhex("04 60 02 7e7e 01 7e 60 01 7e 01 7e 60 01 7f 00 60 00 01 7e")
FUNCS = bytes.fromhex("03 00 03 00")
GLOBALS = bytes.fromhex("01 7f 01 41 00 0b")
EXPORT = b"spx_scalar_6170702e73656c656374"
PRE = bytes.fromhex(
    "01 01 7e 23 00 41 01 6a 24 00 23 00 41 80 02 4b 04 40 41 12 10 06 00 0b"
)
POST = bytes.fromhex("21 02 23 00 41 01 6b 24 00 20 02 0b")
WRAPPER = bytes.fromhex("00 41 00 24 00 20 00 20 01 10 07 0b")


def need(ok, message):
    if not ok:
        raise ValueError(message)


def uleb_encode(n):
    out = bytearray()
    while True:
        b = n & 127
        n >>= 7
        out.append(b | (128 if n else 0))
        if not n:
            return bytes(out)


class Reader:
    def __init__(self, data):
        self.data, self.pos = data, 0

    def take(self, n):
        need(type(n) is int and n >= 0 and self.pos + n <= len(self.data), "truncated")
        b = self.data[self.pos : self.pos + n]
        self.pos += n
        return b

    def byte(self):
        return self.take(1)[0]

    def uleb(self):
        start, value = self.pos, 0
        for i in range(5):
            b = self.byte()
            value |= (b & 127) << (7 * i)
            if not b & 128:
                need(
                    value <= 0xFFFFFFFF
                    and self.data[start : self.pos] == uleb_encode(value),
                    "noncanonical LEB",
                )
                return value
        raise ValueError("oversize LEB")

    def done(self):
        need(self.pos == len(self.data), "trailing bytes")


def string(b):
    return uleb_encode(len(b)) + b


def imports():
    names = (b"add", b"sub", b"mul", b"div", b"rem", b"neg", b"contract_fail")
    return b"\x07" + b"".join(
        string(b"env") + string(b"spx_" + name) + bytes([0, ty])
        for name, ty in zip(names, (0, 0, 0, 0, 0, 1, 2), strict=True)
    )


def module(raw):
    need(len(raw) <= 1 << 20 and raw.startswith(b"\0asm\x01\0\0\0"), "header")
    r = Reader(raw[8:])
    sections = {}
    for tag in (1, 2, 3, 6, 7, 10):
        need(r.byte() == tag, "section order")
        sections[tag] = r.take(r.uleb())
    r.done()
    need(
        sections[1] == TYPES
        and sections[2] == imports()
        and sections[3] == FUNCS
        and sections[6] == GLOBALS
        and sections[7] == b"\x01" + string(EXPORT) + b"\x00\x09",
        "envelope",
    )
    code = Reader(sections[10])
    need(code.uleb() == 3, "code count")
    bodies = [code.take(code.uleb()) for _ in range(3)]
    code.done()
    need(bodies[2] == WRAPPER, "export wrapper")
    helper = bodies[0]
    need(
        helper.startswith(PRE)
        and helper.endswith(POST)
        and len(helper) > len(PRE) + len(POST),
        "helper envelope",
    )
    body = helper[len(PRE) : -len(POST)]
    need(len(body) <= 512, "expression byte budget")
    return body


def expression(raw):
    r = Reader(raw)
    count = 0

    def parse(stack, terminators, depth):
        nonlocal count
        need(depth <= 32, "nesting")
        while r.pos < len(r.data):
            op = r.byte()
            if op in terminators:
                return op, stack
            count += 1
            need(count <= 128, "instruction budget")
            if op == 0x20:
                idx = r.uleb()
                need(idx in (0, 1), "local index")
                stack.append(("arg", idx))
            elif op == 0x42:
                imm = r.byte()
                need(imm < 64, "only canonical single-byte nonnegative i64 constants")
                stack.append(("lit", imm))
            elif op in OPS:
                need(len(stack) >= 2, "comparison stack")
                b, a = stack.pop(), stack.pop()
                need(a[0] != "cmp" and b[0] != "cmp", "comparison operand")
                stack.append(("cmp", OPS[op], a, b))
            elif op == 0x04:
                need(
                    r.byte() == 0x7E and stack and stack[-1][0] == "cmp", "if signature"
                )
                cond = stack.pop()
                base = list(stack)
                term, yes = parse(list(base), {0x05}, depth + 1)
                need(
                    term == 0x05
                    and len(yes) == len(base) + 1
                    and yes[:-1] == base
                    and yes[-1][0] != "cmp",
                    "then stack",
                )
                term, no = parse(list(base), {0x0B}, depth + 1)
                need(
                    term == 0x0B
                    and len(no) == len(base) + 1
                    and no[:-1] == base
                    and no[-1][0] != "cmp",
                    "else stack",
                )
                stack = base + [("choose", cond[1], cond[2], cond[3], yes[-1], no[-1])]
            else:
                raise ValueError(f"unsupported expression opcode {op:02x}")
        need(not terminators, "unterminated if")
        return None, stack

    _, stack = parse([], set(), 0)
    r.done()
    need(len(stack) == 1 and stack[0][0] != "cmp", "final stack")
    return stack[0]


def lean(tree):
    if tree[0] == "arg":
        return "WasmSelect.Expr.arg " + ("true" if tree[1] else "false")
    if tree[0] == "lit":
        return f"(WasmSelect.Expr.literal {tree[1]})"
    need(tree[0] == "choose", "not an expression")
    return (
        f"(WasmSelect.Expr.choose WasmSelect.Op.{tree[1]} "
        + " ".join("(" + lean(x) + ")" for x in tree[2:])
        + ")"
    )


def mutate(tree):
    need(tree[0] == "choose", "no root conditional")
    return ("choose", FLIP[tree[1]], *tree[2:])


def encode(tree):
    if tree[0] == "arg":
        need(tree[1] in (0, 1), "arg")
        return bytes([0x20, tree[1]])
    if tree[0] == "lit":
        need(type(tree[1]) is int and 0 <= tree[1] < 64, "literal")
        return bytes([0x42, tree[1]])
    need(tree[0] == "choose", "not an expression")
    inverse = {v: k for k, v in OPS.items()}
    return (
        encode(tree[2])
        + encode(tree[3])
        + bytes([inverse[tree[1]], 0x04, 0x7E])
        + encode(tree[4])
        + b"\x05"
        + encode(tree[5])
        + b"\x0b"
    )


def symbolic(tree, x, y):
    import z3

    if tree[0] == "arg":
        return (x, y)[tree[1]]
    if tree[0] == "lit":
        return z3.BitVecVal(tree[1], 64)
    need(tree[0] == "choose", "not an expression")
    a, b, yes, no = (symbolic(child, x, y) for child in tree[2:])
    cond = {
        "lt": lambda: a < b,
        "gt": lambda: a > b,
        "le": lambda: a <= b,
        "ge": lambda: a >= b,
        "eq": lambda: a == b,
        "ne": lambda: a != b,
    }[tree[1]]()
    return z3.If(cond, yes, no)
