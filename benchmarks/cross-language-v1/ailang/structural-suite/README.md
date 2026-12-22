# Structural validation against seven independent schema files

[The interpreter capture](local.json) records all 301 decisions across
68 Draft 2020-12 groups. Each result agrees with the expected validity.
Generation refusals, malformed documents and resource-limit outcomes
would fail this replay, even on an expected rejection.

| File | Groups | Valid | Invalid | Earlier-draft groups excluded |
| --- | ---: | ---: | ---: | ---: |
| `const` | 17 | 22 | 32 | 0 |
| `enum` | 18 | 25 | 32 | 1 |
| `maximum` | 4 | 9 | 5 | 2 |
| `minimum` | 3 | 10 | 5 | 2 |
| `multipleOf` | 8 | 9 | 7 | 8 |
| `type` | 12 | 21 | 59 | 4 |
| `uniqueItems` | 6 | 46 | 19 | 4 |
| **Total** | **68** | **142** | **159** | **21** |

[SHA256SUMS](SHA256SUMS) pins unmodified files from
[JSON-Schema-Test-Suite at b529d5f](https://github.com/json-schema-org/JSON-Schema-Test-Suite/tree/b529d5fbf5e200f4723c3a7f895ca1e8aeb07572/validation/tests)
and its [license](upstream/LICENSE). All 21 excluded groups, comprising
80 instances, have an explicit earlier-draft ceiling. They include
`divisibleBy`, positional array schemas written as `items` lists and
Boolean exclusive bounds. The selection rejects unfamiliar draft tags.
The [previous ten files](../schema-suite/README.md) exercise a different
profile. Neither selection represents full draft conformance.

## How to read the evidence

Each record key gives the file stem and zero-based original group index.
The driver keeps the numeric tokens of both schemas and inputs. It
decodes JSON strings and writes compact UTF-8 before execution. Groups
without references are independent. Up to eight of them share a project
by taking separate properties of a wrapper object. Each instance has
exactly one property, so the other group schemas do not execute. The
driver checks that any rejection belongs to the corresponding property.
Error numbers are local to the wrapper schema for that batch.

For each of nine projects, the [driver](replay.py) generates and checks
the validator, then runs up to eight documents per interpreter invocation.
The [result transport](../schema-suite/suite.py) returns two decimal digits
per code with a leading sentinel. The driver checks the sentinel, number
of results, code range, schema location and each expected Boolean.
The recorded run used `--capture --batch N` for N from 0 through 8 and
checked the combined capture offline.

## Reproduce

Run from the repository root. The first two commands use Python's standard
library. The last one needs absolute paths in `SPX` and `TMPDIR` for a
matching compiler and private scratch directory.

```sh
D=benchmarks/cross-language-v1/ailang/structural-suite
python3 -B -I "$D/replay.py"
python3 -B -I -m unittest discover -s "$D" -p test_replay.py -v
python3 -B -I "$D/replay.py" --verify --batch 0
```

Omit `--batch 0` for all nine projects. Offline replay verifies fixture
hashes, selection, generated error rows, validity and accounting. Only the
live route reexecutes the compiler. See the [structural profile](../../../../scripts/json_schema/STRUCTURAL.md)
for the numeric and resource limits.
