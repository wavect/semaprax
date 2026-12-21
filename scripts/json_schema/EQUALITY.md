# Structural JSON comparison

[The structural generator](generate.py) includes [equality.spx](equality.spx)
and [decimal_value.spx](decimal_value.spx) as pure modules in a checked
SEMAPRAX project. These helpers borrow UTF-8 bytes and use absolute offsets
into the corresponding slice. They allocate no decoded document or key map.

| Stable ID | Arguments | Boolean result |
| --- | --- | --- |
| `json.equality.equal` | First slice and value start, second slice and value start | The two JSON values are equal |
| `json.equality.unique` | Slice and opening bracket of an array | All pairs of elements differ |

## Caller obligations

Check each document before navigating it. The structural profile admits
at most 4,096 bytes and 32 container levels. It checks strict UTF-8 JSON,
including paired Unicode escapes, rejects repeated decoded object keys
and bounds each explicit decimal exponent to a magnitude of 10,000.
For the generated empty schema, result 0 admits the input, 1 indicates an
invalid document and 2 indicates a size or exponent limit. Only call the
helpers after admission and supply token starts from the scanner. An error
or exhausted execution budget leaves the comparison unanswered.

## Comparison rules

- Strings and object keys compare by decoded UTF-8 bytes. For example,
  `"😀"` and `"\uD83D\uDE00"` agree. A precomposed `"é"` differs from
  `"e\u0301"`. No normalization or case folding occurs.
- Numbers use `json.decimal.compare`. Thus `100` and `1e2` agree,
  `-0` and `0` agree, and `9007199254740992` and `9007199254740993` differ.
  Distinct kinds always differ, including `true` and `1`.
- Arrays compare recursively in order and must end together. Object
  comparison looks up every left key in the right object and compares
  the two member values. A separate cursor checks the member counts.
  Uniqueness of decoded names makes these checks sufficient even when
  fields appear in different orders.
- Array uniqueness compares each item with its predecessors until a pair
  agrees. For example, `[{"a":1},false,{"\u0061":1.0}]` contains a duplicate.

At most 32 container descents can be active. A flat array of *n* distinct
items needs *n(n−1)/2* value comparisons for uniqueness. Comparing two
objects with *m* fields each can require *m²* key comparisons. Walking to
the next field or element can rescan an entire nested value. These counts
exclude strict admission and the work of decoding individual values.
Byte and depth bounds alone do not guarantee that the interpreter has
enough steps for a particular input.

## Focused replay

Use Python 3.11 or later with `SPX` set to the absolute path of the matching
compiler and `TMPDIR` set to an existing private scratch directory. From
the repository root run

```sh
python3 -B scripts/json_schema/test_equality.py -v
```

[The driver](test_equality.py) cross-checks the expected answers using
Python decimal values and explicit scalar type tags. It generates an empty
structural schema to exercise admission before the actual comparisons.
Five interpreter invocations cover 34 pairs in both directions, 15 arrays
for uniqueness and nine refused documents. The case nested 32 levels deep
runs on its own under the ordinary budget. Each run checks canonical
formatting and unchanged helper bytes. A project query checks signatures,
persistent identities, effects and calls into the scanner and decimal module.

Without `SPX`, only the Python example check runs. This driver provides
local interpreter coverage. It makes no native or Wasm qualification claim.
