# What does AILANG's released regex matcher accept?

The [local capture](local.json) exercises `std/regex.compile` and
`isMatch` in the macOS arm64 release of
[sunholo-data/ailang v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
The release matched `cat` inside `scatter`. Anchoring it as `^cat$`
rejected both `scatter` and `cat` followed by a final LF. A caller seeking
whole-string validation needs to account for substring search.

## Results

Each mode ran the same 35 modules and two separate Unicode controls.
Every invocation exited 0 with empty stderr. The [driver](measure.py)
records the complete source and stdout and parses the returned
`Result[bool, string]`. The modes agreed byte for byte.

| Mode | `Ok(true)` | `Ok(false)` | `Err` | Differences from raw expectations | Extra controls returning `Ok(false)` |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ordinary | 17 | 13 | 5 | 2 | 2 |
| `--bytecode` | 17 | 13 | 5 | 2 | 2 |
| `--bytecode --strict-bytecode` | 17 | 13 | 5 | 2 | 2 |

In `cases`, `expected` describes the intended pattern and text as written
before any source normalization. Each run has its own `compile` and
`matched` fields. A null match means compilation returned `Err` and the
module skipped `isMatch`. A false match means compilation succeeded.

- The empty pattern matched both the empty string and `cat`. The pattern
  `^$` matched the empty string and rejected a single LF. The anchored
  alternative `^(cat|dog)$` accepted both words and rejected `cats`.
- `^[0-9]{2,3}$` accepted two and three digits and rejected one and four.
  Both that pattern and `^\d+$` matched `09` and rejected fullwidth `９０`.
  The range `[α-γ]` included β and excluded δ. The Unicode letter class
  in `^\p{L}+$` accepted `caféΩ` and rejected `abc1`.
- `^a\.b$` accepted `a.b` and rejected `a!b`. The unescaped dot in
  `^.$` matched a single 😀 and rejected LF.
- Positive lookahead `(?=cat)` returned an unsupported Perl syntax error.
  Lookbehind `(?<=c)at` returned an invalid named capture error.
  The backreference in `(a)\1` produced an invalid escape error.
  The incomplete class `[a` and reversed repetition `a{3,2}` returned
  missing bracket and invalid repeat count errors respectively.

### Why two results changed with source spelling

For `^.$` against U+0065 followed by U+0301 and `café` against
`cafe` followed by U+0301, the raw code points predict false. Both
literal inputs returned true. The [lexer entry point](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/lexer/lexer.go#L26-L43)
[normalizes the entire source to NFC](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/lexer/normalize.go#L24-L35)
before [decoding escapes](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/lexer/lexer_strings.go#L269-L279).
That combines the final two code points into U+00E9. In `controls` the
only change is spelling U+0301 as the six ASCII characters `\u0301`
in the subject literal. Both controls returned false. Raw literal
behavior alone would give a misleading answer about runtime strings.

## How the release reaches Go's matcher

The [public wrappers](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/regex.ail#L29-L44)
pass strings to [two pure builtins](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L62-L79).
`_regex_compile` calls [regexCompileImpl](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L171-L181),
which uses [getCompiled](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L48-L60)
to cache Go's `regexp.Compile` result or error by pattern. The public
`Regex` wraps the validated pattern string. On success,
`_regex_is_match` [retrieves the same compiled expression](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L249-L263)
and [calls MatchString](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L183-L189).

Neither builtin appears in the [native VM lists](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/bytecode/builtin_names.go).
Their [signatures](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/regex.go#L122-L130)
qualify for the [generic adapter](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/bytecode/builtin_adapt.go#L177-L201).
The [VM dispatch](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/builtins_adapted.go#L15-L59)
calls the same registered Go implementation. Agreement across flags
therefore exercises a shared engine. This study covers these two
functions only. It makes no claim about schema validation, captures,
other targets or runtime complexity.

## Full source and response costs

| Per mode | Source bytes | o200k_base | cl100k_base | stdout bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 30 compiled patterns and subjects | 5,739 | 1,777 | 1,777 | 283 | 90 | 90 |
| 5 compile errors | 945 | 293 | 292 | 306 | 79 | 79 |
| 35 primary modules | 6,684 | 2,070 | 2,069 | 589 | 169 | 169 |
| 2 escaped controls | 387 | 120 | 120 | 20 | 6 | 6 |
| All 37 modules | 7,071 | 2,190 | 2,189 | 609 | 175 | 175 |

Each total sums individual UTF-8 modules or complete responses including
newlines. Every module embeds its pattern and subject. The version
response has a separate cost in the receipt. The table excludes that
probe, command lines, driver code and receipt metadata.

## Reproduce

Use the [darwin.arm64 release archive](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
with SHA-256 `d93f8e9ac2de60155e51e5bbe69eed1d52419925966dbb7bf0f8709185ae8fba`.
Set `AILANG` to the extracted executable and `UPSTREAM` to the
[pinned source tree](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
Use absolute paths, an existing private `SCRATCH` directory and a
`PYTHON` interpreter with Python 3.13 and tiktoken 0.12.0. Cache both
vocabularies in `TIKTOKEN_CACHE_DIR`. Run each command separately from
the repository root.

```sh
D=benchmarks/cross-language-v1/ailang/regex
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -B -I "$D/measure.py" "$@" > "$SCRATCH/first.json"
"$PYTHON" -B -I "$D/measure.py" "$@" --verify "$PWD/$D/local.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/first.json" "$SCRATCH/replay.json"
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_measure.py -v
```

The driver checks the binary, eight upstream files and local driver hashes
before and after collection. Every process runs in a fresh directory
through the [release runner](../integers/measure.py) and its
[macOS sandbox](../integers/run.sb). The profile denies network access,
restricts writes to the fixture and null device and limits reads under
the user and volume roots. The [offline tests](test_measure.py) need only
the checkout, Python environment and cached vocabularies.

## Repeated matches in AILANG 1.10.0 and SEMAPRAX

[Raw samples](repeated.json) compare [the earlier package](https://github.com/wavect/semaprax/blob/bb1d81392644db06cffc817c5d91a37f93d1bc6a/std/regex/src/regex.spx)
and the revised package with the same compiler and generated web host.
AILANG v1.10.0 (819838b, macOS arm64) and both packages agreed with
independent record offsets on all 12 texts. For each copy of `a` expect one
byte, for each `é7;` expect the first three of four bytes, and on repeated
`é` expect empty spans at every scalar boundary including the end.
The [driver](repeated.py) converts AILANG rune positions to UTF-8 bytes.

| Copies of `a` for `a.*z\|a` | Earlier work | Revised work | Earlier four calls (ms) | Revised four calls (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 16 | 2,295 | 448 | 2.41 | 1.20 |
| 32 | 7,903 | 864 | 7.31 | 1.59 |
| 64 | 29,103 | 1,696 | 26.89 | 3.12 |
| 128 | 111,439 | 3,360 | 99.75 | 5.72 |

The [Node driver](repeated.mjs) records instantiation, first call, one
untimed warm-up, then three batches of four calls on the same instance.
The table reports median batches. Each call compiles the pattern, searches
and checks every span. The work counter covers search only. At 128 records,
`é[0-9]` took 5,640 units in both versions (8.31 and 8.39 ms per batch).
For `b*`, work fell from 2,193 to 1,816 but elapsed time rose from 4.24
to 4.61 ms. The package requests three byte buffers per call. Payload sizes
come from the pattern, engine and result allocation expressions. The engine
costs 1,920 extra bytes even when pruning is skipped. Host bookkeeping,
temporary copies and process memory are excluded.

AILANG timings include the sandbox, process, module loading and checking.
The startup entry returns zero. The other entries count one or four
compile-and-search results. A separate call checks every span. At 128
copies of `a`, median startup, one and four calls took 23.91, 24.20 and
24.93 ms. Startup dominates and sometimes exceeds a measured batch. The CLI
does not isolate matcher time, allocation or work. These measurements do
not establish a speed ranking between languages.

To reproduce from the repository root with a local compiler, Node and the
pinned AILANG binary on macOS, provide a disposable scratch directory.

```sh
python3 benchmarks/cross-language-v1/ailang/regex/repeated.py \
  --semaprax "$SPX" --ailang "$AILANG" --scratch "$SCRATCH"
```
