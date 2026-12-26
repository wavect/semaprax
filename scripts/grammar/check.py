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
NAMED = {
    "IDENT": r"[A-Za-z_][A-Za-z0-9_]*",
    "FLOAT": r"[0-9]+(\.[0-9]+([eE][+-]?[0-9]+)?|[eE][+-]?[0-9]+)(f32|f64)?",
    "INT": r"(0x[0-9a-fA-F_]+|0o[0-7_]+|0b[01_]+|[0-9][0-9_]*)(usize|i32|u8)?",
    # The escapes of the lexer and no other; a text may span lines.
    "STRING": r'"(\\[nrt"\'\\]|\\u\{[0-9a-fA-F]{1,6}\}|[^"\\])*"',
    "CHAR": r"'(\\u\{[0-9a-fA-F]{1,6}\}|\\[nrt0'\\]|[^'\\\n])'",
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
    for name in ("test_inputs", "quantifiers", "refinement_bases", "law_types", "evidence"):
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
    names, seen = ["binop", "assign"], set()
    while names:
        name = names.pop()
        for option in productions[name]:
            if len(option) == 2 and all(isinstance(s, tuple) for s in option):
                pair = (option[0][1], option[1][1])
                if pair in GLUED:
                    option[:] = [("lit", pair[0] + pair[1])]
            names += [s for s in option if isinstance(s, str) and s.startswith("#")]
    return productions


def spaced(productions):
    """Productions that keep two words apart.

    A nonterminal becomes (name, before, after): `W` when the last token is a
    word with no whitespace behind it, so no word may start, else `O`.
    """
    states = "OW"

    def ends(symbol, before):
        if isinstance(symbol, str):
            return [after for after in states if (symbol, before, after) in live]
        if not wordlike(symbol):
            return ["O"]
        return ["O", "W"] if before == "O" else []

    live = set()
    while True:
        more = set()
        for name, options in productions.items():
            for option in options:
                for before in states:
                    reached = {before}
                    for symbol in option:
                        reached = {after for state in reached for after in ends(symbol, state)}
                    more |= {(name, before, after) for after in reached}
        if more <= live:
            break
        live |= more

    rules, rests = {}, {}

    def terminal(symbol, after):
        text = symbol[1] if symbol[0] == "kind" else quote(symbol[1])
        if not wordlike(symbol):
            return f"{text} ws"
        return f"{text} ws1" if after == "O" else text

    def step(symbol, before, after):
        if isinstance(symbol, str):
            return identifier(symbol, before, after)
        return terminal(symbol, after)

    def sequence(option, before, after):
        """The GBNF for `option`, or None where no words stay apart."""
        if not option:
            return '""' if before == after else None
        head, tail = option[0], tuple(option[1:])
        found = []
        for middle in ends(head, before):
            if not tail:
                if middle == after:
                    found.append(step(head, before, middle))
                continue
            if len(tail) == 1:
                if after in ends(tail[0], middle):
                    found.append(f"{step(head, before, middle)} {step(tail[0], middle, after)}")
                continue
            key = (tail, middle, after)
            if key not in rests:
                rest = f"r{len(rests)}"
                rests[key] = None
                body = sequence(tail, middle, after)
                if body is not None:
                    rests[key] = rest
                    rules[rest] = body
            if rests[key]:
                found.append(f"{step(head, before, middle)} {rests[key]}")
        if not found:
            return None
        return found[0] if len(found) == 1 else " | ".join(f"({one})" for one in found)

    def identifier(name, before, after):
        label = name.replace("#", "n").replace("_", "-")
        return f"{label}-{before.lower()}{after.lower()}"

    for name, before, after in sorted(live):
        bodies = (sequence(option, before, after) for option in productions[name])
        rules[identifier(name, before, after)] = " | ".join(
            dict.fromkeys(body for body in bodies if body is not None)
        )
    start = [identifier("program", "O", after) for after in ends("program", "O")]
    return rules, " | ".join(start)


def quote(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def gbnf(grammar):
    rules, start = spaced(glued(plain(grammar)))
    lines = [
        "# Written by scripts/grammar/check.py --gbnf from semaprax.ebnf. Do not edit.",
        f'root ::= ws ({start}) ("//" [^\\n]*)?',
    ]
    lines += [f"{name} ::= {body}".rstrip() for name, body in rules.items()]
    lines += [
        rf'ws ::= ({SPACE} | "//" [^\n]* "\n")*',
        rf'ws1 ::= ({SPACE} | "//" [^\n]* "\n") ws',
        r"IDENT ::= [A-Za-z_] [A-Za-z0-9_]*",
        r'FLOAT ::= [0-9]+ ("." [0-9]+ EXP? | EXP) ("f32" | "f64")?',
        r'EXP ::= [eE] [+-]? [0-9]+',
        r'INT ::= ("0x" [0-9a-fA-F_]+ | "0o" [0-7_]+ | "0b" [01_]+ | [0-9] [0-9_]*) ("usize" | "i32" | "u8")?',
        r"HEX ::= [0-9a-fA-F]",
        r'UNICODE ::= "\\u{" HEX HEX? HEX? HEX? HEX? HEX? "}"',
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
