"""Shared regular expression and property matching checks on decoded JSON."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import variants_probe  # noqa: E402

TEXT = rb'{"pattern":"^a[0-9]+$"}'
LETTER = rb'{"pattern":"^\\p{L}+$"}'
OBJECT = rb'{"patternProperties":{"^a":{"type":"string"},"z$":{"pattern":"^ok"}},"additionalProperties":false}'
CASES = [
    ("digits", TEXT, b'"a19"', True),
    ("anchored", TEXT, b'"xa19"', False),
    ("short", TEXT, b'"a"', False),
    ("escaped", TEXT, rb'"\u0061\u0031"', True),
    ("nonstring", TEXT, b"null", True),
    ("letters", LETTER, '"é東京"'.encode(), True),
    ("letter-escape", LETTER, rb'"\u00e9"', True),
    ("letter-astral", LETTER, rb'"\ud801\udc00"', True),
    ("nonletter", LETTER, rb'"\ud83d\ude80"', False),
    ("overlap", OBJECT, b'{"az":"ok"}', True),
    ("second-fails", OBJECT, b'{"az":"bad"}', False),
    ("first-fails", OBJECT, b'{"az":5}', False),
    ("fallback", OBJECT, b'{"z":"ok","q":1}', False),
    ("escaped-key", OBJECT, rb'{"a\u007a":"bad"}', False),
    ("ordered", OBJECT, b'{"az":"bad","az2":3}', False),
]
EXPECTED = [
    "valid",
    "invalid:=pattern",
    "invalid:=pattern",
    "valid",
    "valid",
    "valid",
    "valid",
    "valid",
    "invalid:=pattern",
    "valid",
    "invalid:/az=pattern",
    "invalid:/az=type",
    "invalid:/q=additionalProperties",
    "invalid:/az=pattern",
    "invalid:/az=pattern,/az2=type",
]

if __name__ == "__main__":
    sys.exit(
        variants_probe.main(
            CASES,
            EXPECTED,
            lambda upstream, repeat: variants_probe.source(upstream, repeat, CASES),
            multiple=True,
        )
    )
