# Generated validators against the JSON Schema Test Suite

The [annotation replay](ANNOTATIONS.md) extends this study with two
more files at the same revision and retains separate results for v4.

The [local report](local.json) records interpreter results for 149 instances
in 46 groups. All 149 agreed with the upstream validity flags. The generator
refused zero schemas. Every instance ran, including cases with decimal bounds,
untyped numeric limits and a nested `unevaluatedProperties` check.

## Which tests are included?

[Upstream](https://github.com/json-schema-org/JSON-Schema-Test-Suite/tree/b529d5fbf5e200f4723c3a7f895ca1e8aeb07572/validation/tests)
at `b529d5fbf5e200f4723c3a7f895ca1e8aeb07572` combines several drafts
in each file. [SHA256SUMS](SHA256SUMS) pins ten original files and the
[MIT license](upstream/LICENSE), with paths relative to `upstream/`.
Every Draft 2020-12 group in those files participates. Only
`required/0` and `required/3` are exclusive to Draft 3 and outside
the selection. Those two groups contain three instances.
The runner accepts only the compatibility tags present in the pinned files.

| Files | Groups | Valid | Invalid | Reason for inclusion |
| --- | ---: | ---: | ---: | --- |
| `minItems`, `maxItems` | 4 | 8 | 4 | Array bounds and non-array inputs |
| `minProperties`, `maxProperties`, `required` | 10 | 27 | 11 | Object counts, control characters in keys and names inherited by JavaScript objects |
| `minLength`, `maxLength` | 4 | 9 | 5 | Unicode scalar counts, including a supplementary character |
| `anyOf`, `oneOf`, `not` | 28 | 40 | 45 | Overlapping branches, Boolean schemas and nested assertions |
| **Total** | **46** | **84** | **65** | |

A group key such as `minItems/0` points to `tests[0]` in
[minItems.json](upstream/validation/tests/minItems.json). Each array of
`expected` values reproduces the upstream group's `tests[*].valid` in
order. Decimal bounds such as `1.0` remain decimal during JSON serialization.
Schemas and instances are re-encoded as compact JSON with sorted object keys
and ASCII escapes. This exercises the decoded JSON values. The unmodified
files preserve original spellings and descriptions for review.

## How to read the results

[The driver](suite.py) probes each schema in isolation using
[the extended generator](../../../../scripts/json_schema/README.md).
All selected groups must be admitted. The [offline tests](test_suite.py)
use a separate synthetic `{"format":"unknown"}` schema to exercise refusal
accounting. A `keyword` diagnostic at `/format` leaves both control instances
unexecuted. They contribute no matches and stay outside the upstream counts.

Each admitted group runs in its own temporary project with its original
root schema. Each instance has one call to `validate`. The interpreter
returns an integer holding two decimal digits per result, first instance
in the lowest digits, with a leading 1 to detect truncation. In `codes`,
zero means valid and a code from 3 up to the end of that validator's
error table means invalid. The oracle checks validity. It makes no claim
about which schema keyword failed first.

A malformed document (1), a size failure (2), an unknown result code,
a compiler error or an execution failure stops the run. A different
admission decision or refusal reason also stops it. A validity disagreement
increments `mismatched` and causes a nonzero exit after all groups run.
The checked sample covers only these ten files. It establishes no general
draft conformance, AILANG result, timing comparison or native/Wasm parity.

## Replay offline

Use Python 3.11 or later from the repository root. No download or
additional Python package is required. Run each command separately.

```sh
D=benchmarks/cross-language-v1/ailang/schema-suite
python3 -I -B "$D/test_suite.py" -v
python3 -I -B "$D/suite.py"
```

The [tests](test_suite.py) independently enumerate source groups and
reconcile expected flags, counts and saved codes. The driver also replays
schema admission and error-table generation against the saved results.
Neither command executes a SEMAPRAX program.

For a live comparison, set `SPX` to an absolute path to the matching
SEMAPRAX executable and `TMPDIR` to an existing absolute private scratch
directory. Each invocation of `fmt`, `fmt --check`, `check` or `run` has
a 60-second timeout. Each project has one to nine instances with a
512-byte limit per re-encoded input. The ordinary interpreter execution
budget applies. Projects run sequentially.

```sh
python3 -I -B "$D/suite.py" --verify
```

This checks the capture byte for byte. To investigate a discrepancy,
`--capture` emits the live report on stdout. Save it to a new scratch
file and check the exit status before reviewing any changes.
