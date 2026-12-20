"""Check postfix x86 byte output against an independent pinned grammar."""

import argparse
from pathlib import Path
import tempfile

from common import (
    CheckedFailure,
    REPO_ROOT,
    compiler_argv,
    compiler_identity,
    dumps,
    file_sha256,
    run,
    run_ok,
)
from postfix_grammar import CORPUS_COUNT, CORPUS_SHA256, corpus, corpus_digest
from postfix_oracle import Refusal, evaluate

SOURCE = REPO_ROOT / "proofs/postfix/x86.spx"
OPS = {
    "+": bytes.fromhex("59584801c850"),
    "-": bytes.fromhex("59584829c850"),
    "*": bytes.fromhex("5958480fafc150"),
    "~": bytes.fromhex("5848f7d850"),
}


def encode(source: bytes) -> bytes:
    rows = evaluate(source)
    code = bytearray()
    for row in rows:
        token = row["token"]
        if "0" <= token <= "9":
            code.extend((0x6A, ord(token) - ord("0")))
        else:
            code.extend(OPS[token])
    return bytes(code)


def verify(source, result):
    try:
        code = encode(source)
    except Refusal:
        if (result.status, result.stdout, result.stderr) != (2, b"", b"invalid expression\n"):
            raise CheckedFailure("x86_grammar", "invalid expression was not refused")
        return False
    if (result.status, result.stdout, result.stderr) != (
        0,
        code.hex().encode("ascii") + b"\n",
        b"",
    ):
        raise CheckedFailure("x86_grammar", "wrong machine bytes or framing")
    return True


def replay(argv, root):
    root = root.resolve()
    words = corpus()
    digest = corpus_digest(words)
    if len(words) != CORPUS_COUNT or digest != CORPUS_SHA256:
        raise CheckedFailure("x86_grammar", "corpus count or digest changed")
    binary = root / "translator"
    if binary.exists():
        raise CheckedFailure("x86_grammar", "translator path must be fresh")
    run_ok([*argv, "build", str(SOURCE), "--target", "native", "-o", str(binary)], root, timeout=60)
    source_path = root / "input.post"
    accepted = 0
    for ordinal, source in enumerate(words):
        source_path.write_bytes(source)
        result = run([str(binary), source_path.name], root, timeout=5)
        try:
            accepted += verify(source, result)
        except CheckedFailure as error:
            raise CheckedFailure(
                "x86_grammar", f"case {ordinal}, source {source.hex()}: {error}"
            ) from error
    for args in ([], [source_path.name, source_path.name]):
        result = run([str(binary), *args], root, timeout=5)
        if (result.status, result.stdout, result.stderr) != (2, b"", b"invalid expression\n"):
            raise CheckedFailure("x86_grammar", "wrong usage refusal")
    return {
        "schema": "semaprax.postfix-x86-grammar.v1",
        "compiler": compiler_identity(argv, root, 30),
        "translator_source": file_sha256(SOURCE),
        "translator": file_sha256(binary),
        "corpus_sha256": digest,
        "cases": len(words),
        "accepted": accepted,
        "refused": len(words) - accepted,
        "usage_controls": 2,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        print(dumps(replay(compiler_argv(args.semaprax), Path(tmp))).decode(), end="")


if __name__ == "__main__":
    main()
