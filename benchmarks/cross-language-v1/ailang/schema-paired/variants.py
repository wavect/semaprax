"""Shared, dynamically varied Draft 2020-12 schema cases."""

OBJECT = b'{"type":"object","properties":{"name":{"type":"string","minLength":2,"maxLength":3},"age":{"type":"integer","minimum":1}},"required":["name"],"additionalProperties":true}'
ARRAY = b'{"type":"array","items":{"type":"integer"},"minItems":2,"maxItems":3,"uniqueItems":true}'
UNION = b'{"type":["string","null"],"enum":["ok",null]}'
BOUNDS = b'{"type":"number","exclusiveMinimum":0,"exclusiveMaximum":10}'
REF = b'{"$defs":{"label":{"type":"string","const":"yes"}},"type":"object","properties":{"answer":{"$ref":"#/$defs/label"}},"minProperties":1,"maxProperties":2}'
EXTRA = b'{"type":"object","additionalProperties":{"type":"boolean"}}'
CASES = [
    ("object-valid", OBJECT, '{"name":"éa","age":2}'.encode(), True),
    ("object-short-unicode", OBJECT, '{"name":"é"}'.encode(), False),
    ("object-long", OBJECT, b'{"name":"abcd"}', False),
    ("object-required", OBJECT, b"{}", False),
    ("array-valid", ARRAY, b"[1,2]", True),
    ("array-short", ARRAY, b"[1]", False),
    ("array-long", ARRAY, b"[1,2,3,4]", False),
    ("array-item", ARRAY, b'[1,"x"]', False),
    ("array-duplicate", ARRAY, b"[1,1]", False),
    ("union-null", UNION, b"null", True),
    ("union-enum", UNION, b'"no"', False),
    ("union-type", UNION, b"1", False),
    ("bounds-valid", BOUNDS, b"5", True),
    ("bounds-min", BOUNDS, b"0", False),
    ("bounds-max", BOUNDS, b"10", False),
    ("ref-valid", REF, b'{"answer":"yes"}', True),
    ("ref-const", REF, b'{"answer":"no"}', False),
    ("ref-min-properties", REF, b"{}", False),
    ("ref-max-properties", REF, b'{"a":1,"b":2,"c":3}', False),
    ("extra-valid", EXTRA, b'{"flag":true}', True),
    ("extra-type", EXTRA, b'{"flag":1}', False),
]
EXPECTED = [
    "valid",
    "invalid:/name=minLength",
    "invalid:/name=maxLength",
    "invalid:=required",
    "valid",
    "invalid:=minItems",
    "invalid:=maxItems",
    "invalid:/1=type",
    "invalid:=uniqueItems",
    "valid",
    "invalid:=enum",
    "invalid:=type,=enum",
    "valid",
    "invalid:=exclusiveMinimum",
    "invalid:=exclusiveMaximum",
    "valid",
    "invalid:/answer=const",
    "invalid:=minProperties",
    "invalid:=maxProperties",
    "valid",
    "invalid:/flag=type",
]
