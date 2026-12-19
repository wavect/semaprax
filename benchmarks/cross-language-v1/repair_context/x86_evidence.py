"""Cross-check both Linux receipts against the exact published cases."""

from pathlib import Path
import sys

from common import CheckedFailure, REPO_ROOT, dumps, sha256, strict_json
from exprc_pair import CASES

RECORDS = REPO_ROOT / "proofs/postfix"


def require(condition, detail):
    if not condition:
        raise CheckedFailure("x86_evidence", detail)


def compare(machine, upstream):
    require(len(machine["cases"]) == len(upstream["cases"]) == len(CASES), "case count")
    for fixture, local, other in zip(CASES, machine["cases"], upstream["cases"], strict=True):
        name, source, answer = fixture
        require(name == local["name"] == other["name"], "mismatched programs")
        require(sha256(source) == local["source"] == other["semaprax_input"]["sha256"], name)
        require(answer == local["value"] == other["value"], name)
        require(
            local["exit"] == 0
            and local["stdout"] == answer.to_bytes(8, "little", signed=True).hex(),
            name,
        )
        require(other["execution"]["stdout_sha256"] == sha256(f"{answer}\n".encode()), name)


def stable(data, kind):
    record = strict_json(data, kind)
    if kind == "x86":
        # Clang links the translator. Preserve its identity in the receipt but
        # only compare the emitted expression images across host tool updates.
        record.pop("translator")
    return dumps(record)


def verify(machine, upstream):
    compare(strict_json(machine, "x86"), strict_json(upstream, "exprc"))
    for data, kind in ((machine, "x86"), (upstream, "exprc")):
        published = (RECORDS / f"{kind}-observations.json").read_bytes()
        require(stable(data, kind) == stable(published, kind), f"{kind} observation drift")


if __name__ == "__main__":
    first, second = sys.argv[1:]
    verify(Path(first).read_bytes(), Path(second).read_bytes())
