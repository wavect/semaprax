# Option callbacks

Both applications apply a type-changing map, flat map, filter and eager
fallback to three inputs. They expect 42, 7 and 9 and print `42` only if all
three match. The SEMAPRAX consumer uses bundled `std.option`; the AILANG
consumer uses AILANG 1.10.0 `std/option`.

From this directory, with provisioned tools and an offline tokenizer cache:

```sh
semaprax run .
ailang run --caps IO --entry main main.ail
TIKTOKEN_CACHE_DIR="$CACHE" python3 -IB tokens.py
```

The token report lists the application and required SEMAPRAX manifest and
test entry separately. It excludes both standard libraries and tool setup.

## Local results

Both executions returned `42`. AILANG warned about a temporary module path
(MOD010) and accepted it. The table counts complete UTF-8 files with
tiktoken 0.12.0. It excludes prompts, model output and provider overhead.

| File | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| AILANG application | 693 | 219 | 223 |
| SEMAPRAX [explicit types](explicit.spx) | 1166 | 368 | 368 |
| SEMAPRAX [authored shorthand](compact.spx) | 1001 | 302 | 299 |
| SEMAPRAX [formatted shorthand](src/app.spx) | 1070 | 326 | 323 |
| SEMAPRAX manifest | 263 | 81 | 81 |
| SEMAPRAX test entry | 78 | 24 | 24 |

To replay the shorthand, copy this directory to scratch, replace
`src/app.spx` with `compact.spx`, then run `semaprax fmt .` before
`semaprax run .`. The formatter expands the short constructors and keeps
the inferred call arguments omitted. The authored version saves 69
o200k tokens over the explicit version. It still costs 76 more than
AILANG before adding the 105 project tokens. This workload measures
source size and execution results only.
