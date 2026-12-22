"""Compile a closed pattern language to a total DFA over Unicode scalars."""

from dataclasses import dataclass
from string import hexdigits

from admission import Refusal, expect

MAX_BYTES = 256
MAX_DEPTH = 16
MAX_REPEAT = 32
MAX_NFA = 256
MAX_EDGES = 512
MAX_DFA = 64
MAX_TRANSITIONS = 512
LAST = 0x10FFFF
DIGITS = (ord("0"), ord("9"))
CONTROLS = {"f": "\f", "n": "\n", "r": "\r", "t": "\t", "v": "\v"}


def complement(intervals):
    start = 0
    for low, high in sorted(intervals):
        if low > start:
            yield start, low - 1
        start = max(start, high + 1)
    if start <= LAST:
        yield start, LAST


DOT = tuple(complement((c, c) for c in (10, 13, 0x2028, 0x2029)))


class Parser:
    def __init__(self, text, path):
        self.text = text
        self.path = path
        self.index = 0

    def take(self, token):
        if self.text.startswith(token, self.index):
            self.index += len(token)
            return True
        return False

    def char(self):
        expect(self.index < len(self.text), "pattern-syntax", self.path)
        self.index += 1
        return self.text[self.index - 1]

    def literal(self, in_class=False):
        if not self.take("\\"):
            return ord(self.char())
        ch = self.char()
        if ch in r"^$\.*+?()[]{}|/" or (in_class and ch == "-"):
            return ord(ch)
        if ch in CONTROLS:
            return ord(CONTROLS[ch])
        if ch == "d":
            return DIGITS
        if ch in "ux":
            digits = "".join(self.char() for _ in range(4 if ch == "u" else 2))
            expect(all(c in hexdigits for c in digits), "pattern-syntax", self.path)
            scalar = int(digits, 16)
            expect(not 0xD800 <= scalar <= 0xDFFF, "pattern-unsupported", self.path)
            return scalar
        raise Refusal("pattern-unsupported", self.path)

    def character_class(self):
        negative = self.take("^")
        intervals = []
        while not self.take("]"):
            expect(
                not self.text.startswith(("[", "&&", "--", "~~", "||"), self.index),
                "pattern-unsupported",
                self.path,
            )
            first = self.literal(True)
            if not self.text.startswith("-]", self.index) and self.take("-"):
                last = self.literal(True)
                expect(
                    type(first) is int and type(last) is int,
                    "pattern-unsupported",
                    self.path,
                )
                expect(first <= last, "pattern-syntax", self.path)
                intervals.append((first, last))
            else:
                intervals.append(first if first == DIGITS else (first, first))
        expect(intervals, "pattern-syntax", self.path)
        return tuple(complement(intervals)) if negative else tuple(intervals)

    def atom(self, depth):
        if self.take("("):
            expect(depth < MAX_DEPTH, "pattern-limit", self.path)
            self.take("?:")
            expect(not self.take("?"), "pattern-unsupported", self.path)
            inner = self.expression(depth + 1)
            expect(self.take(")"), "pattern-syntax", self.path)
            return inner
        if self.take(r"\p{L}"):
            return ("letter",)
        if self.take("["):
            return ("set", self.character_class())
        if self.take("."):
            return ("set", DOT)
        expect(self.text[self.index] not in "{}]*+?", "pattern-syntax", self.path)
        literal = self.literal()
        return ("set", (literal if literal == DIGITS else (literal, literal),))

    def count(self):
        start = self.index
        while self.index < len(self.text) and "0" <= self.text[self.index] <= "9":
            self.index += 1
        expect(self.index > start, "pattern-syntax", self.path)
        count = int(self.text[start : self.index])
        expect(count <= MAX_REPEAT, "pattern-limit", self.path)
        return count

    def piece(self, depth):
        for anchor in "^$":
            if self.take(anchor):
                return (anchor,)
        atom = self.atom(depth)
        if self.take("*"):
            return ("repeat", atom, 0, None)
        if self.take("+"):
            return ("repeat", atom, 1, None)
        if self.take("?"):
            return ("repeat", atom, 0, 1)
        if self.take("{"):
            low = high = self.count()
            if self.take(","):
                if self.take("}"):
                    return ("repeat", atom, low, None)
                high = self.count()
            expect(self.take("}") and low <= high, "pattern-syntax", self.path)
            return ("repeat", atom, low, high)
        return atom

    def expression(self, depth=0):
        branches = []
        while True:
            parts = []
            while self.index < len(self.text) and self.text[self.index] not in ")|":
                parts.append(self.piece(depth))
            branches.append(("seq", parts))
            if not self.take("|"):
                return ("alt", branches)


@dataclass(frozen=True)
class Machine:
    # Each row partitions 0..LAST by ascending inclusive upper bounds.
    rows: tuple[tuple[tuple[int, int], ...], ...]
    accept: tuple[int, ...]
    letters: bool


class NFA:
    def __init__(self, path):
        self.path = path
        self.edges = []
        self.remaining = MAX_EDGES
        self.letters = False

    def state(self):
        expect(len(self.edges) < MAX_NFA, "pattern-limit", self.path)
        self.edges.append([])
        return len(self.edges) - 1

    def link(self, start, end, label=""):
        # Empty string is epsilon, ^ and $ are boundary assertions.
        # Each consuming edge has one inclusive interval as its label.
        expect(self.remaining > 0, "pattern-limit", self.path)
        self.remaining -= 1
        self.edges[start].append((label, end))

    def build(self, node, start):
        end = self.state()
        op = node[0]
        if op == "set":
            for interval in node[1]:
                self.link(start, end, interval)
        elif op == "letter":
            self.letters = True
            self.link(start, end, op)
        elif op in ("^", "$"):
            self.link(start, end, op)
        elif op == "seq":
            for part in node[1]:
                start = self.build(part, start)
            self.link(start, end)
        elif op == "alt":
            for branch in node[1]:
                # Isolate a branch's loops from its siblings.
                entry = self.state()
                self.link(start, entry)
                self.link(self.build(branch, entry), end)
        else:
            _, child, low, high = node
            for _ in range(low):
                start = self.build(child, start)
            if high is None:
                self.link(self.build(child, start), start)
            else:
                for _ in range(high - low):
                    self.link(start, end)
                    start = self.build(child, start)
            self.link(start, end)
        return end

    def closure(self, states, beginning=False, ending=False):
        pending = list(states)
        seen = set(pending)
        while pending:
            for label, dst in self.edges[pending.pop()]:
                if dst not in seen and (
                    label == ""
                    or (beginning and label == "^")
                    or (ending and label == "$")
                ):
                    seen.add(dst)
                    pending.append(dst)
        return frozenset(seen)

    def determinize(self, tree):
        # The start loop considers every substring in parallel. The final
        # loop preserves a successful match while consuming any suffix.
        start = self.state()
        end = self.build(tree, start)
        self.link(start, start, (0, LAST))
        self.link(end, end, (0, LAST))
        initial = (self.closure([start], beginning=True), True)
        queue = [initial]
        numbers = {initial: 0}
        rows, accept = [], []
        remaining = MAX_TRANSITIONS
        for states, beginning in queue:
            if end in self.closure(states, beginning, ending=True):
                accept.append(len(rows))
            edges = [
                (*label, dst)
                for state in states
                for label, dst in self.edges[state]
                if isinstance(label, tuple)
            ]
            if self.letters:
                # A second copy of the alphabet represents letter scalars.
                # Ordinary ranges apply in both copies. Only the classifier
                # selects which copy a decoded scalar can actually reach.
                span = LAST + 1
                edges += [(lo + span, hi + span, dst) for lo, hi, dst in edges]
                edges.extend(
                    (span, span + LAST, dst)
                    for state in states
                    for label, dst in self.edges[state]
                    if label == "letter"
                )
            # Destination sets only change at an interval boundary.
            cuts = sorted({n for lo, hi, _ in edges for n in (lo, hi + 1)})
            row = []
            for low, stop in zip(cuts, cuts[1:]):
                targets = {dst for a, b, dst in edges if a <= low <= b}
                # Once matched, discard all other partial matches.
                reached = self.closure(targets)
                key = (frozenset([end]) if end in reached else reached, False)
                if key not in numbers:
                    expect(len(queue) < MAX_DFA, "pattern-limit", self.path)
                    numbers[key] = len(queue)
                    queue.append(key)
                dst = numbers[key]
                if row and row[-1][1] == dst:
                    row[-1] = (stop - 1, dst)
                else:
                    expect(remaining > 0, "pattern-limit", self.path)
                    remaining -= 1
                    row.append((stop - 1, dst))
            rows.append(tuple(row))
        return Machine(tuple(rows), tuple(accept), self.letters)


def compile_pattern(text, path):
    expect(type(text) is str, "pattern-type", path)
    expect(len(text) <= MAX_BYTES, "pattern-limit", path)
    expect(not any(0xD800 <= ord(c) <= 0xDFFF for c in text), "pattern-syntax", path)
    expect(len(text.encode()) <= MAX_BYTES, "pattern-limit", path)
    parser = Parser(text, path)
    tree = parser.expression()
    expect(parser.index == len(text), "pattern-syntax", path)
    return NFA(path).determinize(tree)


def decision(row):
    """Balanced comparisons keep expression nesting below the parser limit."""
    if len(row) == 1:
        return str(row[0][1])
    mid = len(row) // 2
    return (
        f"if scalar <= {row[mid - 1][0]} {{ {decision(row[:mid])} }}"
        f" else {{ {decision(row[mid:])} }}"
    )


def emit_pattern(machine, name, gen):
    query, utf8 = "std.data.json.query", "std.data.json.utf8"
    gen.use("value_end", "std.data.json.scan")
    gen.use("token_end", query)
    gen.use("sequence_end", utf8)
    gen.alias("escaped_scalar", query, "scalar_at")
    gen.alias("plain_scalar", utf8, "scalar_at")
    blocks = []
    symbol = "scalar"
    if machine.letters:
        symbol = "letter_symbol(scalar)"
        if not getattr(gen, "letters_emitted", False):
            from letters import classifier

            blocks.extend(classifier())
            gen.letters_emitted = True
    groups = {}
    for index, row in enumerate(machine.rows):
        groups.setdefault(row, []).append(str(index))
    arms = " ".join(
        f"{' | '.join(indices)} => {decision(row)}," for row, indices in groups.items()
    )
    accepted = " | ".join(map(str, machine.accept))
    result = (
        f"match state {{ {accepted} => true, _ => false, }}" if accepted else "false"
    )
    return blocks + [
        f"""@id("schema.generated.{name}_step")
fn {name}_step(state: i64, scalar: i64) -> i64
{{
    match state {{ {arms} _ => 0, }}
}}""",
        f"""@id("schema.generated.{name}")
fn {name}(input: borrow Slice<u8>, pos: usize) -> bool
{{
    let stop = value_end(input, pos, 32usize) - 1usize;
    let mut cursor = pos + 1usize;
    let mut state = 0;
    while cursor < stop {{
        let escaped = match byte_get(input, cursor) {{ Option::Some {{ value: byte }} => byte == 92u8, Option::None {{}} => false, }};
        let scalar = if escaped {{ escaped_scalar(input, cursor) }} else {{ plain_scalar(input, cursor) }};
        state = {name}_step(state, {symbol});
        cursor = if escaped {{ token_end(input, cursor) }} else {{ sequence_end(input, cursor) }};
        cursor < stop
    }}
    {result}
}}""",
    ]
