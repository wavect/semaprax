"""Shared JSON Schema cases; expected validity follows Draft 2020-12."""

SCHEMA = b'{"$defs":{"count":{"type":"integer","minimum":9007199254740993}},"type":"object","properties":{"a/b":{"$ref":"#/$defs/count"},"name":{"type":"string","minLength":3}},"required":["a/b","name"]}'
CASES = [
    ("valid", SCHEMA, b'{"a/b":9007199254740993,"name":"abc"}', True),
    ("large-integer-below", SCHEMA, b'{"a/b":9007199254740992,"name":"abc"}', False),
    ("multiple-failures", SCHEMA, b'{"a/b":9007199254740992,"name":"x"}', False),
    ("missing", SCHEMA, b'{"name":"abc"}', False),
    ("wrong-type", SCHEMA, b'{"a/b":"bad","name":"abc"}', False),
]

EXPECTED = [
    "valid",
    "invalid:/a~1b=minimum",
    "invalid:/a~1b=minimum,/name=minLength",
    "invalid:=required",
    "invalid:/a~1b=type",
]
