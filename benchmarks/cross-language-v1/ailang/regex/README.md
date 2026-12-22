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
