#!/usr/bin/env python3
"""Read the GBNF subset that `check.py` writes, and recognize text with it.

It stands in for a GBNF engine where none can load the file: undefined names,
left recursion and syntax errors are reported, and `gbnf_reader.py FILE...`
recognizes sources character by character.
"""

import pathlib
import re
import sys

import check

TOKEN = re.compile(
    r'(?P<lit>"(?:\\.|[^"\\])*")|(?P<cls>\[(?:\\.|[^\]\\])*\])|(?P<name>[A-Za-z0-9-]+)'
    r"|(?P<op>[()|?*+])|(?P<space>[ \t]+)"
)
ESCAPES = {"n": "\n", "r": "\r", "t": "\t"}


def unescape(text):
    return re.sub(r"\\(.)", lambda m: ESCAPES.get(m[1], m[1]), text)


def read(text):
    """Productions over one-character terminals."""
    productions = {}

    def fresh(options):
        name = f"#{len(productions)}"
        productions[name] = options
        return name

    def alternatives(tokens):
        options = [sequence(tokens)]
        while tokens and tokens[0][1] == "|":
            tokens.pop(0)
            options.append(sequence(tokens))
        return options

    def sequence(tokens):
        items = []
        while tokens and tokens[0][1] not in ("|", ")"):
            kind, token = tokens.pop(0)
            if token == "(":
                item = [fresh(alternatives(tokens))]
                if not tokens or tokens.pop(0)[1] != ")":
                    raise ValueError("unclosed group")
            elif kind == "lit":
                item = [("lit", c) for c in unescape(token[1:-1])]
            elif kind == "cls":
                negated = token[1] == "^"
                inside = token[2 if negated else 1 : -1]
                body = f"[{'^' if negated else ''}{inside}]"
                item = [("class", re.compile(body))]
            elif kind == "name":
                item = [token]
            else:
                raise ValueError(f"unexpected `{token}`")
            while tokens and tokens[0][1] in ("?", "*", "+"):
                mark = tokens.pop(0)[1]
                one = fresh([item])
                if mark == "?":
                    item = [fresh([[], [one]])]
                else:
                    more = fresh([])
                    productions[more] += [[], [one, more]]
                    item = [one, more] if mark == "+" else [more]
            items += item
        return items

    for number, line in enumerate(text.splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        name, separator, body = line.partition(" ::= ")
        tokens, at = [], 0
        while at < len(body):
            match = TOKEN.match(body, at)
            if not match:
                raise ValueError(f"line {number}: cannot read `{body[at:at + 20]}`")
            if match.lastgroup != "space":
                tokens.append((match.lastgroup, match.group()))
            at = match.end()
        if not separator or not tokens or name in productions:
            raise ValueError(f"line {number}: not one new rule")
        productions[name] = alternatives(tokens)
        if tokens:
            raise ValueError(f"line {number}: unbalanced `)`")
    return productions


def empty_and_left(productions):
    """The nullable rules, and the named rules that are left recursive."""
    # All references must resolve, even in a suffix that consumes input
    # before reaching the reference. Only nullable prefixes form left edges.
    for name, options in productions.items():
        for option in options:
            for symbol in option:
                if isinstance(symbol, str) and symbol not in productions:
                    raise ValueError(f"`{name}` uses the undefined rule `{symbol}`")
    empty = set()
    while True:
        more = {n for n, o in productions.items() if any(all(s in empty for s in x) for x in o)}
        if more == empty:
            break
        empty = more
    first = {name: set() for name in productions}
    for name, options in productions.items():
        for option in options:
            for symbol in option:
                if isinstance(symbol, str):
                    first[name].add(symbol)
                if symbol not in empty:
                    break
    changed = True
    while changed:
        changed = False
        for name in first:
            for other in list(first[name]):
                if not first[other] <= first[name]:
                    first[name] |= first[other]
                    changed = True
    return empty, sorted(n for n in first if n in first[n] and not n.startswith("#"))


def recognize(productions, empty, text):
    """Earley over characters. Returns None, or the offset it stopped at."""
    charts, following = {("root", 0, 0, 0)}, {}
    waiting = []  # per offset: wanted name -> items
    for at in range(len(text) + 1):
        queue, seen = list(charts), set(charts)
        here = {}
        waiting.append(here)
        accepted = False

        def add(item):
            if item not in seen:
                seen.add(item)
                queue.append(item)

        for name, choice, dot, origin in queue:
            option = productions[name][choice]
            if dot == len(option):
                accepted |= name == "root" and origin == 0
                for other, c, d, o in list(waiting[origin].get(name, ())):
                    add((other, c, d + 1, o))
                continue
            wanted = option[dot]
            if isinstance(wanted, str):
                if wanted not in here:
                    here[wanted] = []
                    for index in range(len(productions[wanted])):
                        add((wanted, index, 0, at))
                here[wanted].append((name, choice, dot, origin))
                if wanted in empty:
                    add((name, choice, dot + 1, origin))
            elif at < len(text):
                kind, value = wanted
                if value == text[at] if kind == "lit" else value.match(text[at]):
                    following[(name, choice, dot + 1, origin)] = None
        if at == len(text):
            return None if accepted else at
        if not following:
            return at
        charts, following = set(following), {}


def main(paths):
    productions = read((check.HERE / "semaprax.gbnf").read_text(encoding="utf-8"))
    empty, left = empty_and_left(productions)
    if left:
        print("left recursive:", ", ".join(left))
        return 1
    rejected = 0
    for path in paths:
        text = pathlib.Path(path).read_text(encoding="utf-8")
        stop = recognize(productions, empty, text)
        if stop is not None:
            rejected += 1
            print(f"{path}: {text[max(0, stop - 30):stop + 20]!r}")
    print(f"{len(productions)} rules, {len(paths)} files, {rejected} rejected")
    return 1 if rejected else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
