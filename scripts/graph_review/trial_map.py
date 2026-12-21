"""Lossless target-state projection from live scalar pair trials."""

import argparse
from itertools import combinations, product
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pair_trials as pair
import regression
import review
from regression import require

STATES = ("sampled", "unreachable", "unknown", "unattempted")
VALUES = {"i": (-(1 << 63), -1, 0, 1, (1 << 63) - 1), "b": (False, True)}
TYPES = {"bool": "b", "i64": "i"}
SCHEMA = "semaprax.trial-map.v1"


def inventory(signature, strength=2):
    require(
        type(signature) is str
        and len(signature) <= 4
        and all(k in VALUES for k in signature),
        "invalid signature",
    )
    require(type(strength) is int and strength in (2, 3, 4), "invalid strength")
    yield []
    for size in range(1, strength + 1):
        for indices in combinations(range(len(signature)), size):
            for values in product(*(VALUES[signature[i]] for i in indices)):
                yield [[i, v] for i, v in zip(indices, values, strict=True)]


def unpack(signature, digits, strength=2):
    """Return each assignment, recorded solver state and observed-hit bit."""
    require(
        type(digits) is str and all(d in "1234567" for d in digits),
        "invalid coverage code",
    )
    return [
        (target, STATES[0 if digit == "5" else int(digit) & 3], bool(int(digit) & 4))
        for target, digit in zip(inventory(signature, strength), digits, strict=True)
    ]


def signature_of(row):
    if "parameters" in row:
        return "".join(TYPES[t] for t in row["parameters"])
    # The original full projection includes a singleton target for every
    # boundary. Its first value unambiguously distinguishes bool from i64.
    singles = {}
    for entry in row["targets"]:
        if len(entry["target"]) == 1:
            i, v = entry["target"][0]
            singles.setdefault(i, "b" if type(v) is bool else "i")
    return "".join(singles.values())


def project(row, strength=2):
    count = len(row["trials"])
    prefix = [row["id"], row["status"], count]
    if row["status"] == "unsupported":
        require(not row["targets"] and not count, "invalid unsupported row")
        return [*prefix, None, ""]
    signature = signature_of(row)
    samples = [r["arguments"] for r in row["trials"]]
    require(all(len(s) == len(signature) for s in samples), "arity drift")
    digits = []
    for target, entry in zip(
        inventory(signature, strength), row["targets"], strict=True
    ):
        require(review.encode(target) == review.encode(entry["target"]), "target drift")
        hits = [
            idx
            for idx, s in enumerate(samples)
            if all(s[i] == str(v).lower() for i, v in target)
        ]
        require(review.encode(hits) == review.encode(entry["covered_by"]), "hit drift")
        status = entry["status"]
        if status == "sampled":
            require(
                type(entry.get("sample")) is int and entry["sample"] in hits,
                "missing witness",
            )
        if status == "unreachable":
            require(not hits, "contradictory hits")
        queried = entry.get("queried", status != "unattempted")
        require(
            type(queried) is bool
            and (status == "sampled" or queried == (status != "unattempted")),
            "query drift",
        )
        digits.append(
            "5"
            if status == "sampled" and not queried
            else str(STATES.index(status) + 4 * bool(hits))
        )
    return [*prefix, signature, "".join(digits)]


def render(doc, budget=review.MAX_REPORT):
    raw = review.encode(doc)
    schemas = {
        "semaprax.pair-trials.v1": "ordinary",
        "semaprax.packed-pair-trials.v1": "packed",
        "semaprax.packed-interaction-trials.v1": "packed",
    }
    interaction = doc.get("schema") == "semaprax.packed-interaction-trials.v1"
    strength = doc.get("strength") if interaction else 2
    require(
        (type(strength) is int and strength in (3, 4))
        if interaction
        else "strength" not in doc,
        "invalid receipt strength",
    )
    require(
        doc["authority"] == "none"
        and doc["schema"] in schemas
        and len(raw) <= review.MAX_REPORT,
        "invalid full receipt",
    )
    out = review.encode(
        dict(
            schema="semaprax.interaction-trial-map.v1" if interaction else SCHEMA,
            authority="none",
            receipt=review.digest(raw),
            strategy=schemas[doc["schema"]],
            status=doc["status"],
            rows=[project(row, strength) for row in doc["rows"]],
            **({"strength": strength} if interaction else {}),
        )
    )
    require(
        type(budget) is int and len(out) <= budget <= review.MAX_REPORT,
        "response limit",
    )
    return out


def run(compiler, source, scratch, packed, verify, budget, strength=2):
    require(
        type(strength) is int
        and strength in (2, 3, 4)
        and (packed or strength == 2)
        and 0 < budget <= review.MAX_REPORT
        and all(p.is_absolute() for p in (compiler, source, scratch))
        and scratch.is_dir(),
        "invalid paths or budget",
    )
    prior = review.read(verify, review.MAX_REPORT) if verify is not None else None
    own = regression.file_digest(Path(__file__).resolve())
    doc = pair.generate(compiler, source, scratch, packed=packed, strength=strength)
    require(
        (
            doc.get("strength") == strength
            and type(doc.get("strength")) is int
            and doc.get("schema") == "semaprax.packed-interaction-trials.v1"
        )
        if strength > 2
        else (
            "strength" not in doc
            and doc.get("schema")
            == (
                "semaprax.packed-pair-trials.v1"
                if packed
                else "semaprax.pair-trials.v1"
            )
        ),
        "generated strategy drift",
    )
    wire = render(doc, budget)
    require(
        own == regression.file_digest(Path(__file__).resolve())
        and doc["tools"] == pair.tool_ids()
        and doc["compiler"] == regression.file_digest(compiler)
        and doc["source"] == review.digest(review.read(source, review.MAX_SOURCE)),
        "input drift",
    )
    require(
        prior is None or prior == wire == review.read(verify, review.MAX_REPORT),
        "stale coverage map",
    )
    return {"sampled": 0, "failure": 3, "incomplete": 4}[doc["status"]], wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--packed", action="store_true")
    parser.add_argument("--strength", type=int, choices=(2, 3, 4), default=2)
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        code, raw = run(
            args.compiler,
            args.source,
            args.scratch,
            args.packed,
            args.verify,
            args.max_bytes,
            args.strength,
        )
        sys.stdout.buffer.write(raw)
        return code
    except (
        ValueError,
        TypeError,
        KeyError,
        OSError,
        AttributeError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print("Coverage map refused.", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
