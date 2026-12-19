"""Recount complete library replies and compact client requests from strict_delta_five_edit_trace."""

import argparse
import hashlib
import json
from pathlib import Path
from common import TokenCounter


def require(ok):
    if not ok:
        raise ValueError("incomplete or inconsistent strict law trace")


def frame(reply):
    schema = reply["schema"]
    if schema == "semaprax.strict-law-delta.v1":
        request = dict(
            method="delta",
            base=reply["base"],
            current=reply["current"],
            offset=reply["offset"],
            limit=50,
            max_bytes=65536,
        )
    elif schema == "semaprax.strict-law-expansion.v1":
        request = dict(
            method="expand", current=reply["current"], law=reply["law_id"], max_bytes=65536
        )
    elif schema == "semaprax.strict-law-workflow-summary.v1":
        request = dict(
            method="summary",
            revision=reply["candidate_revision"],
            offset=reply["offset"],
            limit=50,
            max_bytes=65536,
        )
    elif schema == "semaprax.strict-law-workflow-detail.v1":
        request = dict(
            method="detail",
            revision=reply["candidate_revision"],
            law=reply["law"]["law_id"],
            max_bytes=65536,
        )
    else:
        raise ValueError(schema)
    return (json.dumps(request, separators=(",", ":")) + "\n").encode()


def replay(rows):
    """Independently replay every page against the full, fresh 100-row view."""
    for row in rows:
        ordinary, delta = ([json.loads(p) for p in row[k]] for k in ("ordinary", "delta"))
        summaries = [p for p in ordinary if "laws" in p]
        changes = [p for p in delta if "changes" in p]
        require(len(summaries) == 2 and changes)
        current = {law["law_id"]: law["satisfied"] for p in summaries for law in p["laws"]}
        require(len(current) == 100)
        require(
            all(
                p["candidate_revision"] == summaries[0]["candidate_revision"]
                and p["policy_digest"] == summaries[0]["policy_digest"]
                for p in ordinary + delta
            )
        )
        if row["index"] == 0:
            previous = {law: True for law in current}
            handle = changes[0]["base"]
        offset = 0
        for i, page in enumerate(changes):
            require(page["base"] == handle and page["current"] == changes[0]["current"])
            require(page["offset"] == offset and page["publication_authority"] is False)
            for change in page["changes"]:
                previous[change["law_id"]] = change["current"]["satisfied"]
            offset += len(page["changes"])
            require(page["next_offset"] == (offset if i + 1 < len(changes) else None))
        require(previous == current and row["accepted"] is all(current.values()))
        handle = changes[0]["current"]
        if not row["accepted"]:
            require(delta[-1]["current"] == handle and delta[-1]["witness_values"] == "redacted")
            require(delta[-1]["law_id"] == ordinary[-1]["law"]["law_id"] == "calculator.reach000")


def recount(path):
    counter = TokenCounter()
    rows = [
        json.loads(line.split("DELTA_TRACE ", 1)[1])
        for line in path.read_text().splitlines()
        if "DELTA_TRACE " in line
    ]
    require(
        [(r["density"], r["index"]) for r in rows]
        == [(n, i) for n in (1, 2, 10, 25, 50, 100) for i in range(5)]
    )
    replay(rows)
    digest = hashlib.sha256(
        json.dumps(rows, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()
    data = {"schema": "semaprax.strict-law-token-trace.v1", "sha256": digest, "tokenizers": {}}
    for name in ("cl100k_base", "o200k_base"):
        cells = []
        for row in rows:
            ok = row["index"] in (2, 4)
            require(row["accepted"] is ok)
            cell = dict(density=row["density"], index=row["index"], accepted=ok)
            for route in ["ordinary", "delta"]:
                pages = row[route]
                replies = [json.loads(p) for p in pages]
                require(
                    all(
                        p["accepted"] is ok
                        and p["counts"]
                        == dict(required=100, satisfied=100 if ok else 100 - row["density"])
                        and p["source_authority"] is False
                        for p in replies
                    )
                )
                if route == "ordinary":
                    require(
                        len(pages) == 2 + int(not ok)
                        and [p["offset"] for p in replies[:2]] == [0, 50]
                    )
                else:
                    changes = [p for p in replies if "changes" in p]
                    require(changes and changes[-1]["next_offset"] is None)
                    require(sum(len(p["changes"]) for p in changes) == changes[0]["total_changes"])
                    require(len(pages) == len(changes) + int(not ok))
                cell[route] = dict(
                    calls=len(pages),
                    received=sum(counter.count(p.encode(), name) for p in pages),
                    sent=sum(counter.count(frame(p), name) for p in replies),
                )
            cells.append(cell)
        totals = []
        for n in (1, 2, 10, 25, 50, 100):
            entry = {"density": n}
            for route in ("ordinary", "delta"):
                entry[route] = {
                    k: sum(c[route][k] for c in cells if c["density"] == n)
                    for k in ("sent", "received", "calls")
                }
            totals.append(entry)
        data["tokenizers"][name] = dict(identity=counter.identity(name), edits=cells, totals=totals)
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("transcript", type=Path)
    print(json.dumps(recount(parser.parse_args().transcript), indent=2, sort_keys=True))
