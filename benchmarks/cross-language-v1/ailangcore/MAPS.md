# Released AiLangCore maps

[The local capture](maps.json) records eight independent map queries and
one invalid builder operation. The released compiler built all nine. Native
AiVM, WASI and Emscripten agreed on every exit code and every byte of stdout
and stderr. The second finish failed at runtime on all three.

## What ships

The [collections contract][contract] names six modules. The pinned checkout
and beta.58 SDK both contain exactly two under `std/collections`. The hash
module exports `collections.hashString`. The [map module][map] exposes these
six wrappers. Each name below has the prefix `collections.`.

| Export | Returned primitive | AiBC opcode |
| --- | --- | --- |
| `mapBuilder` | `MapBuilderNew` | 82 `MAP_BUILDER_NEW` |
| `mapBuilderPutStringInt` | `MapBuilderPutStringInt` | 83 `MAP_BUILDER_PUT_STRING_INT` |
| `mapBuilderFinish` | `MapBuilderFinish` | 84 `MAP_BUILDER_FINISH` |
| `mapCount` | `MapCount` | 85 `MAP_COUNT` |
| `mapHasString` | `MapHasString` | 86 `MAP_HAS_STRING` |
| `mapGetStringIntOr` | `MapGetStringIntOr` | 87 `MAP_GET_STRING_INT_OR` |

The contract also describes set, list, queue and stack modules, integer
keys, arbitrary immutable values, persistent updates, removal and ordered
iteration. Those APIs are absent from this released collections surface.
For an empty map the caller finishes a fresh builder. The [baseline
manifest][manifest] lists neither collections module. Its separate
`std/core.aos` row includes node-based helpers such as `mapSet` and
`mapGetIntOr`. The study records these separately.

The compiler's [string index][index] wraps builder creation, insertion,
finish and lookup. Its [constant planner][plan] inserts each target string
with its zero-based index, freezes the index at the end of the traversal
and looks up constant relocations with fallback −1. This is a source
observation. The study does not time the linker or establish complexity,
collision handling or iteration order.

[The driver](map_study.py) compares SDK and checkout bytes for the libraries
and linker files. It checks each map export against a unique top-level
function, its parameters and the primitive it returns, including argument
order. It checks the [IL arities][il], [lowering][lower], [linker opcode
numbers][codes] and [bytecode table][bytecode]. These checks recognize the
pinned source spelling. Each emitted instruction section contains the
expected subset of 82–87. The archived `mapOpcodes` lists instructions in
the binary, including function bodies, so its entries are not invocation
counts. The binary header contains version 2 as in the [encoder][encoder].
The bytecode document specifies version 3. The probe reads only the
observed version 2 layout.

## Cases and complete entry costs

Each application imports the released map module, builds in order, freezes
once and returns one integer. The replacement inputs are `("alpha", 7)`,
`("beta", 9)`, `("alpha", 11)`. Membership returns 1 for true and 0 for
false. The control attempts a second finish on the same empty builder
before counting the result.

| Case | Query | Result | Exit | Bytes | o200k_base | cl100k_base |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `empty_count` | Count with no inserts | 0 | 0 | 339 | 90 | 90 |
| `replace_count` | Count after replacement | 2 | 2 | 705 | 195 | 195 |
| `replace_get` | Get alpha or −1 | 11 | 11 | 747 | 208 | 207 |
| `member` | Has beta | 1 | 1 | 791 | 223 | 223 |
| `absent` | Has missing | 0 | 0 | 794 | 223 | 223 |
| `missing` | Get missing or −5 | −5 | 251 | 749 | 208 | 207 |
| `negative` | Store debt → −7, get debt or 99 | −7 | 249 | 502 | 140 | 139 |
| `utf8` | Get precomposed key or −1 | 17 | 17 | 628 | 177 | 176 |
| **Eight queries** | | | | **5,255** | **1,464** | **1,460** |
| `finish_twice` | Reuse frozen builder | refusal | 3 | 426 | 113 | 113 |

The UTF-8 case inserts café ending in U+00E9 with value 17 and then café
ending in U+0065 U+0301 with value 23. Looking up the first key still
returns 17. The source contains the literal UTF-8 sequences.

Each cost includes the entire `app.aos`, with import, export, entry, all
bindings, whitespace and final newline. The total sums eight separate
files. The unchanged `map.aos` dependency costs another 1,271 bytes,
325 o200k_base and 319 cl100k_base tokens when counted once. The capture
records it separately under `inventory.library`. No launcher, toolchain,
shell quoting or runtime adapters enter these source counts.

Successful stdout gives the full signed integer, while exit carries its
low byte. The control produces empty stdout and a `RUN001` diagnostic with
`AIVM007` and `MAP_BUILDER_FINISH requires an active builder.` Missing
observations, unexpected build failures, mismatched outputs and timeouts
invalidate the capture. None count as an observed refusal.

## Reproduce

For the offline tests use Python 3.13 with tiktoken 0.12.0 and both
encodings in the local `TIKTOKEN_CACHE_DIR`. Set `PY` to its absolute
interpreter path. Run from the repository root.

```sh
t=benchmarks/cross-language-v1/ailangcore
"$PY" -I -B -m unittest discover -s "$t" -p test_maps.py -v
```

For live reproduction use the [pinned checkout and beta.58 archive](README.md#inputs)
on Darwin arm64. Set `AILANG` to the clean upstream checkout, `SDK_ARCHIVE`
to the archive, `NODE` to Node 24.15.0 and `SCRATCH` to a private, trusted
directory on the build volume. Use canonical absolute paths. No SEMAPRAX
compiler, project helper or network access is needed. Run one step at a time.

```sh
export TMPDIR="$SCRATCH"
set -- --node "$NODE" --archive "$SDK_ARCHIVE" --upstream "$AILANG" --scratch "$SCRATCH"
"$PY" -I -B "$t/map_study.py" "$@" > "$SCRATCH/first.json"
"$PY" -I -B "$t/map_study.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
```

With identical host and binary hashes, use `--verify "$PWD/$t/maps.json"`
to compare with the stored capture. Review tool or OS differences before
replacing the archive. Tests pin its digest, recompute entry costs and
results, and exercise missing and changed evidence. Only a live replay
rebuilds the programs.

The driver verifies the archive SHA-256 before extraction and restricts
every SDK build and execution with [the local sandbox profile](sdk.sb).
Each build uses a fresh directory, a copy of the packaged map module and
the SDK root launcher with `--no-cache`. It checks the AiBC1 size and
SHA-256 and compares file copies before and after each run. Native AiVM
reads the copied file. [The Node adapter](invoke.mjs) supplies the original
on stdin to WASI and loads the copy into Emscripten's virtual filesystem.
These are local VM observations. No browser UI or physical device was tested.

[contract]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/COLLECTIONS.md
[map]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/collections/map.aos
[manifest]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Stdlib-Baseline-Manifest.tsv
[index]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_string_index.aos
[plan]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_constant_plan.aos#L36-L144
[il]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/IL.md#L52-L57
[lower]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/lower/expressions/map_opcodes.aos
[codes]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/object_linker_map_opcodes.aos
[bytecode]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/BYTECODE.md#L130-L135
[encoder]: https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/bytecode.aos#L803-L835
