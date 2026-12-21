"""Independent expected schema locations, including errors inside reused rules."""

import json
from pathlib import Path

import generate as g
import scale

RELEASE = (
    Path(__file__).resolve().parents[2]
    / "benchmarks/cross-language-v1/ailang/regex/local.json"
)
PIN = "sha256:0472ff36637f1d9760d793fefb9f358538fd8b5b95d152c339b04d3f789443ca"
OK = ("ok", "")


def workload():
    return scale.envelope(), [
        ("{}", *OK),
        ('{"values":[0,10],"id":"go","extra":"ok","g1":{"g7":{"id":"ok"}}}', *OK),
        ('{"values":[0]}', "required", "/then/required/0"),
        ('{"tag":"X"}', "dependentRequired", "/dependentRequired/tag/0"),
        ('{"values":[11]}', "maximum", "/properties/values/items/maximum"),
        ('{"id":"GO"}', "pattern", "/properties/id/pattern"),
        ('{"g2":{"id":"GO"}}', "pattern", "/properties/g2/properties/id/pattern"),
        ('{"g2":{"id":1}}', "type", "/$defs/name/type"),
        (
            '{"g3":{"values":[-1]}}',
            "minimum",
            "/properties/g3/properties/values/items/minimum",
        ),
        ('{"g6":{"g47":{}}}', "required", "/properties/g6/properties/g47/required/0"),
        ('{"g6":{"g47":{"id":"ok"}}}', *OK),
        ('{"alien":1}', "const", "/additionalProperties/const"),
    ]


def mixed():
    return {
        "type": ["object", "null"],
        "propertyNames": {"minLength": 1, "pattern": "^[a-z]+$"},
        "$defs": {
            "box": {
                "$defs": {"x /~": {"anyOf": [{"type": "integer"}, {"type": "null"}]}}
            }
        },
        "properties": {
            "abc": {"$ref": "#/$defs/box/$defs/x%20~1~0", "minimum": 2},
            "list": {"items": {"type": ["integer", "null"]}, "minLength": 2},
        },
        "patternProperties": {"^a": {"type": "number"}, "c$": {"maximum": 5}},
        "additionalProperties": {"$ref": "#/$defs/box/$defs/x%20~1~0/anyOf/1"},
        "if": {"required": ["list"]},
        "then": {"required": ["abc"]},
    }, [
        ("{}", *OK),
        ("null", *OK),
        ("false", "type", "/type"),
        (r'{"\u0061bc":3,"list":[1,null],"more":null}', *OK),
        (r'{"\u0061bc":6}', "maximum", "/patternProperties/c$/maximum"),
        ('{"abc":1}', "minimum", "/properties/abc/minimum"),
        ('{"abc":null}', "type", "/patternProperties/^a/type"),
        ('{"abc":"1"}', "anyOf", "/$defs/box/$defs/x ~1~0/anyOf"),
        ('{"abc":3,"list":"a"}', "minLength", "/properties/list/minLength"),
        ('{"list":[]}', "required", "/then/required/0"),
        ('{"c":5.00000000000000001}', "maximum", "/patternProperties/c$/maximum"),
        ('{"ac":2.5}', *OK),
        ('{"ac":null}', "type", "/patternProperties/^a/type"),
        ('{"other":3}', "type", "/$defs/box/$defs/x ~1~0/anyOf/1/type"),
        ('{"":true}', "minLength", "/propertyNames/minLength"),
        (r'{"\u0041":false}', "pattern", "/propertyNames/pattern"),
        (r'{"abc":1,"\u0061bc":2}', "document", ""),
    ]


def coverage():
    return {
        "properties": {"c": True},
        "anyOf": [
            True,
            {"properties": {"a": {"type": "integer"}}},
            {"patternProperties": {"^b": True}},
        ],
        "unevaluatedProperties": False,
    }, [
        ('{"a":2,"bb":3,"c":null}', *OK),
        (r'{"\u0061":2}', *OK),
        ('{"a":false}', "unevaluatedProperties", "/unevaluatedProperties"),
        ('{"a":3,"z":2}', "unevaluatedProperties", "/unevaluatedProperties"),
        ("[]", *OK),
    ]


def coverage_reference():
    return {
        "$defs": {
            "record": {
                "properties": {"a": {"type": "integer"}},
                "patternProperties": {"^b": True},
            }
        },
        "$ref": "#/$defs/record",
        "properties": {"c": True},
        "unevaluatedProperties": False,
    }, [
        ('{"a":2,"bb":3,"c":null}', *OK),
        ('{"a":false}', "type", "/$defs/record/properties/a/type"),
        ('{"a":2,"z":3}', "unevaluatedProperties", "/unevaluatedProperties"),
        ("[]", *OK),
    ]


def coverage_chain():
    return {
        "$defs": {
            "root_tail": {"properties": {"a": True}},
            "root_head": {"$ref": "#/$defs/root_tail", "properties": {"h": True}},
            "left_tail": {"properties": {"x": {"type": "integer"}}},
            "left_head": {"$ref": "#/$defs/left_tail", "properties": {"l": True}},
            "right": {"properties": {"y": True}},
            "loser": {"required": ["never"], "additionalProperties": True},
        },
        "$ref": "#/$defs/root_head",
        "anyOf": [
            {"$ref": "#/$defs/left_head", "properties": {"q": True}},
            {"$ref": "#/$defs/right"},
            {"$ref": "#/$defs/loser"},
        ],
        "unevaluatedProperties": False,
    }, [
        ('{"a":1,"h":1,"x":2,"l":1,"q":1,"y":1}', *OK),
        ('{"x":false,"y":1}', "unevaluatedProperties", "/unevaluatedProperties"),
        ('{"y":1,"z":1}', "unevaluatedProperties", "/unevaluatedProperties"),
        ('{"never":1,"z":1}', *OK),
        ("[]", *OK),
    ]


def release(letters=False):
    data = RELEASE.read_bytes()
    assert g.digest(data) == PIN
    doc = json.loads(data)
    controls = {(c["pattern"], c["text"]): c for c in doc["controls"]}
    fields, cases, refused, normalized = {}, [], [], []
    for i, row in enumerate(doc["cases"]):
        pattern, text, expected = row["pattern"], row["text"], row["expected"]
        key = (pattern, text)
        if expected is None:
            try:
                g.Schema(g.encode({"pattern": pattern}), extended=True)
            except g.Refusal as e:
                assert e.code.startswith("pattern-") and e.path == "/pattern"
                refused.append(i)
                continue
            raise AssertionError(pattern)
        if key in controls:
            assert all(r["matched"] is not expected for r in row["runs"].values())
            normalized.append(i)
            row = controls[key]
        assert all(r["matched"] is expected for r in row["runs"].values())
        if (r"\p{L}" in pattern) != letters:
            continue
        name = fields.setdefault(pattern, f"p{len(fields)}")
        value = json.dumps({name: text}, ensure_ascii=True)
        cases.append(
            (value, *(OK if expected else ("pattern", f"/properties/{name}/pattern")))
        )
    assert refused == list(range(30, 35)) and normalized == [23, 25]
    assert len(cases) == (2 if letters else 28)
    if letters:
        cases.extend(
            [
                (r'{"p0":"\ud801\udc00"}', *OK),
                ('{"p0":"é"}', "pattern", "/properties/p0/pattern"),
            ]
        )
    return {
        "properties": {field: {"pattern": pattern} for pattern, field in fields.items()}
    }, cases
