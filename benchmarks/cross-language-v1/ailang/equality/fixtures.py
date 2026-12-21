"""Ordered JSON texts and independent equality expectations for this bounded corpus."""

from decimal import Decimal
import json

# None identifies invalid controls under the strict, unique-key input policy.
CASES = (
    ("same-integer", "1", "1", True),
    ("integer-decimal", "1", "1.0", True),
    ("integer-exponent", "30", "3e1", True),
    ("decimal-exponent", "30.0", "3e1", True),
    ("signed-integer-zero", "-0", "0", True),
    ("signed-float-zero", "-0.0", "0.0", True),
    ("fraction", "0.125", "125e-3", True),
    ("distinct-fractions", "-0.5", "0.5", False),
    ("near-integer", "1.0000000000000001", "1.0", False),
    ("distinct-integers", "9007199254740992", "9007199254740993", False),
    ("decimal-alias", "9007199254740992.0", "9007199254740993.0", False),
    ("same-large-value", "9007199254740993", "9007199254740993.0", True),
    ("signed-min", "-9223372036854775808", "-9223372036854775808.0", True),
    ("outside-i64", "9223372036854775808", "9223372036854775809", False),
    (
        "huge-adjacent",
        "10000000000000000000000000000000000000000",
        "10000000000000000000000000000000000000001",
        False,
    ),
    ("overflow", "1e400", "10e399", True),
    ("underflow", "1e-400", "0.0", False),
    ("null", "null", "null", True),
    ("boolean", "true", "true", True),
    ("boolean-number", "true", "1", False),
    ("false-zero", "false", "0", False),
    ("string-number", '"1"', "1", False),
    ("escaped-string", r'"\u0061\/b"', '"a/b"', True),
    ("surrogate-pair", r'"\ud83d\ude00"', '"😀"', True),
    ("combining-mark", r'"e\u0301"', '"é"', False),
    ("whitespace", " [1, true, null] ", "[1,true,null]", True),
    ("array-order", "[1,2]", "[2,1]", False),
    ("array-count", "[1,1]", "[1]", False),
    ("array-numbers", "[1,2]", "[1.0,2e0]", True),
    ("empty-containers", "[]", "{}", False),
    ("object-order", '{"a":1,"b":2}', '{"b":2,"a":1}', True),
    ("object-values", '{"a":1,"b":2}', '{"a":2,"b":1}', False),
    ("escaped-key", r'{"\u0061":[true]}', '{"a":[true]}', True),
    ("nested-order", '{"o":[{"a":1,"b":2}]}', '{"o":[{"b":2,"a":1}]}', True),
    ("nested-numbers", '{"o":[{"a":1,"b":2}]}', '{"o":[{"a":1.0,"b":2e0}]}', True),
    (
        "deep",
        '{"a":[{"b":{"x":[1,2.5],"y":false}}]}',
        '{"a":[{"b":{"y":false,"x":[1.00,25e-1]}}]}',
        True,
    ),
    ("bad-left", "[1,]", "[]", None),
    ("bad-right", "true", "true false", None),
    ("duplicate-key", r'{"a":1,"\u0061":2}', '{"a":2}', None),
    ("lone-surrogate", r'"\ud800"', r'"\ufffd"', None),
)


def reference(left, right):
    """Compare exact decimals, sets of object members and ordered array elements."""

    def object_pairs(pairs):
        obj = dict(pairs)
        if len(pairs) != len(obj):
            raise ValueError("duplicate key")
        return obj

    def reject(token):
        raise ValueError(token)

    def value(x):
        if isinstance(x, dict):
            return frozenset((key.encode(), value(item)) for key, item in x.items())
        if isinstance(x, list):
            return tuple(map(value, x))
        if isinstance(x, str):
            return x.encode()
        # Python bool compares equal to numeric zero or one without a type tag.
        return (type(x), x)

    def decode(text):
        return value(
            json.loads(
                text,
                parse_float=Decimal,
                parse_int=Decimal,
                parse_constant=reject,
                object_pairs_hook=object_pairs,
            )
        )

    try:
        return decode(left) == decode(right)
    except ValueError:
        return None


def source(left, right):
    # Quoting the raw JSON texts twice preserves JSON escapes until decode.
    return f"""module probe
import std/json (decode, Json)
export pure func main() -> Result[(bool, Json, Json), (string, string)] =
  match decode({json.dumps(left, ensure_ascii=False)}) {{
    Err(e) => Err(("left", e)),
    Ok(a) => match decode({json.dumps(right, ensure_ascii=False)}) {{
      Err(e) => Err(("right", e)),
      Ok(b) => Ok((a == b, a, b))
    }}
  }}
"""
