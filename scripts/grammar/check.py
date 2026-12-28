#!/usr/bin/env python3
"""Recognize `.spx` files with `semaprax.ebnf`, and write it as GBNF.

  check.py --gbnf            rewrite semaprax.gbnf
  check.py FILE...           print each rejected file and where it stopped
"""

import pathlib
import re
import sys

import derive

HERE = pathlib.Path(__file__).resolve().parent
# Rust char::is_whitespace uses the Unicode White_Space property. Python's
# \s also matches U+001C through U+001F. Keep the escapes in the class so
# llama.cpp and the character reader both see one ASCII grammar line.
SPACE = r"[\u0009-\u000D \u0085\u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000]"
# A separator joins two nonempty digit runs in the same radix.
RADICES = (("0x", "[0-9a-fA-F]"), ("0o", "[0-7]"), ("0b", "[01]"), ("", "[0-9]"))
INTEGER_SUFFIXES = ("usize", "i32", "u32", "u8")
INTEGER = "|".join(f"{prefix}{digit}+(?:_{digit}+)*" for prefix, digit in RADICES)

# One to three hex digits always fit. Four significant positions exclude
# D800..DFFF even after padding. Higher planes have prefix 1..F or 10.
HEX = "[0-9a-fA-F]"
BMP = rf"(?:[0-9a-cA-Ce-fE-F]{HEX}|[dD][0-7]){HEX}{HEX}"
SCALAR = rf"(?:{HEX}{{1,3}}|0{{0,2}}{BMP}|(?:0?[1-9a-fA-F]|10){HEX}{{4}})"
UNICODE = r"\\u\{" + SCALAR + r"\}"

NAMED = {
    "IDENT": r"[A-Za-z_][A-Za-z0-9_]*",
    "FLOAT": r"[0-9]+(\.[0-9]+([eE][+-]?[0-9]+)?|[eE][+-]?[0-9]+)(f32|f64)?",
    "INT": rf"(?:{INTEGER})({'|'.join(INTEGER_SUFFIXES)})?",
    # The escapes of the lexer and no other; a text may span lines.
    "STRING": rf'"(\\[nrt"\'\\]|{UNICODE}|[^"\\])*"',
    "CHAR": rf"'({UNICODE}|\\[nrt0'\\]|[^'\\\n])'",
}
META = re.compile(r"'(?:[^']+)'|[A-Za-z_]+|[()|?*:]")


def rules():
    """Each rule as a tree of ("alt"|"seq"|"star"|"opt"|"lit"|"ref", ...)."""
    text, found, name = (HERE / "semaprax.ebnf").read_text(), {}, None
    tables = derive.tables()
    # The lexer has no `<<`: the parser joins two touching tokens.
    binop = " | ".join(
        f"'{op[0]}' '{op[0]}'" if op not in tables["punctuation"] else f"'{op}'"
        for op in tables["binary"]
    )
    text = text.replace("@BINOP", binop)
    for name in ("test_inputs", "quantifiers", "refinement_bases", "law_types", "evidence", "cast_targets"):
        values = tables[name]
        if not values:
            raise ValueError(f"empty parser table: {name}")
        options = " | ".join(f"'{word}'" for word in values)
        text = text.replace("@" + name.upper(), f"({options})")
    if re.search(r"@[A-Z]", text):
        raise ValueError("unexpanded parser table")
    for line in text.splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        if line[0] != " ":
            name, line = line.split(":", 1)
            found[name] = []
        found[name] += META.findall(line)

    def alternatives(tokens):
        options = [sequence(tokens)]
        while tokens and tokens[0] == "|":
            tokens.pop(0)
            options.append(sequence(tokens))
        return ("alt", options)

    def sequence(tokens):
        items = []
        while tokens and tokens[0] not in ("|", ")"):
            token = tokens.pop(0)
            if token == "(":
                item = alternatives(tokens)
                tokens.pop(0)
            elif token[0] == "'":
                item = ("lit", token[1:-1])
            else:
                item = ("ref", token)
            while tokens and tokens[0] in ("?", "*"):
                item = ("opt" if tokens.pop(0) == "?" else "star", item)
            items.append(item)
        return ("seq", items)

    return {name: alternatives(list(tokens)) for name, tokens in found.items()}


def plain(grammar):
    """The same language as productions of terminals and names."""
    productions = {}

    def symbol(node):
        kind, value = node
        if kind == "lit":
            return ("lit", value)
        if kind == "ref":
            return ("kind", value) if value in NAMED else value
        name = f"#{len(productions)}"
        productions[name] = []
        if kind == "alt":
            productions[name] += [[symbol(i) for i in seq[1]] for seq in value]
        elif kind == "seq":
            productions[name].append([symbol(i) for i in value])
        else:
            tail = [name] if kind == "star" else []
            productions[name] += [[], [symbol(value), *tail]]
        return name

    for name, tree in grammar.items():
        productions[name] = [[symbol(i) for i in seq[1]] for seq in tree[1]]
    return productions


def tokens(source, literals):
    punctuation = sorted((l for l in literals if not l[0].isalpha()), key=len, reverse=True)
    patterns = [("skip", rf"{SPACE}+|//[^\n]*")]
    patterns += [(kind, NAMED[kind]) for kind in ("FLOAT", "INT", "STRING", "CHAR", "IDENT")]
    patterns += [("lit", "|".join(map(re.escape, punctuation)))]
    master = re.compile("|".join(f"(?P<{k}>{p})" for k, p in patterns))
    at, found = 0, []
    while at < len(source):
        match = master.match(source, at)
        if not match:
            return None, at
        kind = match.lastgroup
        if kind in ("INT", "FLOAT") and re.match(r"[A-Za-z_0-9]", source[match.end() :]):
            return None, at
        if match.lastgroup != "skip":
            found.append((match.lastgroup, match.group(), at))
        at = match.end()
    return found, None


def recognize(productions, stream):
    """Earley's algorithm. Returns None, or the index of the token it stopped at."""
    empty = set()
    while True:
        more = {
            name
            for name, options in productions.items()
            if any(all(s in empty for s in option) for option in options)
        }
        if more == empty:
            break
        empty = more
    start = ("", 0, 0, 0)
    charts = [{start: None}]
    productions = dict(productions, **{"": [["program"]]})
    for at in range(len(stream) + 1):
        chart, following = charts[at], {}
        queue = list(chart)

        def add(item):
            if item not in chart:
                chart[item] = None
                queue.append(item)

        for name, choice, dot, origin in queue:
            option = productions[name][choice]
            if dot == len(option):
                for other, c, d, o in list(charts[origin]):
                    rest = productions[other][c]
                    if d < len(rest) and rest[d] == name:
                        add((other, c, d + 1, o))
                continue
            wanted = option[dot]
            if isinstance(wanted, str):
                for index in range(len(productions[wanted])):
                    add((wanted, index, 0, at))
                if wanted in empty:
                    add((name, choice, dot + 1, origin))
            elif at < len(stream):
                kind, text, _ = stream[at]
                if (wanted[0] == "lit" and text == wanted[1]) or wanted[1] == kind:
                    following[(name, choice, dot + 1, origin)] = None
        if at == len(stream):
            return None if ("", 0, 1, 0) in chart else at
        if not following:
            return at
        charts.append(following)


# Joined in the GBNF: the parser wants the two halves to touch.
GLUED = {("<", "<"), (">", ">"), ("<", "<="), (">", ">=")}


def wordlike(terminal):
    kind, value = terminal
    return value in ("IDENT", "INT", "FLOAT") if kind == "kind" else value[0].isalpha()


def glued(productions):
    """Join touching pairs where `binop` and `assign` spell one operator."""
    names = [name for name in ("binop", "assign") if name in productions]
    seen = set()
    while names:
        name = names.pop()
        if name in seen:
            continue
        seen.add(name)
        for option in productions[name]:
            if len(option) == 2 and all(isinstance(s, tuple) for s in option):
                pair = (option[0][1], option[1][1])
                if pair in GLUED:
                    option[:] = [("lit", pair[0] + pair[1])]
            names += [s for s in option if isinstance(s, str) and s.startswith("#")]
    return productions


def factored(options):
    """Emit a shared prefix once, including when one alternative ends there."""
    groups = {}
    for option in options:
        head = option[0] if option else '""'
        groups.setdefault(head, []).append(option[1:])
    choices = []
    for head, tails in groups.items():
        if any(tails):
            rest = factored(tails)
            head += " " + (f"({rest})" if len(tails) > 1 else rest)
        choices.append(head)
    return " | ".join(choices)


def spaced(productions):
    """Charge the separator to the next token, once its kind is known.

    W means the last token was a word, O otherwise. An empty production
    preserves the state. Unlike guessing whether a word ends in a blank,
    each token sequence has exactly one state path. A means either output
    is welcome: no need to predict how a nested expression ends before a
    closing delimiter, for instance.
    """
    nullable, starts_word = set(), set()
    live = {name: set() for name in productions}

    def starts(option):
        for symbol in option:
            if not isinstance(symbol, str):
                return wordlike(symbol)
            if symbol in starts_word:
                return True
            if symbol not in nullable:
                break
        return False

    def ends(option, before):
        result = set()
        for symbol in reversed(option):
            if not isinstance(symbol, str):
                result.add("W" if wordlike(symbol) else "O")
                break
            result.update(live[symbol])
            if symbol not in nullable:
                break
        else:
            result.add(before)
        return result

    while True:
        size = len(nullable) + len(starts_word) + sum(map(len, live.values()))
        for name, options in productions.items():
            for option in options:
                if starts(option):
                    starts_word.add(name)
                last = ends(option, None)
                if None in last:
                    nullable.add(name)
                live[name].update(last - {None})
        if size == len(nullable) + len(starts_word) + sum(map(len, live.values())):
            break

    rules, pending, rests = {}, {}, {}

    def step(symbol, before, after):
        if isinstance(symbol, str):
            label = symbol.replace("#", "n").replace("_", "-")
            name = f"{label}-{before.lower()}{after.lower()}"
            if name not in rules:
                pending[name] = (symbol, before, after)
            return (name,)
        text = symbol[1] if symbol[0] == "kind" else quote(symbol[1])
        return ("ws1" if before == "W" and wordlike(symbol) else "ws", text)

    def sequence(option, before, after):
        if not option:
            if after in ("A", before):
                yield ()
            return
        head, tail = option[0], tuple(option[1:])
        if not tail:
            if after == "A" or after in ends(option, before):
                yield step(head, before, after)
            return
        # A punctuation-led suffix cannot distinguish incoming states,
        # unless it vanishes and the caller needs the exact final state.
        ignore = not starts(tail) and (after == "A" or not all(s in nullable for s in tail))
        for middle in ["A"] if ignore else sorted(ends([head], before)):
            incoming = "O" if ignore else middle
            if after != "A" and after not in ends(tail, incoming):
                continue
            prefix = step(head, before, middle)
            if len(tail) == 1:
                yield prefix + step(tail[0], incoming, after)
                continue
            key = (tail, incoming, after)
            if key not in rests:
                rest = f"r{len(rests)}"
                rests[key] = rest
                rules[rest] = factored(sequence(tail, incoming, after))
            yield prefix + (rests[key],)

    start, = step("program", "O", "A")
    while pending:
        label, (name, before, after) = pending.popitem()
        rules[label] = ""  # A recursive reference now names an existing rule.
        rules[label] = factored(
            path for option in productions[name] for path in sequence(option, before, after)
        )
    return rules, start


def quote(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def gbnf(grammar):
    rules, start = spaced(glued(plain(grammar)))
    integers = " | ".join(
        (quote(prefix) + " " if prefix else "") + f'{digit}+ ("_" {digit}+)*'
        for prefix, digit in RADICES
    )
    suffixes = " | ".join(map(quote, INTEGER_SUFFIXES))
    lines = [
        "# Written by scripts/grammar/check.py --gbnf from semaprax.ebnf. Do not edit.",
        f'root ::= {start} ws ("//" [^\\n]*)?',
    ]
    lines += [f"{name} ::= {body}".rstrip() for name, body in rules.items()]
    lines += [
        rf'ws ::= ({SPACE} | "//" [^\n]* "\n")*',
        rf'ws1 ::= ({SPACE} | "//" [^\n]* "\n") ws',
        r"IDENT ::= [A-Za-z_] [A-Za-z0-9_]*",
        r'FLOAT ::= [0-9]+ ("." [0-9]+ EXP? | EXP) ("f32" | "f64")?',
        r'EXP ::= [eE] [+-]? [0-9]+',
        f'INT ::= ({integers}) ({suffixes})?',
        f"HEX ::= {HEX}",
        r"BMP ::= ([0-9a-cA-Ce-fE-F] HEX | [dD] [0-7]) HEX HEX",
        r'UNICODE ::= "\\u{" (HEX (HEX HEX?)? | ("0" "0"?)? BMP | ("0"? [1-9a-fA-F] | "10") HEX HEX HEX HEX) "}"',
        r"""STRING ::= "\"" ([^"\\] | "\\" [nrt"'\\] | UNICODE)* "\"" """.strip(),
        r"""CHAR ::= "'" ([^'\\\n] | UNICODE | "\\" [nrt0'\\]) "'" """.strip(),
    ]
    return "\n".join(lines) + "\n"


def literals(node, found):
    kind, value = node
    if kind == "lit":
        found.add(value)
    elif kind in ("alt", "seq"):
        for item in value:
            literals(item, found)
    elif kind != "ref":
        literals(value, found)
    return found


def main(arguments):
    grammar = rules()
    if arguments == ["--gbnf"]:
        (HERE / "semaprax.gbnf").write_text(gbnf(grammar))
        return 0
    productions, words = plain(grammar), set()
    for tree in grammar.values():
        literals(tree, words)
    rejected = 0
    for path in arguments:
        source = pathlib.Path(path).read_text(encoding="utf-8")
        stream, bad = tokens(source, words)
        if stream is not None:
            stop = recognize(productions, stream)
            if stop is not None:
                bad = stream[stop][2] if stop < len(stream) else len(source)
        if bad is not None:
            rejected += 1
            line = source.count("\n", 0, bad) + 1
            near = source[max(0, bad - 40) : bad + 30].replace("\n", " ")
            print(f"{path}:{line}: {near}")
    print(f"{len(arguments)} files, {rejected} rejected")
    return 1 if rejected else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
