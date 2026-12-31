"""One solver character per UTF-8 byte, including zero and backslash."""

from dataclasses import dataclass

import z3

from regression import require


def encode(value):
    # Stay outside Z3's ASCII escape syntax, including literal backslash-u.
    return z3.StringVal("".join(chr(256 + b) for b in value.encode("utf-8")))


def valid_utf8():
    """Canonical UTF-8 only. Exclude overlong sequences, surrogates and > U+10FFFF."""

    def span(lo, hi):
        return z3.Range(chr(256 + lo), chr(256 + hi))

    tail = span(0x80, 0xBF)
    return z3.Star(
        z3.Union(
            span(0, 0x7F),
            z3.Concat(span(0xC2, 0xDF), tail),
            z3.Concat(span(0xE0, 0xE0), span(0xA0, 0xBF), tail),
            z3.Concat(span(0xE1, 0xEC), tail, tail),
            z3.Concat(span(0xED, 0xED), span(0x80, 0x9F), tail),
            z3.Concat(span(0xEE, 0xEF), tail, tail),
            z3.Concat(span(0xF0, 0xF0), span(0x90, 0xBF), tail, tail),
            z3.Concat(span(0xF1, 0xF3), tail, tail, tail),
            z3.Concat(span(0xF4, 0xF4), span(0x80, 0x8F), tail, tail),
        )
    )


def decode(value, maximum):
    length = z3.simplify(z3.Length(value))
    if not z3.is_int_value(length) or not 0 <= length.as_long() <= maximum:
        return None
    data = bytearray()
    for i in range(length.as_long()):
        code = z3.simplify(z3.StrToCode(z3.SubString(value, i, 1)))
        if not z3.is_int_value(code) or not 256 <= code.as_long() < 512:
            return None
        data.append(code.as_long() - 256)
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


@dataclass(frozen=True)
class Field:
    length: object
    data: object
    choices: list

    def literal(self, value):
        require(
            isinstance(value, str) and value in self.choices,
            "unsupported dynamic text pattern",
        )
        return encode(value)

    def starts(self, value):
        return z3.PrefixOf(self.literal(value), self.data)

    def contains(self, value):
        return z3.Contains(self.data, self.literal(value))

    def ends(self, value):
        return z3.SuffixOf(self.literal(value), self.data)


TEXT_LIMIT = 16_777_216
OPERATIONS = {
    "core.string.concat",
    "core.string.contains",
    "core.string.find",
    "core.string.slice",
    "core.str.char-at",
}


def needs_bytes(node, nodes):
    """Keep the original prefix abstraction for simple literal comparisons."""
    pending = [node["body"], node["requires_graph"], node["ensures_graph"]]
    while pending:
        item = pending.pop()
        if isinstance(item, list):
            pending.extend(item)
        elif isinstance(item, dict):
            if item.get("kind") == "binary" and item["op"] in ("==", "!="):
                left, right = item["left"], item["right"]
                if left["type_id"] == "string" and (left["kind"] == "string") == (
                    right["kind"] == "string"
                ):
                    return True
            if item.get("kind") == "call":
                key = item["callee"]
                if (
                    key.endswith(".string_scalar_at")
                    or (key in OPERATIONS and key not in nodes)
                    or (key.endswith(".string_ends_with") and len(item["args"]) == 2)
                ):
                    return True
            pending.extend(item.values())
    return False


def field(value, choices):
    if isinstance(value, Field):
        return value
    require(isinstance(value, str) and value in choices, "unsupported computed text")
    return Field(z3.IntVal(len(value.encode())), encode(value), choices)


def integer_facts(expr):
    """Forget sequence constraints, never strengthen the path to a join."""
    if z3.is_and(expr):
        for part in expr.children():
            yield from integer_facts(part)
        return
    pending = [expr]
    seen = set()
    while pending:
        term = pending.pop()
        if term.get_id() in seen:
            continue
        seen.add(term.get_id())
        if not (z3.is_bool(term) or z3.is_int(term)):
            return
        pending.extend(term.children())
    yield expr


def join(left, right, path, facts):
    # Prove the runtime limit before constructing a symbolic concatenation.
    # Asking a sequence solver for a 16 MiB witness would exceed replay bounds.
    import body_proof

    size = z3.simplify(left.length + right.length)
    test = z3.simplify(size > TEXT_LIMIT)
    if not z3.is_false(test):
        solver = z3.Tactic("smt").solver()
        solver.set(
            timeout=body_proof.TIMEOUT_MS,
            rlimit=body_proof.RESOURCE_LIMIT,
            random_seed=0,
        )
        for condition in [*facts, path, test]:
            solver.add(*integer_facts(condition))
        require(solver.check() == z3.unsat, "unsupported unproved text length limit")
    return Field(size, z3.Concat(left.data, right.data), left.choices)


def byte_in(text, index, low, high):
    return z3.InRe(
        z3.SubString(text.data, index, 1), z3.Range(chr(256 + low), chr(256 + high))
    )


def boundary(text, index):
    # Callers check the range first. Neither endpoint can split a scalar.
    if z3.is_true(z3.simplify(z3.Or(index == 0, index == text.length))):
        return z3.BoolVal(True)
    return z3.Not(byte_in(text, index, 0x80, 0xBF))


def character(text, index):
    width = z3.If(
        byte_in(text, index, 0, 0x7F),
        1,
        z3.If(
            byte_in(text, index, 0xC2, 0xDF),
            2,
            z3.If(byte_in(text, index, 0xE0, 0xEF), 3, 4),
        ),
    )
    return z3.SubString(text.data, index, width)


def under_guard(text, path):
    """Use a literal equality that must hold on this path, never a disjunct."""
    pending = [path]
    while pending:
        condition = pending.pop()
        if z3.is_and(condition):
            pending.extend(condition.children())
        elif z3.is_eq(condition):
            a, b = condition.children()
            for field_value, literal in ((a, b), (b, a)):
                if z3.eq(field_value, text.data) and z3.is_string_value(literal):
                    return Field(z3.simplify(z3.Length(literal)), literal, text.choices)
    return text


def covered(text, path, *, end=None, search=None):
    """Use a known valid prefix only when it determines the entire observation."""
    pending = [path]
    while pending:
        condition = pending.pop()
        if z3.is_and(condition):
            pending.extend(condition.children())
        elif z3.is_app_of(condition, z3.Z3_OP_SEQ_PREFIX):
            prefix, data = condition.children()
            if not z3.eq(data, text.data) or not z3.is_string_value(prefix):
                continue
            size = z3.simplify(z3.Length(prefix))
            if search is not None:
                needle, start = search
                # A hit wholly inside the prefix precedes every hit
                # crossing its end. Absence says nothing about the tail.
                enough = z3.IndexOf(prefix, needle, start) >= 0
            else:
                enough = end <= size
            if z3.is_true(z3.simplify(enough)):
                return Field(size, prefix, text.choices)
    return text
