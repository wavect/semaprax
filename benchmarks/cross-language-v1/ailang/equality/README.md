# When does AILANG consider two decoded JSON values equal?

The [local capture](local.json) runs `a == b` on two values returned by
`std/json.decode` in the macOS arm64 release of
[AILANG v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
It measures the released `Json` type's derived `Eq`. The
[proposed schema evaluator](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-std-jsonschema.md#L155-L174)
calls for a separate JSON equality operation for `const`, `enum` and
`uniqueItems`. This study leaves that proposal unevaluated.

## Results

The three modes produced byte-identical replies for every pair. All 120
case invocations exited zero with empty stderr. Of the 36 valid pairs in
each mode, 20 decisions agreed with the schema expectation, 15 differed
and one input exceeded the decoder's number range.

| Mode | Equal | Unequal | Decode error | Different decisions | Invalid controls decoded |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default | 15 | 20 | 1 | 15 | 2 of 4 |
| `--bytecode` | 15 | 20 | 1 | 15 | 2 of 4 |
| `--bytecode --strict-bytecode` | 15 | 20 | 1 | 15 | 2 of 4 |

The first four result columns count only valid pairs. Each
[fixture](fixtures.py) gives both original JSON texts and a hand-written
expectation. A second check follows
[Draft 2020-12 instance equality](https://json-schema.org/draft/2020-12/json-schema-core#section-4.2.2).
It parses both integer and fraction tokens as exact decimals, tags booleans
separately, compares arrays in order and compares objects as unordered sets
of decoded key/value pairs. Strings retain their original scalar sequence.

The [driver](measure.py) prints the result and both decoded constructor
trees in the same reply. On a decode failure it returns the first failing
side and message, leaving `runs[mode].equal` null. The four controls have
`expected` null because the study requires valid Unicode, unique decoded
object names and exactly one complete document on each side.

## What changes an answer?

- **Constructor choice.** `1` and `1.0` gave `JInt(1)` and `JNumber(1.0)`
  and compared unequal. Both `30.0` and `3e1` gave `JNumber(30.0)` and
  compared equal. The special spelling `-0` compared unequal to `0`,
  while `-0.0` and `0.0` compared equal.
- **Rounding during decode.** The integers 9007199254740992 and
  9007199254740993 stayed distinct. Adding `.0` to both produced the same
  `JNumber`, so they compared equal. Two adjacent 41-digit integers also
  collapsed. `1e-400` decoded to zero. `1e400` stopped the overflow probe
  on the left before the right side or equality ran.
- **Order and nesting.** Reversing two object members changed the result
  even inside an array. Reversing array elements also changed the result,
  as expected. Separate nested cases change only the member order, only
  the numeric spelling, or both.
- **Kinds and escapes.** `true` and `1` compared unequal. An escaped key
  matched its literal spelling, as did a surrogate pair and a raw emoji.
  A JSON-escaped combining mark remained distinct from a precomposed
  letter. The escape reaches the decoder without a raw combining sequence
  in AILANG source.
- **Invalid controls.** A trailing comma and trailing document produced
  errors on opposite sides. The decoder retained both entries for a
  duplicate escaped key. It replaced a lone surrogate with U+FFFD, which
  compared equal to an explicit replacement character.

The [shared decoder](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/eval/json_decode_core.go#L32-L68)
selects `JInt` for signed 64-bit integer syntax except `-0`. Other numeric
tokens go through binary64 conversion. The
[Json declaration](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/json.ail#L10-L21)
represents an object as a list of key/value records. The
[evaluator](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/eval/eval_equality.go#L81-L146)
and [VM](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/vm_arith.go#L137-L273)
compare constructors and list positions. A difference lost during parsing
cannot be recovered from those values.

## Complete program and reply sizes

| Per mode | Source bytes | o200k_base | cl100k_base | stdout bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 36 valid pairs | 10,977 | 3,560 | 3,542 | 2,751 | 1,102 | 1,104 |
| 4 invalid controls | 1,202 | 382 | 379 | 297 | 93 | 93 |
| All 40 modules | 12,179 | 3,942 | 3,921 | 3,048 | 1,195 | 1,197 |

Each total sums individual UTF-8 modules or replies including newlines.
The modules embed both JSON inputs. The replies include both constructor
trees on success or the full error on failure. The version probe is costed
separately in the capture. Command lines, drivers, dependencies and capture
metadata are excluded. These figures measure diagnostic probes.

## Verify and replay

From the repository root, the [offline audit](audit.py) requires only
Python 3.11 or later and this checkout. It checks ordered identities,
schema expectations, mode coverage, observed decisions, driver hashes and
the digest of all capture bytes.

```sh
D=benchmarks/cross-language-v1/ailang/equality
python3 -B -I "$D/audit.py"
```

For the [mutation tests and token recount](test_measure.py), set `PYTHON`
to a Python 3.13 interpreter with tiktoken 0.12.0 and set
`TIKTOKEN_CACHE_DIR` to a populated cache for both encodings. Missing
vocabularies fail locally.

```sh
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_measure.py -v
```

Live replay additionally needs macOS arm64, the extracted
[release binary](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
in `AILANG`, the [pinned source tree](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d)
in `UPSTREAM` and an existing private directory in `SCRATCH`. Use absolute
paths. The executable SHA-256 is
`69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992`.
Run each command separately.

```sh
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -B -I "$D/measure.py" "$@" > "$SCRATCH/first.json"
"$PYTHON" -B -I "$D/measure.py" "$@" --verify "$PWD/$D/local.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/first.json" "$SCRATCH/replay.json"
```

The driver checks the binary, nine pinned upstream files and five local
driver inputs before and after the run. Each AILANG process runs in a new
temporary directory using the [release runner](../integers/measure.py) and
its [sandbox](../integers/run.sb). The profile denies network access,
confines writes to the temporary directory and null device and restricts
reads under user and external volume roots. The release executable stays
outside the build and offline checks.
