"""Standard-library-only offline integrity and row checks for local.json."""

import hashlib
import importlib.util
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("equality_fixtures", ROOT / "fixtures.py")
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)
PIN = "65f81e2e669cc2122075b74895377ad6f964c8f62af8089b3725e4c9c18be3ff"
MODES = {"default", "bytecode", "strict"}
DRIVERS = {
    "fixtures.py",
    "measure.py",
    "../json/measure.py",
    "../integers/measure.py",
    "../integers/run.sb",
}
# Observed results for this release. These differ from the schema oracle.
EQUAL = {
    "same-integer",
    "decimal-exponent",
    "signed-float-zero",
    "fraction",
    "near-integer",
    "decimal-alias",
    "outside-i64",
    "huge-adjacent",
    "underflow",
    "null",
    "boolean",
    "escaped-string",
    "surrogate-pair",
    "whitespace",
    "escaped-key",
    "lone-surrogate",
}
ERRORS = {
    "overflow": ("left", "json: number 1e400 out of float64 range"),
    "bad-left": (
        "left",
        "invalid json: invalid character ']' looking for beginning of value",
    ),
    "bad-right": ("right", "decode: trailing data at offset 5"),
}


def require(ok, label):
    if not ok:
        raise ValueError(label)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def validate(cases):
    require(len(cases) == len(fixtures.CASES) == 40, "case count")
    for record, (name, left, right, expected) in zip(
        cases, fixtures.CASES, strict=True
    ):
        require(
            (record["name"], record["left"], record["right"]) == (name, left, right),
            name,
        )
        require(record["expected"] is expected is fixtures.reference(left, right), name)
        require(record["source"] == fixtures.source(left, right), name)
        require(set(record["runs"]) == MODES, name)
        for row in record["runs"].values():
            require(row == record["runs"]["default"], name)
            require(
                type(row["exit"]) is int and row["exit"] == 0 and row["stderr"] == "",
                name,
            )
            if name in ERRORS:
                side, message = ERRORS[name]
                require(row["decodeError"] == side and row["equal"] is None, name)
                require(row["stdout"] == f'Err(("{side}", "{message}"))\n', name)
            else:
                equal = name in EQUAL
                require(row["decodeError"] is None and row["equal"] is equal, name)
                require(
                    row["stdout"].startswith(f"Ok(({str(equal).lower()}, J")
                    and row["stdout"].endswith("))\n"),
                    name,
                )


def verify(raw):
    doc = json.loads(raw)
    validate(doc["cases"])
    require(set(doc["drivers"]) == DRIVERS, "drivers")
    for path in DRIVERS:
        require(digest((ROOT / path).read_bytes()) == doc["drivers"][path], path)
    # This also pins full constructor renderings, costs, summary and version.
    require(digest(raw) == PIN, "receipt bytes")
    return doc


if __name__ == "__main__":
    verify((ROOT / "local.json").read_bytes())
    print("verified 40 ordered pairs and 120 release runs")
