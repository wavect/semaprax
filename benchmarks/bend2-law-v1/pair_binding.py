"""One serial-to-parallel edit. Count exact authored and compiler-formatted bytes."""
import argparse
import hashlib
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "cross-language-v1"))
from repair_context.common import PINNED_TOKENIZERS, TokenCounter

REVISION = "9765a6422cea821318bad5e97842e9852440a4e5"
FIXTURES = HERE / "fixtures/pair-binding-v1"
RAW = HERE / "evidence/pair-binding-canonical-v1.jsonl"
NAMES = ["serial", "projected", "inline", "bound"]


def read(raw=RAW, revision=REVISION):
    rows = [json.loads(line) for line in raw.read_bytes().splitlines()]
    if [r["input"] for r in rows] != NAMES or any(r.keys() != {"input", "canonical"} for r in rows):
        raise ValueError("unmatched formatting observations")
    counter = TokenCounter()

    def cost(data):
        return dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest(),
                    **{k: counter.count(data, k) for k in PINNED_TOKENIZERS})

    result = {}
    base = (FIXTURES / "serial.spx").read_bytes()
    prefix = b"    let cents = 100;\n"
    for row in rows:
        key = row["input"]
        authored = (FIXTURES / f"{key}.spx").read_bytes()
        canonical = row["canonical"].encode("utf-8")
        stop = b"\n}\n" if key == "inline" else b"    if goods > fee"
        if authored.count(prefix) != 1 or base.count(prefix) != 1:
            raise ValueError("edit start")
        start = base.index(prefix) + len(prefix)
        end = authored.index(stop, start) + int(key == "inline")
        old_end = base.index(stop, start) + int(key == "inline")
        if authored[:start] != base[:start] or authored[end:] != base[old_end:]:
            raise ValueError("unrelated source edit")
        for text in [authored, canonical]:
            if text.count(b"parallel(") != int(key != "serial") or any(
                text.count(f'@id("pricing.{name}")'.encode()) != 1 for name in ("net", "tax", "main")
            ):
                raise ValueError("identity or call count")
        result[key] = dict(authored=cost(authored), canonical=cost(canonical),
                           replace=cost(base[start:old_end]), insert=cost(authored[start:end]))
    return dict(revision=revision, vocabularies=PINNED_TOKENIZERS, inputs=result,
                observation_sha256=hashlib.sha256(raw.read_bytes()).hexdigest())


def recount(observation, revision):
    """The compiler may change only the canonical bound arm in this comparison."""
    baseline = read()
    if baseline != json.loads((HERE / "evidence/pair-binding-cost-v1.json").read_bytes()):
        raise ValueError("previous cost receipt changed")
    current = read(observation, revision)
    for name in NAMES:
        for column, old in baseline["inputs"][name].items():
            if (name, column) != ("bound", "canonical") and current["inputs"][name][column] != old:
                raise ValueError(f"unrelated edit to {name} {column}")
    return current


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compact", action="store_true", help="recount the v2 observation")
    args = parser.parse_args()
    if args.compact:
        receipt = HERE / "evidence/pair-binding-compiler-v2.txt"
        revision = receipt.read_text(encoding="ascii").strip()
        if len(revision) != 40 or set(revision) - set("0123456789abcdef") or revision == REVISION:
            parser.error("the compact observation needs a distinct full Git revision")
        result = recount(HERE / "evidence/pair-binding-canonical-v2.jsonl", revision)
    else:
        result = read()
    print(json.dumps(result, indent=2, sort_keys=True))
