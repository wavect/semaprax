"""Lossless packets for small canonical modules. Decoding confers no authority."""

import json
import re

VERSION = "i64v1"
MAX_BYTES = 65536
MAX_FILE = 8192
NAME = r"[A-Za-z_][A-Za-z0-9_]*"
PATH = rf"{NAME}(?:\.{NAME})*"
DECLARATION = re.compile(
    rf'@id\("({PATH})"\)\nfn ({NAME})\(([^()\n]*)\) -> i64\n'
    r"\{\n    ([^\n]+)\n\}"
)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def wire(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=True).encode()


def unique(pairs):
    require(len(pairs) == len(dict(pairs)), "duplicate file")
    return dict(pairs)


def render(declarations):
    require(type(declarations) is list and declarations, "missing declarations")
    ids, names = set(), set()
    for row in declarations:
        require(
            type(row) is list and len(row) == 4 and all(type(v) is str for v in row),
            "invalid declaration",
        )
        stable, name, args, body = row
        require(re.fullmatch(PATH, stable) and re.fullmatch(NAME, name), "bad identity")
        require(stable not in ids and name not in names, "duplicate declaration")
        ids.add(stable)
        names.add(name)
        params = args.split(" ") if args else []
        require(
            all(re.fullmatch(NAME, p) for p in params)
            and len(set(params)) == len(params),
            "bad parameters",
        )
        require(
            body and body.isascii() and body.isprintable() and body == body.strip(),
            "expected one line of ASCII",
        )
        typed = ", ".join(f"{p}: i64" for p in params)
        yield f'@id("{stable}")\nfn {name}({typed}) -> i64\n{{\n    {body}\n}}'


def unpack(raw):
    require(0 < len(raw) <= MAX_BYTES, "invalid packet size")
    try:
        packet = json.loads(raw.decode("utf8"), object_pairs_hook=unique)
    except RecursionError as exc:
        raise ValueError("nesting limit") from exc
    require(type(packet) is list and len(packet) == 3, "invalid envelope")
    version, module, files = packet
    require(version == VERSION, "unknown packet version")
    require(type(module) is str and re.fullmatch(PATH, module), "invalid module")
    require(type(files) is dict and files, "missing files")
    sources = {}
    total = 0
    for key, rows in files.items():
        require(re.fullmatch(NAME, key), "invalid file label")
        text = f"module {module};\n\n" + "\n\n".join(render(rows)) + "\n"
        total += len(text)
        require(len(text) <= MAX_FILE and total <= MAX_BYTES, "expansion limit")
        sources[key] = text
    require(len(wire(sources)) <= MAX_BYTES, "expanded JSON limit")
    return sources


def pack(sources):
    require(type(sources) is dict and sources, "expected files")
    module = None
    files = {}
    for key, text in sources.items():
        require(
            type(key) is str and type(text) is str and len(text) <= MAX_FILE,
            "invalid source",
        )
        header, *declarations = text.removesuffix("\n").split("\n\n")
        current = header.removeprefix("module ").removesuffix(";")
        require(module is None or module == current, "different modules")
        module = current
        files[key] = []
        for source in declarations:
            match = DECLARATION.fullmatch(source)
            require(match, "outside scalar profile")
            stable, name, params, body = match.groups()
            args = " ".join(arg.removesuffix(": i64") for arg in params.split(", "))
            files[key].append([stable, name, args, body])
    raw = wire([VERSION, module, files])
    require(unpack(raw) == sources, "noncanonical source")
    return raw
