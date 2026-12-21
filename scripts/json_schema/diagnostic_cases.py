"""Independent diagnostic expectations: rule, schema pointer, byte offset, path."""

GROUPS = {
    "independent": (
        {"type": "string", "const": 2, "minLength": 4, "not": {"type": "number"}},
        [
            (
                "1",
                [
                    ("type", "/type", 0, ""),
                    ("const", "/const", 0, ""),
                    ("not", "/not", 0, ""),
                ],
            ),
            ("2", [("type", "/type", 0, ""), ("not", "/not", 0, "")]),
            ('"a"', [("minLength", "/minLength", 0, ""), ("const", "/const", 0, "")]),
        ],
    ),
    "objects": (
        {
            "type": "object",
            "properties": {"a": {"type": "integer"}, "b": {"type": "string"}},
            "required": ["a", "b"],
        },
        [
            ('{"a":1,"b":"x"}', []),
            (
                "{}",
                [
                    ("required", "/required/0", 0, ""),
                    ("required", "/required/1", 0, ""),
                ],
            ),
            (
                r'{"\u0061":false,"b":0}',
                [
                    ("type", "/properties/a/type", 10, "/a"),
                    ("type", "/properties/b/type", 20, "/b"),
                ],
            ),
            ("[]", [("type", "/type", 0, "")]),
        ],
    ),
    "arrays": (
        {"type": "array", "items": {"type": "integer"}},
        [
            ("[1,2]", []),
            (
                "[false,null]",
                [("type", "/items/type", 1, "/0"), ("type", "/items/type", 7, "/1")],
            ),
        ],
    ),
    "reference": (
        {
            "$defs": {"number": {"type": "integer"}},
            "properties": {
                "a": {"$ref": "#/$defs/number"},
                "b": {"$ref": "#/$defs/number"},
            },
        },
        [
            (
                '{"a":false,"b":null}',
                [
                    ("type", "/$defs/number/type", 5, "/a"),
                    ("type", "/$defs/number/type", 15, "/b"),
                ],
            )
        ],
    ),
    "predicates": (
        {"anyOf": [{"type": "integer"}, {"type": "string"}], "not": {"type": "null"}},
        [
            ("false", [("anyOf", "/anyOf", 0, "")]),
            ("null", [("anyOf", "/anyOf", 0, ""), ("not", "/not", 0, "")]),
            ("1", []),
        ],
    ),
    "documents": (
        {"type": "integer"},
        [("1", []), ("1x", [("document", "", None, "")])],
    ),
    "oneof": (
        {"oneOf": [{"type": "number"}, {"type": "integer"}]},
        [
            ("1", [("oneOf", "/oneOf", 0, "")]),
            ("true", [("oneOf", "/oneOf", 0, "")]),
            ("1.5", []),
        ],
    ),
    "conditional": (
        {"if": {"type": "integer"}, "then": {"minimum": 5}, "else": {"type": "string"}},
        [
            ("1", [("minimum", "/then/minimum", 0, "")]),
            ("false", [("type", "/else/type", 0, "")]),
            ("5", []),
            ('"ok"', []),
        ],
    ),
    "contains": (
        {"type": "array", "contains": {"type": "integer"}, "minContains": 2},
        [("[false,1]", [("minContains", "/minContains", 0, "")]), ("[1,2]", [])],
    ),
    "fallback": (
        {"properties": {"a": {"type": "integer"}}, "unevaluatedProperties": False},
        [
            ('{"a":1,"z":2}', [("false", "/unevaluatedProperties", 11, "/z")]),
            ('{"a":1}', []),
            ('{"a":false,"z":2}', [("type", "/properties/a/type", 5, "/a")]),
        ],
    ),
    "additional": (
        {"additionalProperties": False},
        [
            ('{"x":1}', [("additionalProperties", "/additionalProperties", 5, "/x")]),
            ("{}", []),
        ],
    ),
    "names": (
        {"propertyNames": {"minLength": 2}},
        [
            (r'{"\u0061":1}', [("minLength", "/propertyNames/minLength", 1, "/a")]),
            ('{"ab":1}', []),
        ],
    ),
    "allof": (
        {"allOf": [{"type": "integer"}, {"type": "string"}]},
        [
            (
                "false",
                [("type", "/allOf/0/type", 0, ""), ("type", "/allOf/1/type", 0, "")],
            )
        ],
    ),
    "limits": (
        {"type": "number"},
        [("1e10001", [("limit", "", None, "")]), ("1", [])],
    ),
    "overlap": (
        {
            "properties": {"label": {"type": "number"}},
            "patternProperties": {"^la": {"type": "boolean"}},
            "dependentRequired": {"label": ["key"]},
        },
        [
            (
                '{"label":"x"}',
                [
                    ("type", "/properties/label/type", 9, "/label"),
                    ("type", "/patternProperties/^la/type", 9, "/label"),
                    ("dependentRequired", "/dependentRequired/label/0", 0, ""),
                ],
            )
        ],
    ),
    "nested": (
        {
            "properties": {
                "é/~": {
                    "prefixItems": [{"type": "string"}],
                    "items": {"type": "integer"},
                }
            }
        },
        [
            (
                ' {"é/~": [0, false]}',
                [
                    ("type", "/properties/é~1~0/prefixItems/0/type", 11, "/é~1~0/0"),
                    ("type", "/properties/é~1~0/items/type", 14, "/é~1~0/1"),
                ],
            )
        ],
    ),
    "positions": (
        {"contains": {"type": "string"}, "minContains": 0, "unevaluatedItems": False},
        [
            (
                '[1,"ok",2]',
                [
                    ("false", "/unevaluatedItems", 1, "/0"),
                    ("false", "/unevaluatedItems", 8, "/2"),
                ],
            )
        ],
    ),
    "recursive": (
        {"properties": {"next": {"$ref": "#"}}, "required": ["id"]},
        [
            (
                '{"next":{}}',
                [
                    ("required", "/required/0", 8, "/next"),
                    ("required", "/required/0", 0, ""),
                ],
            )
        ],
    ),
}
