"""Differentially check a pinned bounded grammar corpus against the translator."""

import argparse
import hashlib
import itertools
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
from postfix_oracle import Refusal, evaluate, validate

COMPILER = REPO_ROOT / "proofs/postfix/compiler.spx"
CORPUS_COUNT = 1971
CORPUS_SHA256 = "1486cc0ee61e16fce255f712907a11e65d2d7628c4144bf136c6e243176eeeaa"


def corpus():
    words = {bytes(item) for n in range(5) for item in itertools.product(b"27+-*~", repeat=n)}
    words.update(bytes((a, b, op)) for a in b"0123456789" for b in b"0123456789" for op in b"+-*")
    words.update(bytes((value,)) for value in range(1, 128))
    words.update(
        (
            b"1" + b" " * 127,
            b"1" + b" " * 128,
            b"1" + b"~" * 30,
            b"1" + b"~" * 31,
            b"12345678+++++++",
            b"123456789++++++++",
            b" \t\r\n1\r\n",
        )
    )
    return sorted(words, key=lambda value: (len(value), value))


def corpus_digest(words):
    digest = hashlib.sha256()
    for word in words:
        digest.update(len(word).to_bytes(4, "big"))
        digest.update(word)
    return digest.hexdigest()


def verify(source, result):
    try:
        evaluate(source)
    except Refusal:
        if (result.status, result.stdout, result.stderr) != (2, b"", b"invalid expression\n"):
            raise CheckedFailure("postfix_grammar", "invalid source produced wrong refusal")
        return False
    if result.status != 0 or result.stderr:
        raise CheckedFailure("postfix_grammar", "valid source was refused")
    try:
        validate(source, result.stdout)
    except Refusal as error:
        raise CheckedFailure(
            "postfix_grammar", f"generated source differs at {error.ordinal}"
        ) from error
    return True


def replay(argv, root):
    words = corpus()
    digest = corpus_digest(words)
    if len(words) != CORPUS_COUNT or digest != CORPUS_SHA256:
        raise CheckedFailure("postfix_grammar", "corpus count or digest changed")
    root = root.resolve()
    translator = root / "translator"
    if translator.exists():
        raise CheckedFailure("postfix_grammar", "translator path must be fresh")
    run_ok(
        [*argv, "build", str(COMPILER), "--target", "native", "-o", str(translator)],
        root,
        timeout=60,
    )
    path = root / "input.post"
    accepted = 0
    for ordinal, source in enumerate(words):
        path.write_bytes(source)
        result = run([str(translator), path.name], root, timeout=5)
        try:
            accepted += verify(source, result)
        except CheckedFailure as error:
            raise CheckedFailure(
                "postfix_grammar", f"case {ordinal}, source {source.hex()}: {error}"
            ) from error
    return {
        "schema": "semaprax.postfix-grammar.v1",
        "compiler": compiler_identity(argv, root, 30),
        "translator_source": file_sha256(COMPILER),
        "translator": file_sha256(translator),
        "corpus_sha256": digest,
        "cases": len(words),
        "accepted": accepted,
        "refused": len(words) - accepted,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        print(dumps(replay(compiler_argv(args.semaprax), Path(tmp))).decode(), end="")


if __name__ == "__main__":
    main()
