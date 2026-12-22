"""Recheck the three pinned data sets without executing either compiler."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as live
import corpus as c
import drafts
from compare import encode, read, require, review, digest, check

LIB = c.ROOT / "scripts/surface_audit"
sys.path.insert(0, str(LIB))
import measure_library as search  # noqa: E402

PINS = {
    "observed": (
        c.HERE / "observed.json",
        "9f30da1a2474d49f368435eca889a0d04e4432193b16cfd4d9b54371808140cf",
    ),
    "drafts": (
        c.HERE / "drafts.json",
        "fbc9e3ad6c2478ae62824ad737bd36775adfa62665fc1eb7e50ee7ad888f87ba",
    ),
    "library": (
        LIB / "library-search.json",
        "e4a32991a8e949bb94035824ffa571c1748d4d3838cfaa78b095ffa976e0286e",
    ),
}


def archive():
    result = {}
    for key, (path, pin) in PINS.items():
        raw = read(path, 1 << 20)
        require(digest(raw) == "sha256:" + pin, "archive bytes changed")
        result[key] = check.parse_json(raw.decode())
    return result


def audit_library(doc, compiler):
    require(doc["inputs"]["compiler"] == compiler, "library compiler mismatch")
    broad = c.ROOT / "docs/STANDARD-LIBRARY-CATALOG.md"
    for path in (
        broad,
        search.CATALOG,
        LIB / "measure_library.py",
        LIB / "find_library.py",
        LIB / "audit.py",
    ):
        require(
            review._file_digest(path) == doc["inputs"][path.name],
            "catalog or search drift",
        )
    require(doc["all_help_bytes"] == broad.stat().st_size, "catalog length")
    catalog = search.find.inventory(search.CATALOG.read_bytes())
    for item, (query, opts, _, ids) in zip(doc["cases"], search.CASES, strict=True):
        page = search.find.page(catalog, query, **opts)
        results = check.parse_json(page.decode())
        require(
            results["next"] is None
            and [r["id"] for r in results["rows"]] == ids == item["ids"],
            "library result drift",
        )
        require(
            item["page_bytes"] == len(page) and item["page_digest"] == digest(page),
            "search page mismatch",
        )


def audit(doc, enc):
    data = doc["observed"]
    compiler = data["tools"]["compiler"]
    require(
        data["schema"] == "semaprax.thera.comparison.v1"
        and data["thera_revision"] == c.THERA,
        "wrong study",
    )
    require(
        data["tools"]["drivers"] == live.local_pins()
        and data["tools"]["frontend"] == live.FRONTEND
        and data["tools"]["sdk"] == live.SDK,
        "producer drift",
    )
    rows = data["cases"]
    cases = live.sources()
    require(set(rows) == {k for k, _, _ in cases}, "case inventory")
    for key, value, pair in cases:
        row = rows[key]
        require(
            row["source"] == {k: c.measure(v, enc) for k, v in pair.items()},
            "source count drift",
        )
        c.agree(row["spx"]["lanes"], value)
        require(row["expected"] == c.expected(value), "wrong oracle")
        if "thera" in pair:
            require(
                row["thera"] == {"exit": 0, "stdout": f"{value}\n", "stderr": ""},
                "Thera output drift",
            )
        else:
            require("thera" not in row, "unpaired result")
    require(data["totals"] == c.totals(rows), "totals mismatch")
    require(
        data["upstream"]["order"]["stdout"] == "x\ny\n"
        and data["upstream"]["empty"]["exit"] == 0,
        "upstream changed",
    )
    expected = {
        "schema": "semaprax.thera.draft.v1",
        "compiler": compiler,
        **drafts.measure(enc),
    }
    require(doc["drafts"] == expected, "draft drift")
    audit_library(doc["library"], compiler)
    require(encode(doc) == encode(archive()), "unrecognized archive")


if __name__ == "__main__":
    try:
        audit(archive(), c.encoders())
    except (ValueError, TypeError, OSError, KeyError, IndexError) as err:
        sys.exit(f"archive refused: {err}")
    print(
        "Checked 20 three-engine cases, 12 paired Thera outputs, 12 draft costs and 9 library lookups."
    )
