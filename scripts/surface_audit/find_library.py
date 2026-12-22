"""Read-only intent search over the checkout's generated library catalog."""

import argparse
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit

SCHEMA = "semaprax.library-search.v1"
# Additional search words, never declarations, effects or admission claims.
ALIASES = {
    "str": {"text"},
    "string": {"text"},
    "strings": {"text", "string"},
    "has": {"contains"},
    "membership": {"contains"},
    "substring": {"contains"},
    "buffers": {"bytes"},
    "vector": {"vec"},
    "list": {"vec"},
    "file": {"fs"},
    "files": {"fs"},
    "filesystem": {"fs"},
    "environment": {"env"},
}


def encode(value):
    return (json.dumps(value, separators=(",", ":"), sort_keys=True) + "\n").encode()


def terms(text):
    return set(re.findall("[a-z0-9]+", text.lower()))


def inventory(raw):
    catalog = audit.parse(raw)
    audit.require(
        type(catalog) is dict
        and catalog.get("schema") == "semaprax.standard-library-catalog.v1"
        and type(catalog.get("modules")) is list,
        "catalog schema",
    )
    modules = set()
    index = {}
    for module in catalog["modules"]:
        name = module["module"]
        audit.require(name and name not in modules, "duplicate or empty module")
        modules.add(name)
        for decl in module["declarations"]:
            identity = decl["id"]
            audit.require(
                identity and identity not in index, "duplicate or empty identity"
            )
            audit.expected_help(module, decl)
            row = {
                k: module[k]
                for k in (
                    "module",
                    "dependency",
                    "required_profile",
                    "targets",
                    "status",
                )
            }
            row.update({k: decl[k] for k in ("id", "name", "kind", "head", "effects")})
            for key in ("targets", "effects"):
                audit.require(
                    type(row[key]) is list
                    and all(type(t) is str and t for t in row[key]),
                    "catalog metadata",
                )
            audit.require(
                row["targets"]
                and all(
                    type(row[k]) is str and row[k]
                    for k in ("status", "id", "module", "kind", "name")
                ),
                "catalog metadata",
            )
            index[identity] = row
    audit.require(
        index and not modules.intersection(index), "empty or ambiguous catalog"
    )
    return audit.digest(raw), index


def select(index, query, target=None, profile=None, effect=None):
    audit.require(
        re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_. -]{0,127}", query)
        and query == query.strip(),
        "invalid query",
    )
    for key, value in (
        ("targets", target),
        ("required_profile", profile),
        ("effects", effect),
    ):
        if value is not None and not (key == "effects" and value == "none"):
            audit.require(
                any(
                    value in row[key]
                    if key != "required_profile"
                    else value == row[key]
                    for row in index.values()
                ),
                "unknown " + key,
            )
    if query in index:
        mode = "id"
        candidates = [index[query]]
    elif query.lower().startswith("std."):
        # Never split an unknown stable ID into fuzzy terms.
        mode = "module-or-missing-id"
        candidates = [row for row in index.values() if row["module"] == query]
    else:
        mode = "terms"
        wanted = [ALIASES.get(term, set()) | {term} for term in terms(query)]
        candidates = []
        for row in index.values():
            words = terms(" ".join(row[k] for k in ("id", "module", "name")))
            if all(word & words for word in wanted):
                candidates.append(row)
    rows = [
        row
        for row in candidates
        if (target is None or target in row["targets"])
        and (profile is None or profile == row["required_profile"])
        and (
            effect is None
            or (not row["effects"] if effect == "none" else effect in row["effects"])
        )
    ]
    rows.sort(key=lambda row: (row["name"] != query, row["id"]))
    return mode, rows


def page(
    catalog,
    query,
    *,
    target=None,
    profile=None,
    effect=None,
    max_bytes=2048,
    cursor=None,
):
    audit.require(
        type(max_bytes) is int and 256 <= max_bytes <= 16384, "invalid max-bytes"
    )
    revision, index = catalog
    mode, rows = select(index, query, target, profile, effect)
    # This checksum detects drift. All rows are public and no cursor grants access.
    context = [
        SCHEMA,
        revision,
        query,
        target,
        profile,
        effect,
        [r["id"] for r in rows],
    ]
    binding = audit.digest(encode(context))

    def continuation(n):
        return str(n) + "." + audit.digest(encode([binding, n]))[7:]

    start = 0
    if cursor is not None:
        audit.require(
            re.fullmatch(r"[1-9][0-9]{0,8}\.[0-9a-f]{64}", cursor), "invalid cursor"
        )
        start = int(cursor.split(".")[0])
        audit.require(
            start < len(rows) and continuation(start) == cursor, "stale cursor"
        )
    result = {
        "schema": SCHEMA,
        "catalog": revision,
        "mode": mode,
        "matches": len(rows),
        "offset": start,
        "next": None,
        "rows": [],
    }
    answer = encode(result)
    audit.require(len(answer) <= max_bytes, "budget too small")
    for n in range(start, len(rows)):
        result["rows"].append(rows[n])
        result["next"] = continuation(n + 1) if n + 1 < len(rows) else None
        candidate = encode(result)
        if len(candidate) > max_bytes:
            audit.require(n > start, "budget too small for a complete entry")
            break
        answer = candidate
    return answer


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("query")
    parser.add_argument("--target")
    parser.add_argument("--profile", help="provider profile")
    parser.add_argument("--effect", help="exact declared effect or none")
    parser.add_argument("--max-bytes", type=int, default=2048)
    parser.add_argument("--cursor")
    args = parser.parse_args()
    try:
        with audit.CATALOG.open("rb") as stream:
            catalog = inventory(stream.read(audit.MAX_OUTPUT + 1))
        reply = page(catalog, **vars(args))
    except (ValueError, KeyError, TypeError, RecursionError, OSError) as exc:
        parser.error(str(exc))
    sys.stdout.buffer.write(reply)


if __name__ == "__main__":
    main()
