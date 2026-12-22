"""Replay v4 expected error locations through all three local engines."""

import argparse
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify_extended import drivers, g, measure_cases  # noqa: E402


def decisions():
    schema = {
        "$defs": {
            "choice": {
                "if": {"properties": {"mode": {"const": True}}, "required": ["mode"]},
                "then": {"properties": {"yes": True}},
                "else": {"properties": {"no": True}},
                "dependentSchemas": {
                    "a/~": {"properties": {"a/~": True, "dependent": True}}
                },
            }
        },
        "allOf": [{"$ref": "#/$defs/choice"}],
        "unevaluatedProperties": False,
    }
    error = ("false", "/unevaluatedProperties")
    return schema, [
        ('{"mode":true,"yes":1}', "ok", ""),
        ('{"mode":true,"no":1}', *error),
        ('{"mode":false,"no":1}', *error),
        ('{"no":1}', "ok", ""),
        ('{"yes":1}', *error),
        (r'{"\u0061/~":1,"dependent":0}', "ok", ""),
        ('{"dependent":0}', *error),
        ('["nonobject"]', "ok", ""),
    ]


def isolation():
    # A failed outer alternative discards a successful inner match. The
    # successful inner fallback covers its entire object only under its guard.
    schema = {
        "anyOf": [
            {"anyOf": [{"properties": {"keep": True}}, {"properties": {"also": True}}]},
            {"required": ["enable"], "unevaluatedProperties": True},
            {"required": ["failed"], "oneOf": [{"properties": {"leak": True}}, False]},
        ],
        "not": {"not": {"properties": {"ignored": True}}},
        "unevaluatedProperties": False,
    }
    error = ("false", "/unevaluatedProperties")
    return schema, [
        ('{"keep":0,"also":1}', "ok", ""),
        ('{"enable":0,"extra":1}', "ok", ""),
        ('{"keep":0,"leak":1}', *error),
        ('{"ignored":0}', *error),
        ("{}", "ok", ""),
    ]


def evaluate(base, name):
    schema, cases = GROUPS[name]()
    return measure_cases(base, base / name, g.encode(schema), cases, annotations=True)


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--group", choices=GROUPS)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    if not __debug__ or not args.scratch.is_absolute():
        parser.error("use assertions and an absolute scratch directory")
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        drivers(base)
        names = [args.group] if args.group else GROUPS
        report = g.encode({name: evaluate(base, name) for name in names})
        if args.verify and args.verify.read_bytes() != report:
            raise SystemExit("annotation result drift")
        sys.stdout.buffer.write(report)


def arrays():
    """A nested alternative with failed-branch isolation and schema fallback."""
    schema = {
        "type": "array",
        "anyOf": [
            {"prefixItems": [{"type": "integer"}], "minItems": 1},
            {
                "allOf": [
                    {"contains": {"type": "string"}, "minContains": 0},
                    {"prefixItems": [{"type": "boolean"}]},
                ]
            },
        ],
        "unevaluatedItems": {"type": "null"},
    }
    bad = ("type", "/unevaluatedItems/type")
    return schema, [
        ("[1,null]", "ok", ""),
        ('[true,"x",null]', "ok", ""),
        ('[1,"x"]', *bad),
        ("[false,7]", *bad),
        ("[]", "ok", ""),
    ]


def objects():
    """A nested alternative and reference with a typed fallback."""
    schema = {
        "$defs": {"named": {"properties": {"ref": {"type": "string"}}}},
        "anyOf": [
            {"allOf": [{"$ref": "#/$defs/named"}, {"required": ["ref"]}]},
            {"properties": {"choice": {"type": "boolean"}}, "required": ["choice"]},
        ],
        "patternProperties": {"^x": {"type": "string"}},
        "unevaluatedProperties": {"type": "integer"},
    }
    bad = ("type", "/unevaluatedProperties/type")
    return schema, [
        ('{"ref":"ok","x1":"text","other":3}', "ok", ""),
        ('{"choice":true,"extra":4}', "ok", ""),
        ('{"ref":"ok","choice":true}', "ok", ""),
        ('{"ref":"ok","choice":"failed"}', *bad),
        ('{"ref":"ok","x1":3}', "type", "/patternProperties/^x/type"),
        ('{"ref":1}', "anyOf", "/anyOf"),
        ('{"choice":true,"extra":"bad"}', *bad),
    ]


def recursive():
    schema = {
        "type": "object",
        "properties": {"next": {"$ref": "#"}},
        "unevaluatedProperties": False,
    }
    bad = ("false", "/unevaluatedProperties")
    return schema, [
        ("{}", "ok", ""),
        ('{"next":{"next":{}}}', "ok", ""),
        ('{"next":{"next":{"stray":0}}}', *bad),
        ('{"next":0}', "type", "/type"),
        ('{"bad":1,"next":{}}', *bad),
    ]


def bundle():
    schema = {
        "$id": "https://example.org/schema/derived",
        "$ref": "./base",
        "$defs": {
            "base": {
                "$id": "./base",
                "$dynamicRef": "#fields",
                "$defs": {"fallback": {"$dynamicAnchor": "fields"}},
                "properties": {"id": True},
                "unevaluatedProperties": False,
            },
            "fields": {
                "$dynamicAnchor": "fields",
                "properties": {"label": {"type": "string"}},
            },
        },
    }
    return schema, [
        ('{"id":1,"label":"ok"}', "ok", ""),
        ('{"label":1}', "type", "/$defs/fields/properties/label/type"),
        ('{"label":"ok","extra":0}', "false", "/$defs/base/unevaluatedProperties"),
    ]


def positions():
    # Unequal prefixes, a nested successful fallback and an items branch.
    schema = {
        "anyOf": [
            {"prefixItems": [True]},
            {"prefixItems": [True, {"type": "string"}]},
            {"prefixItems": [{"type": "boolean"}], "items": {"type": "number"}},
            {"allOf": [{"unevaluatedItems": {"type": "null"}}]},
        ],
        "unevaluatedItems": False,
    }
    bad = ("false", "/unevaluatedItems")
    return schema, [
        ('[1,"ok"]', "ok", ""),
        ("[1,2]", *bad),
        ("[true,2,3]", "ok", ""),
        ('[true,2,"bad"]', *bad),
        ("[null,null]", "ok", ""),
        ("{}", "ok", ""),
    ]


GROUPS = {
    f.__name__: f
    for f in (arrays, objects, decisions, isolation, recursive, bundle, positions)
}

if __name__ == "__main__":
    main()
