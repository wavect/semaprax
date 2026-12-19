"""Independent portable register-plan oracle and executable replay."""

from pathlib import Path
import tempfile

from common import CheckedFailure, run
from postfix_oracle import Refusal, evaluate


def expected_plan(source: str) -> bytes:
    if not isinstance(source, str):
        raise CheckedFailure("portable_grammar", "source must be text")
    try:
        raw = source.encode("utf-8")
        rows = evaluate(raw)
    except (UnicodeEncodeError, Refusal) as error:
        raise CheckedFailure("portable_grammar", "invalid expression") from error
    stack = []
    for row in rows:
        token = row["token"]
        if "0" <= token <= "9":
            stack.append(token)
        elif token == "~":
            stack.append(stack.pop() + "~")
        else:
            right, left = stack.pop(), stack.pop()
            stack.append(right + "p" + left + "r" + token)
    return (stack[0] + "\n").encode("ascii")


def emit(spx: Path, source: str) -> bytes:
    expected = expected_plan(source)
    executable = spx.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        (root / "input.post").write_bytes(source.encode("utf-8"))
        result = run([str(executable), "input.post"], root, timeout=5)
    if (result.status, result.stdout, result.stderr) != (0, expected, b""):
        raise CheckedFailure("portable_grammar", "translator returned wrong plan or status")
    return result.stdout


def check_corpus(binary: Path, root: Path) -> dict:
    from postfix_grammar import CORPUS_COUNT, CORPUS_SHA256, corpus, corpus_digest

    words = corpus()
    if len(words) != CORPUS_COUNT or corpus_digest(words) != CORPUS_SHA256:
        raise CheckedFailure("portable_grammar", "corpus drift")
    accepted = 0
    path = root / "input.post"
    refusal = (2, b"", b"invalid expression\n")
    for source in words:
        path.write_bytes(source)
        try:
            evaluate(source)
        except Refusal:
            expected = refusal
        else:
            expected = (0, expected_plan(source.decode("ascii")), b"")
            accepted += 1
        result = run([str(binary), path.name], root, timeout=5)
        if (result.status, result.stdout, result.stderr) != expected:
            raise CheckedFailure("portable_grammar", f"wrong result for {source.hex()}")
    for args in ([], [path.name, path.name]):
        result = run([str(binary), *args], root, timeout=5)
        if (result.status, result.stdout, result.stderr) != refusal:
            raise CheckedFailure("portable_grammar", "wrong usage refusal")
    return {
        "accepted": accepted,
        "refused": len(words) - accepted,
        "corpus_sha256": CORPUS_SHA256,
        "usage_controls": 2,
    }
