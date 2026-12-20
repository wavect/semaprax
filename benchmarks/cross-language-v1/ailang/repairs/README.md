# Mechanical repair trial

Use the [local setup](../README.md#local-setup) and a private writable scratch
directory. Each AILANG file is disposable. `check --json --fix` rewrites it.
SEMAPRAX receives an unsaved module on stdin. The harness reconstructs each
successful batch at original byte offsets, compares it with a known candidate
and the recomputed preview, and rechecks it. The [protocol](../../../../docs/CANONICAL-COMMENTS-V1.md#checked-repair-suggestions)
describes the rules and refusal cases.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/repairs -p test_compare.py
python3 -I -B benchmarks/cross-language-v1/ailang/repairs/compare.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/repairs.json"
```

## Repeated whole-line comments

The [local results](local.json) count response tokens with `o200k_base`.
The receipt also records `cl100k_base`, byte counts and hashes. The AILANG
v1.1.0 fix response describes the state after writing. SEMAPRAX returns
edits to review. These deliverables have different costs and authority.

| Invalid # lines | AILANG lines rewritten | Errors left in AILANG | AILANG check | AILANG fix | SEMAPRAX suggest | Optional preview |
| ---: | ---: | --- | ---: | ---: | ---: | ---: |
| 1 | 1 | none | 295 | 30 | 141 | 140 |
| 4 | 4 | none | 551 | 30 | 186 | 164 |
| 8 | 4 | hash comments | 907 | 553 | 225 | 175 |
| 12 | 4 | hash comments | 1,263 | 909 | 271 | 193 |
| 13 | 4 | hash comments | 1,352 | 998 | 76 (limit) | unavailable |
| 2 and a separate type error | 2 | type error | 373 | 93 | 73 (unsupported) | unavailable |

The last two SEMAPRAX responses contain zero edits. They count as refusals.
The 12-round limit matters here because parsing exposes one such comment
at a time. AILANG gives the shorter success acknowledgment on small cases.

## Typed bindings in SEMAPRAX

| Incorrect i32 bindings | Check | Suggest | Optional preview |
| ---: | ---: | ---: | ---: |
| 1 | 111 | 147 | 157 |
| 16 | 700 | 342 | 367 |
| 128 | 5,235 | 1,966 | 1,933 |

At 128 bindings the edit list was 62.4% smaller than the full diagnostic
response. Including the preview reduced that saving to 25.5%. At one binding
the list was larger. Requests, resending source, local computation and
additional validation are excluded. The comparison measures response size
only. A successful recheck cannot establish intent or behavioral equivalence.
