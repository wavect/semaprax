"""Replay chosen updates against cold verdicts before counting NDJSON frames."""

from collections import Counter
import gzip
import json
from pathlib import Path

from common import PINNED_TOKENIZERS, TokenCounter, dumps, sha256, strict_json
from law_trace import frame, replay, require

ROOT = Path(__file__).resolve().parent
DENSITIES = (1, 2, 10, 25, 50, 100)


def load(name, marker):
    data = gzip.decompress((ROOT / "fixtures" / name).read_bytes())
    require(all(line.startswith(marker) for line in data.splitlines()))
    rows = [strict_json(line.removeprefix(marker), name) for line in data.splitlines()]
    require(
        [(r["density"], r["index"]) for r in rows] == [(n, i) for n in DENSITIES for i in range(5)]
    )
    return rows, sha256(data)


def cold(row):
    return {
        entry["law_id"]: [entry["satisfied"], entry["failure"], entry["obligation_id"], None]
        for page in row["ordinary"][:2]
        for entry in json.loads(page)["laws"]
    }


def validate(rows, updates):
    replay(rows)
    for i, (base, chosen) in enumerate(zip(rows, updates, strict=True)):
        require((base["density"], base["index"]) == (chosen["density"], chosen["index"]))
        require(chosen["update"].endswith("\n") and len(chosen["update"].encode()) <= 65536)
        msg = strict_json(chosen["update"].encode(), "update")
        delta = json.loads(base["delta"][0])
        require(
            msg["schema"] == "semaprax.strict-verdicts.v1"
            and msg["omitted"] == 0
            and msg["publication_authority"] is False
            and msg["source_authority"] is False
        )
        require(
            all(
                msg[k] == delta[k]
                for k in (
                    "base",
                    "current",
                    "policy_digest",
                    "base_revision",
                    "candidate_revision",
                    "accepted",
                    "counts",
                )
            )
        )
        require(
            msg["counts"] == dict(required=100, satisfied=sum(v[0] for v in cold(base).values()))
        )
        if base["index"] == 0:
            # Fifth edit restores the exact source of the held base.
            last = rows[i + 4]
            require(json.loads(last["delta"][0])["current"] == msg["base"])
            held = cold(last)
        if msg["mode"] == "patch":
            require(msg["removed"] == [])
            held.update(msg["rows"])
        else:
            require(msg["mode"] == "replace" and "removed" not in msg)
            held = dict(msg["rows"])
        require(held == cold(base) and len(held) == 100)
        require(msg["accepted"] is all(t[0] for t in held.values()))


def exchange(row, chosen):
    msg = json.loads(chosen["update"])
    request = dict(method="update", base=msg["base"], current=msg["current"], max_bytes=65536)
    yield (json.dumps(request, separators=(",", ":")) + "\n").encode(), chosen["update"].encode()
    if not row["accepted"]:
        expansion = row["delta"][-1]
        yield frame(json.loads(expansion)), expansion.encode()


def measure():
    rows, prior = load("strict-law-trace.log.gz", b"DELTA_TRACE ")
    updates, digest = load("strict-update.log.gz", b"UPDATE_TRACE ")
    validate(rows, updates)
    result = dict(baseline=prior, updates=digest, densities=[])
    counter = TokenCounter()
    for n in DENSITIES:
        cases = [(r, u) for r, u in zip(rows, updates, strict=True) if r["density"] == n]
        cell = dict(density=n, modes=Counter(json.loads(u["update"])["mode"] for _, u in cases))
        for name in PINNED_TOKENIZERS:
            cell[name] = {}
            for route in ("ordinary", "delta", "update"):
                pairs = [
                    pair
                    for r, u in cases
                    for pair in (
                        exchange(r, u)
                        if route == "update"
                        else [(frame(json.loads(page)), page.encode()) for page in r[route]]
                    )
                ]
                sent = sum(counter.count(req, name) for req, _ in pairs)
                received = sum(counter.count(reply, name) for _, reply in pairs)
                cell[name][route] = dict(
                    sent=sent, received=received, total=sent + received, calls=len(pairs)
                )
        result["densities"].append(cell)
    return result


if __name__ == "__main__":
    print(dumps(measure()).decode(), end="")
