"""Measure complete sort and merge fixtures before and after direct postconditions."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from measure_source import PINNED_TOKENIZERS, TokenCounter, cost  # noqa: E402
from verify import HERE, PIN, require, upstream  # noqa: E402

BASE = "eee046f0521b79798385a8c7108961fbb300d672"


DIRECT = "a1ee6fd9634097d0e059d68fa70eae22deb1c263"


def snapshot(revision, name):
    return subprocess.check_output(
        [
            "git",
            "--no-replace-objects",
            "show",
            f"{revision}:benchmarks/cross-language-v1/kodo/{name}",
        ],
        cwd=HERE,
        timeout=15,
    )


def compare(repo):
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == "0.12.0" for pin in pins), "tokenizer version"
    )
    rows = []
    for task in ("v019", "v020"):
        name = f"collections_spx/{task}.spx"
        previous = snapshot(BASE, name)
        current = snapshot(DIRECT, name)
        solution = upstream(repo, f"solutions/{task}.ko")
        require(
            previous.count(b"fn require_length(") == 1
            and b"require_length" not in current,
            "fixture lane",
        )
        require(current.count(b"ensures vec_len<i64>(result)") == 1, "result assertion")
        rows.append(
            {
                "task": task,
                **{
                    key: cost(counter, data)
                    for key, data in (
                        ("helper", previous),
                        ("direct", current),
                        ("kodo", solution),
                    )
                },
            }
        )
    return {
        "schema": "semaprax.kodo-length-source.v1",
        "before": BASE,
        "upstream": PIN,
        "tokenizers": pins,
        "files": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kodo", required=True, type=Path)
    print(
        json.dumps(
            compare(parser.parse_args().kodo.resolve(strict=True)),
            sort_keys=True,
            indent=2,
        )
    )
