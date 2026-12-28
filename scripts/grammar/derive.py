"""The tables the grammar shares with the parser, read from its Rust source."""

import pathlib
import re

SRC = pathlib.Path(__file__).resolve().parents[2] / "src"


def read(name):
    return (SRC / name).read_text(encoding="utf-8")


def parser_sources():
    paths = [SRC / "parser.rs", *sorted((SRC / "parser").rglob("*.rs"))]
    return "".join(p.read_text(encoding="utf-8") for p in paths if "test" not in p.stem or p.stem == "test_inputs")


def punctuation():
    """Token name to spelling, from the lexer's match."""
    found = {}
    arm = re.compile(r"^\s*'(.)'(?: if self\.take\('(.)'\))? => TokenKind::(\w+),", re.M)
    for first, second, name in arm.findall(read("lexer.rs")):
        found[name] = first + second
    return found


def cast_targets():
    """Parser::casts reads one scalar word after each 'as'."""
    table = re.search(
        r"const SCALARS:\s*\[\(&str, Type\);\s*(\d+)\]\s*=\s*\[(.*?)\];",
        read("parser/casts.rs"), re.S,
    )
    if not table:
        raise ValueError("missing parser cast table")
    words = re.findall(r'\("(\w+)",\s*Type::\w+\)', table[2])
    if len(set(words)) != int(table[1]):
        raise ValueError("incomplete parser cast table")
    # int_alias::normalize runs before casts. Whether a declaration shadows
    # this shorthand and whether the operand converts are parser decisions.
    alias = re.search(r'let is_int = [^\n]*word == "(\w+)"', read("parser/int_alias.rs"))
    if not alias:
        raise ValueError("missing integer cast alias")
    return [*words, alias[1]]


def tables():
    punct, parser = punctuation(), parser_sources()
    binary = re.findall(r"TokenKind::(\w+) => BinaryOp::", parser)
    bits = re.search(r"fn bit_operator\(&self\).*?\n    }\n", read("parser/bit_operators.rs"), re.S)[0]
    shifts = re.findall(r"TokenKind::(\w+) if self\.pair_at", bits)
    single = re.findall(r"TokenKind::(\w+) => BitOp::", bits)
    # Each test attribute spells itself in its example, `@name(…)`.
    inputs = [
        name
        for path in SRC.rglob("*.rs")
        if "enum TestInputKind" in (text := path.read_text(encoding="utf-8"))
        for name in re.findall(r'Self::\w+ => "@(\w+)\(', text)
    ]
    attributes = sorted({*re.findall(r'attribute != "(\w+)"', parser), *inputs})
    # These forms are recognized before ordinary expression/declaration parsing.
    quantifiers = re.search(r'const WORDS: [^=]+?= \[(.*?)\];', read("ast/quantifiers.rs"), re.S)
    bases = re.search(r'let Some\(base @ \((.*?)\)\)', read("parser/refinements.rs"), re.S)
    laws = read("native_law_source.rs")
    law_types = laws.split("impl ScalarType {", 1)[1].split("pub(crate) fn source", 1)[0]
    return {
        "cast_targets": cast_targets(),
        "quantifiers": re.findall(r'"(\w+)"', quantifiers[1]),
        "refinement_bases": re.findall(r'"(\w+)"', bases[1]),
        "law_types": re.findall(r'"(\w+)" => Self::', law_types),
        "evidence": re.findall(r'"(\w+)" => EvidenceRequirement::', laws),
        "punctuation": sorted(punct.values()),
        "binary": list(dict.fromkeys([punct[n] for n in binary + single] + [punct[n] * 2 for n in shifts])),
        "attributes": attributes,
        "test_inputs": sorted(inputs),
        "types": sorted(re.findall(r'"(\w+)" => Ok\(Type::\w+\)', read("parser/types.rs"))),
        "keywords": sorted(set(re.findall(r'(?:at_keyword|\.keyword)\(\s*"(\w+)"\s*\)', parser))),
    }
