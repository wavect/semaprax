"""Hand-labelled advanced RE2 cases shared by both implementations."""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import variants_probe


def schema(pattern):
    return json.dumps({"pattern": pattern}, ensure_ascii=False).encode()


def doc(value):
    return json.dumps(value, ensure_ascii=False).encode()


CASES = []
EXPECTED = []
for pattern, rows in [
    (r"^(cat|dog)s?$", [("cats", True), ("dogs", True), ("bird", False)]),
    (r"(?i)^hello$", [("HELLO", True), ("hello!", False)]),
    (r"\bcat\b", [("a cat!", True), ("cater", False)]),
    (r"^\p{Greek}+$", [("αβ", True), ("abc", False)]),
    (r"^a{33,40}$", [("a" * 33, True), ("a" * 32, False)]),
    (r"(?m)^end$", [("start\nend\n", True), ("ending", False)]),
    (r"^[[:digit:]]+$", [("123", True), ("12a", False)]),
]:
    for value, valid in rows:
        CASES.append((f"case-{len(CASES)}", schema(pattern), doc(value), valid))
        EXPECTED.append("valid" if valid else "invalid:=pattern")

OBJECT = b'{"patternProperties":{"^a":{"type":"string"}},"additionalProperties":false}'
CASES.extend(
    [
        ("escaped-label", OBJECT, b'{"a/b":1}', False),
        ("ordered-labels", OBJECT, b'{"a~b":1,"other":0}', False),
    ]
)
EXPECTED.extend(
    ["invalid:/a~1b=type", "invalid:/a~0b=type,/other=additionalProperties"]
)

if __name__ == "__main__":
    sys.exit(
        variants_probe.main(
            CASES,
            EXPECTED,
            lambda upstream, repeat: variants_probe.source(upstream, repeat, CASES),
            multiple=True,
        )
    )
