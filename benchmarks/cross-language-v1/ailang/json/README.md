# What survives an AILANG JSON lookup?

The [local capture](local.json) covers the macOS arm64 binary of
[sunholo-data/ailang v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
An integer field spelled `9007199254740993` kept its exact value. Adding
`.0` or `e0` changed the result of `getInt` to `Some(9007199254740992)`.
Each probe returns the decoded tree alongside the lookup, so the change
is already visible in the tree.

## Which API shipped?

The [schema proposal](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-std-jsonschema.md#L119-L130)
describes `std/jsonschema.validate`. The tagged source lacks
`std/jsonschema.ail`. On the release executable, `check --json` passed a
module importing and calling `std/json` functions. A second module importing
`validate` exited 1 with a single `ERROR` reporting
`stdlib module not found: std/jsonschema`. The diagnostic lists 52 modules
embedded in the binary, including `std/json`. The driver checks this
specific failure. The checker stopped at module loading, so the probe says
nothing about schema validation behavior. Both sources and full diagnostic
streams are in `imports`.

## Numeric boundary

[The driver](measure.py) compares field access with the decimal token's
mathematical value. The reference returns `Some(n)` for a whole number in
the signed 64-bit range, otherwise `None`. [The offline tests](test_measure.py)
recompute this with rational arithmetic. Of 25 numeric cases, 16 matched,
eight differed and one (`1e400`) failed during decode before lookup.

| Input spelling | Exact signed integer lookup | Observed lookup |
| --- | --- | --- |
| `9007199254740993.0`, `9007199254740993e0` | `Some(9007199254740993)` | `Some(9007199254740992)` |
| `-9007199254740993e0` | `Some(-9007199254740993)` | `Some(-9007199254740992)` |
| `9007199254740992.5` | `None` | `Some(9007199254740992)` |
| `1.0000000000000001`, `0.99999999999999999` | `None` | `Some(1)` |
| `-9223372036854775809` | `None` | `Some(-9223372036854775808)` |
| `9223372036854775807.0` | `Some(9223372036854775807)` | `None` |

These differences follow the [number decoding rule](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/eval/json_decode_core.go#L33-L48).
Plain integers at both signed endpoints and at 2⁵³−1, 2⁵³ and 2⁵³+1
became exact `JInt` values. Decimal and exponent forms, integers outside
the signed range and `-0` go through binary64. [getInt](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L220-L237)
tests the resulting value for integrality and range. For example, both
`-0` and `-0.0` printed as `JNumber(-0.0)` and returned `Some(0)`.
The disagreements measure the cost of using this API for exact decimal
input. They are consistent with the release's documented representation.

## Keys, strings and errors

- Both `{"n":1,"n":2}` and `{"n":1,"\u006e":2}` retained two entries
  in source order. [Lookup](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L78-L96)
  returned the first. Reversing the entries yielded 2. Nested lookups
  through `getObject` also selected the first matching parent and child.
- The escaped pair `\uD83D\uDE00` and literal 😀 returned the same string.
  Each unpaired half decoded and returned U+FFFD, indistinguishable from
  an explicit `\uFFFD`. A malformed hex escape returned `Err`.
- Missing and string-valued integer fields returned `Ok` with `None`.
  Malformed syntax, a leading zero, the malformed escape, numeric overflow
  and two trailing-input cases returned `Err` with no lookup. Trailing
  whitespace passed. The second object and the trailing letter were
  reported at byte offsets 9 and 7 respectively.

Each of the 44 complete modules ran in ordinary mode, with `--bytecode`,
and with `--bytecode --strict-bytecode`. All 132 invocations exited 0.
Each mode produced identical output, with 38 `Ok` and six `Err` results.
In the capture, `access: null` means lookup never ran. The string `"None"`
means lookup ran and found no value of the requested type. The
[evaluator](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/json_decode.go#L119-L122)
and [VM](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/builtins_json.go#L193-L210)
share a decoder, limiting what agreement between modes establishes.

## Source and response sizes

| Workload | Source bytes | o200k_base | cl100k_base | stdout bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `std/json` check | 128 | 37 | 35 | 80 | 30 | 30 |
| `std/jsonschema` check | 175 | 48 | 48 | 923 | 292 | 285 |
| 25 numbers | 6,247 | 1,980 | 1,905 | 1,869 | 722 | 722 |
| 19 other inputs | 4,939 | 1,550 | 1,488 | 1,425 | 510 | 514 |
| 44 runtime probes | 11,186 | 3,530 | 3,393 | 3,294 | 1,232 | 1,236 |

Totals sum individual UTF-8 modules once and complete responses per mode,
including all newlines. Each module embeds the JSON input. Each successful
decode prints both the tree and the access result. All stderr streams were
empty. The table excludes the version probe, driver, dependencies and receipt
metadata. These figures measure the probes themselves.

## Reproduce

Use the [darwin.arm64 release archive](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
with SHA-256 `d93f8e9ac2de60155e51e5bbe69eed1d52419925966dbb7bf0f8709185ae8fba`.
Set `AILANG` to the extracted executable, `UPSTREAM` to the
[pinned source tree](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d),
`SCRATCH` to an existing private directory, and `PYTHON` to Python 3.13 with
tiktoken 0.12.0. Use absolute paths and cache both listed vocabularies in
`TIKTOKEN_CACHE_DIR`. From the repository root, run the following commands
individually.

```sh
D=benchmarks/cross-language-v1/ailang/json
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -B -I "$D/measure.py" "$@" > "$SCRATCH/first.json"
"$PYTHON" -B -I "$D/measure.py" "$@" --verify "$PWD/$D/local.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/first.json" "$SCRATCH/replay.json"
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_measure.py -v
```

The driver checks the binary, five upstream files, and local driver hashes
before and after collection. Every command uses a new disposable directory,
the [integer study runner](../integers/measure.py) and its
[macOS sandbox](../integers/run.sb). The profile denies network access,
restricts writes to the fixture and null device, and limits data reads
under the user and external volume roots. The last command runs offline
with just the checkout and cached tokenizers.
