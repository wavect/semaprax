"""Expand a bounded new-module draft into checked canonical source on stdout."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review
from capability_paths import decode, require

MAX_INPUT = 64 * 1024
MAX_FUNCTIONS = 64
MAX_DEPTH = 64
WORD = rb"[A-Za-z_][A-Za-z_0-9]{0,62}"
PATH = WORD + rb"(?:\." + WORD + rb"){0,3}"
HEADER = re.compile(rb"(" + PATH + rb") (" + PATH + rb")")
FUNCTION = re.compile(rb"fn +(" + WORD + rb") *\(")
# The ordinary v10/v15 module graph adds these prelude declarations.
PRELUDE = {
    "core.option": "variant",
    "core.option.none": "variant_case",
    "core.option.some": "variant_case",
    "core.option.some.value": "case_field",
    "core.result": "variant",
    "core.result.ok": "variant_case",
    "core.result.ok.value": "case_field",
    "core.result.err": "variant_case",
    "core.result.err.error": "case_field",
}


def expand(raw):
    """Recognize only unambiguous declaration boundaries. The compiler parses each body."""
    require(type(raw) is bytes and 0 < len(raw) <= MAX_INPUT, "invalid draft size")
    header, separator, body = raw.partition(b"\n")
    match = HEADER.fullmatch(header)
    require(separator and match, "expected module and prefix")
    module, prefix = (v.decode("ascii") for v in match.groups())
    require(prefix.split(".")[0] != "core", "reserved identity prefix")
    require(re.fullmatch(rb"[\n\x20-\x7e]*", body), "unsupported draft characters")
    require(
        not any(s in body for s in (b"@", b'"', b"'", b"//", b"/*", b"*/")),
        "annotations, quoted literals and comments are unsupported",
    )
    # Any text before the first function or after a closing body must be blank.
    # Refuse stray fn tokens even if the formatter would place them on new lines.
    starts = list(re.finditer(rb"\bfn\b", body))
    require(0 < len(starts) <= MAX_FUNCTIONS, "invalid function count")
    require(not body[: starts[0].start()].strip(), "unexpected declaration")
    expected = {}
    chunks = [f"module {module};\n".encode()]
    for i, start in enumerate(starts):
        pos = start.start()
        require(
            pos == 0 or body[pos - 1] == ord("\n"), "function must start at column zero"
        )
        piece = body[
            pos : starts[i + 1].start() if i + 1 < len(starts) else len(body)
        ].rstrip()
        m = FUNCTION.match(piece)
        require(m, "expected ordinary function")
        name = m[1].decode("ascii")
        identity = f"{prefix}.{name}"
        require(name not in expected, "duplicate function")
        expected[name] = identity
        delimiters = []
        close = {"(": ")", "[": "]", "{": "}"}
        for j, char in enumerate(piece.decode("ascii")):
            if char in close:
                delimiters.append(close[char])
                require(len(delimiters) <= MAX_DEPTH, "nesting limit")
            elif char in close.values():
                require(
                    delimiters and delimiters.pop() == char, "unbalanced delimiters"
                )
                if char == "}" and not delimiters:
                    require(j + 1 == len(piece), "unexpected declaration")
        require(not delimiters and piece.endswith(b"}"), "incomplete function")
        chunks.append(f'@id("{identity}")\n'.encode() + piece + b"\n")
    return b"\n".join(chunks), module, expected


def validate(data, module, expected):
    graph = decode(data)
    require(
        type(graph) is dict
        and graph.get("schema") in ("semaprax.graph.v10", "semaprax.graph.v15")
        and graph.get("module") == module
        and graph.get("view") == {"kind": "module"}
        and graph.get("permits") == []
        and graph.get("entrypoint") == expected.get("main")
        and type(graph.get("nodes")) is list
        and len(graph["nodes"]) == len(PRELUDE) + len(expected),
        "unsupported module graph",
    )
    pending = dict(expected)
    builtins = dict(PRELUDE)
    for node in graph["nodes"]:
        require(
            type(node) is dict
            and node.get("persistent") is True
            and type(node.get("name")) is str
            and type(node.get("id")) is str,
            "invalid persistent declaration",
        )
        if node["id"] in builtins:
            require(
                node.get("kind") == builtins.pop(node["id"])
                and node.get("identity_origin") == "compiler_owned",
                "unexpected prelude",
            )
        else:
            require(
                node.get("kind") == "function"
                and node.get("identity_origin") == "explicit"
                and pending.pop(node["name"], None) == node["id"],
                "unexpected function identity",
            )
    require(not pending and not builtins, "missing declarations")


def create(compiler: Path, scratch: Path, raw: bytes) -> bytes:
    expanded, module, expected = expand(raw)
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    digest = review._file_digest(compiler)
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        with tempfile.TemporaryDirectory(prefix="new-module-", dir=scratch) as root:
            path = Path(root) / "draft.spx"
            path.write_bytes(expanded)

            def run(command, *args):
                require(review._file_digest(compiler) == digest, "compiler drift")
                proc = subprocess.run(
                    [compiler, command, path.name, *args],
                    cwd=root,
                    env={"LC_ALL": "C"},
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=60,
                )
                require(proc.returncode == 0, f"compiler {command} refused draft")

            run("fmt")
            canonical = review.read(path, review.MAX_SOURCE)
            require(
                canonical.startswith(f"module {module};\n".encode())
                and canonical.endswith(b"\n"),
                "invalid canonical source",
            )
            run("fmt", "--check")
            run("check")
            require(
                review.read(path, review.MAX_SOURCE) == canonical,
                "canonical source drift",
            )
            graph, binary = review.compile_snapshot(compiler, canonical, digest)
            require(
                binary == digest and review._file_digest(compiler) == digest,
                "compiler drift",
            )
            validate(graph, module, expected)
            return canonical
    finally:
        tempfile.tempdir = previous


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--input", type=Path)
    args = parser.parse_args()
    try:
        raw = (
            review.read(args.input, MAX_INPUT)
            if args.input
            else sys.stdin.buffer.read(MAX_INPUT + 1)
        )
        canonical = create(args.compiler, args.scratch, raw)
        if args.input:
            require(review.read(args.input, MAX_INPUT) == raw, "draft drift")
        sys.stdout.buffer.write(canonical)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as err:
        print(f"new module refused: {err}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
