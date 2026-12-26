"""Count complete scalar lookup programs and verify their interpreter results.

Use Python -IB with tiktoken 0.12.0 and both vocabularies cached offline.
Only the four new programs run here. Historical counts include source-only
AiLang attempts whose recorded build failed, excluded from matched totals.
"""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent / folder) for folder in ("repair_context", "kodo")]
from common import PINNED_TOKENIZERS, TokenCounter, compiler_argv, file_sha256, run  # noqa: E402
from measure_source import cost, require  # noqa: E402

PINS = {
    "local.json": "sha256:ba7e81f23276555b427208565c49c89bd76a26716c5b33a11b6a9fd014ec8907",
    "../ailangcore/text.json": "sha256:81536d600c729bc5069519cfc94e02d133d51ac1b072d83dd9a644731ea97f1f",
}
MESSAGE = "Aé🙂e\u0301é"
MATCHED = ("prefix", "repeat")
METRICS = ("bytes", *PINNED_TOKENIZERS)


def cases(text):
    yield "prefix", "byte_offset(3)", len(text[:3].encode())
    yield "repeat", "find_scalar('é', 2)", text.find("é", 2)
    for name, ordinal in (("astral", 2), ("past", 6)):
        yield name, f"scalar_at({ordinal})", ord(text[ordinal]) if ordinal < len(text) else -1


def measure(compiler, work):
    for path, digest in PINS.items():
        require(file_sha256(HERE / path) == digest, f"receipt drift: {path}")
    old, peer = (json.loads((HERE / path).read_bytes()) for path in PINS)
    require(peer["message"] == MESSAGE, "Unicode input changed")
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(pins == old["tokenizers"], "tokenizer drift")
    rows = {}
    path = work / "app.spx"
    for name, method, expected in cases(MESSAGE):
        case = peer["cases"][name]
        require(case["expected"] == expected, f"{name}: oracle drift")
        source = f'fn main() -> int {{\n    "{MESSAGE}".{method}\n}}\n'.encode()
        path.write_bytes(source)
        result = run([*compiler, "run", str(path)], work, timeout=30, max_stdout=128)
        require(
            result.status == 0 and result.stdout == f"{expected}\n".encode() and not result.stderr,
            f"{name}: expected {expected}, observed {result}",
        )
        require(path.read_bytes() == source, f"{name}: source drift")
        aos = case["source"]["app.aos"]
        counts = cost(counter, aos["text"].encode())
        require(all(counts[k] == aos[k] for k in METRICS), f"{name}: peer counts")
        status = case["ai"]["build"]["exit"]
        require(status == (0 if name in MATCHED else 2), f"{name}: peer status")
        row = rows[name] = {
            "expected": expected,
            "interpreter_stdout": result.stdout.decode(),
            "source": source.decode(),
            "current": cost(counter, source),
            "peer_build_exit_recorded": status,
        }
        if name in MATCHED:
            fixture = (HERE / "short" / f"ailangcore_text_{name}.spx").read_bytes()
            previous, = [
                r for r in old["rows"]
                if r["suite"] == "ailangcore" and r["task"] == "text_" + name
            ]
            row["previous_short"] = cost(counter, fixture)
            require(row["previous_short"] == previous["short"], f"{name}: short fixture")
            require(previous["expected"] == expected, f"{name}: short result")
            row["peer"] = counts
        else:
            row["peer_unbuilt_source_only"] = counts
    return {
        "schema": "semaprax.ordinal-source-tokens.v1",
        "compiler_sha256": file_sha256(Path(compiler[0])),
        "tokenizers": pins,
        "receipts": PINS,
        "previous_short_revision": old["source_commit"],
        "peer_revision": peer["tools"]["upstream"],
        "cases": rows,
        "matched_cases": MATCHED,
        "matched_totals": {
            form: {k: sum(rows[name][form][k] for name in MATCHED) for k in METRICS}
            for form in ("current", "previous_short", "peer")
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    require(args.compiler.is_absolute() and args.scratch.is_absolute(), "absolute paths required")
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        tempfile.tempdir = os.environ["TMPDIR"] = root
        print(json.dumps(measure(compiler_argv(args.compiler), Path(root)), indent=1, sort_keys=True))


if __name__ == "__main__":
    main()
