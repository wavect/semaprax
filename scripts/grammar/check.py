#!/usr/bin/env python3
"""Recognize `.spx` files with `semaprax.ebnf`, and write it as GBNF.

  check.py --gbnf            rewrite semaprax.gbnf
  check.py FILE...           print each rejected file and where it stopped
"""

import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
NAMED = {
    "IDENT": r"[A-Za-z_][A-Za-z0-9_]*",
    "FLOAT": r"[0-9]+\.[0-9]+([eE][+-]?[0-9]+)?(f32|f64)?",
    "INT": r"(0x[0-9a-fA-F_]+|0o[0-7_]+|0b[01_]+|[0-9][0-9_]*)(usize|i32|u8)?",
    "STRING": r'"(\\.|[^"\\\n])*"',
    "CHAR": r"'(\\u\{[0-9a-fA-F]+\}|\\.|[^'\\\n])'",
}
META = re.compile(r"'(?:[^']+)'|[A-Za-z_]+|[()|?*:]")


def rules():
    """Each rule as a tree of ("alt"|"seq"|"star"|"opt"|"lit"|"ref", ...)."""
    text, found, name = (HERE / "semaprax.ebnf").read_text(), {}, None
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
    patterns = [("skip", r"\s+|//[^\n]*")]
    patterns += [(kind, NAMED[kind]) for kind in ("FLOAT", "INT", "STRING", "CHAR", "IDENT")]
    patterns += [("lit", "|".join(map(re.escape, punctuation)))]
    master = re.compile("|".join(f"(?P<{k}>{p})" for k, p in patterns))
    at, found = 0, []
    while at < len(source):
        match = master.match(source, at)
        if not match:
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


def gbnf(grammar):
    def emit(node):
        kind, value = node
        if kind == "lit":
            quoted = value.replace("\\", "\\\\").replace('"', '\\"')
            return f'"{quoted}" ws'
        if kind == "ref":
            return value if value in NAMED else value.replace("_", "-")
        if kind == "alt":
            return " | ".join(emit(seq) for seq in value)
        if kind == "seq":
            return " ".join(
                f"({emit(item)})" if item[0] == "alt" else emit(item) for item in value
            )
        inner = emit(value)
        return f"({inner}){'?' if kind == 'opt' else '*'}"

    lines = [
        "# Written by scripts/grammar/check.py --gbnf from semaprax.ebnf. Do not edit.",
        "root ::= ws program",
    ]
    lines += [f"{name} ::= {emit(tree)}" for name, tree in grammar.items()]
    lines += [
        r'ws ::= ([ \t\r\n] | "//" [^\n]* "\n")*',
        r"IDENT ::= [A-Za-z_] [A-Za-z0-9_]* ws",
        r'FLOAT ::= [0-9]+ "." [0-9]+ ([eE] [+-]? [0-9]+)? ("f32" | "f64")? ws',
        r'INT ::= ("0x" [0-9a-fA-F_]+ | "0o" [0-7_]+ | "0b" [01_]+ | [0-9] [0-9_]*) ("usize" | "i32" | "u8")? ws',
        r'STRING ::= "\"" ([^"\\\n] | "\\" [^\n])* "\"" ws',
        r"""CHAR ::= "'" ([^'\\\n] | "\\u{" [0-9a-fA-F]+ "}" | "\\" [^\n]) "'" ws""",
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
