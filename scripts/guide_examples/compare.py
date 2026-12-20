"""Compare a historical example receipt with a freshly checked guide query."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import search  # noqa: E402

HASH = re.compile(r"sha256:[0-9a-f]{64}\Z")


def historical(raw):
    search.require(len(raw) <= search.MAX_OUTPUT, "historical receipt too large")
    doc = json.loads(raw, object_pairs_hook=search.unique)
    search.require(
        type(doc) is dict
        and doc.get("schema") == "semaprax.guide-examples.v1"
        and doc.get("authority") == "none"
        and search.encode(doc) == raw
        and type(doc.get("compiler")) is str
        and HASH.fullmatch(doc["compiler"])
        and type(doc.get("guide")) is str
        and HASH.fullmatch(doc["guide"])
        and type(doc.get("query")) is str
        and 0 < len(doc["query"].encode()) <= 128
        and "\n" not in doc["query"]
        and "\r" not in doc["query"]
        and doc.get("mode") in ("positive", "diagnostic")
        and type(doc.get("rows")) is list
        and type(doc.get("total")) is int
        and doc["total"] == len(doc["rows"]) <= search.MAX_MATCHES,
        "invalid historical receipt",
    )
    search.require(
        set(doc)
        in (
            {
                "schema",
                "authority",
                "compiler",
                "guide",
                "query",
                "mode",
                "total",
                "rows",
            },
            {
                "schema",
                "authority",
                "compiler",
                "guide",
                "query",
                "mode",
                "total",
                "rows",
                "catalog",
            },
        ),
        "invalid historical fields",
    )
    if "catalog" in doc:
        search.require(
            type(doc["catalog"]) is str and HASH.fullmatch(doc["catalog"]),
            "invalid catalog digest",
        )
    previous = -1
    for row in doc["rows"]:
        search.require(
            type(row) is dict
            and set(row)
            == {"ordinal", "heading", "source", "source_sha256", "expected"}
            and type(row["ordinal"]) is int
            and row["ordinal"] > previous
            and type(row["heading"]) is str
            and bool(row["heading"])
            and row["heading"] == row["heading"].strip()
            and "\n" not in row["heading"]
            and "\r" not in row["heading"]
            and type(row["source"]) is str
            and 0 < len(row["source"].encode()) <= search.MAX_SOURCE
            and row["source"].endswith("\n")
            and "\r" not in row["source"]
            and "\0" not in row["source"]
            and row["source_sha256"] == search.digest(row["source"].encode())
            and doc["query"].casefold()
            in (row["heading"] + "\n" + row["source"]).casefold()
            and (
                row["expected"] is None
                or (
                    type(row["expected"]) is str
                    and re.fullmatch(r"SPX-[A-Z][0-9]{3}", row["expected"])
                )
            )
            and ((row["expected"] is None) == (doc["mode"] == "positive")),
            "invalid historical row",
        )
        previous = row["ordinal"]
    return doc


def compare(old_raw, compiler, scratch, *, run=search.invoke):
    old = historical(old_raw)
    fresh_raw = search.generate(
        compiler,
        old["query"],
        old["mode"],
        scratch,
        run=run,
        catalog="catalog" in old,
        allow_empty_guide=True,
    )
    fresh = historical(fresh_raw)
    # Position is explicit: reordered rows appear as changes, never inferred identity.
    rows = []
    for index in range(max(len(old["rows"]), len(fresh["rows"]))):
        before = old["rows"][index] if index < len(old["rows"]) else None
        after = fresh["rows"][index] if index < len(fresh["rows"]) else None
        if before != after:
            rows.append(dict(index=index, before=before, after=after))
    wire = search.encode(
        dict(
            schema="semaprax.guide-example-comparison.v1",
            authority="none",
            historical_receipt=search.digest(old_raw),
            historical_compiler=old["compiler"],
            historical_guide=old["guide"],
            historical_catalog=old.get("catalog"),
            current_receipt=search.digest(fresh_raw),
            current_compiler=fresh["compiler"],
            current_guide=fresh["guide"],
            current_catalog=fresh.get("catalog"),
            query=old["query"],
            mode=old["mode"],
            changes=rows,
            nonclaims=["historical_receipt_is_untrusted", "no_compatibility_verdict"],
        )
    )
    search.require(len(wire) <= search.MAX_OUTPUT, "comparison exceeds limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--historical", type=Path, required=True)
    parser.add_argument("--max-bytes", type=int, default=8192)
    args = parser.parse_args()
    try:
        search.require(
            args.historical.is_file()
            and args.historical.stat().st_size <= search.MAX_OUTPUT,
            "invalid historical file",
        )
        wire = compare(args.historical.read_bytes(), args.compiler, args.scratch)
        search.require(
            1 <= args.max_bytes <= search.MAX_OUTPUT and len(wire) <= args.max_bytes,
            "budget cannot hold complete comparison",
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"guide comparison refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
