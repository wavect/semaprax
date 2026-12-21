# Mechanical repair trial

## Release 1.2.0

Use the [macOS release and offline tokenizer setup](../integers/README.md#reproduce).
Set `SPX` to an absolute path to the SEMAPRAX executable. Use a private
absolute scratch directory. The script runs the pinned AILANG executable
inside the [sandbox](../integers/run.sb) on disposable copies only.

```sh
D=benchmarks/cross-language-v1/ailang/repairs
set -- --ailang "$AILANG" --compiler "$SPX" --scratch "$SCRATCH"
"$PYTHON" -B -I "$D/marker_study.py" "$@" > "$SCRATCH/markers.json"
"$PYTHON" -B -I "$D/marker_study.py" "$@" --verify "$SCRATCH/markers.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/markers.json" "$SCRATCH/replay.json"
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_marker_study.py -v
```

[The capture](markers.json) pins both executables and the comparison
scripts. Exact replay requires identical binaries. For another build,
compare the `cases` field independently. The offline test reconstructs
both source sets, checks the changed bytes and independently serializes
the run plans. See [the review](../../../../docs/AILANG-SEVENTEENTH-REVIEW.md)
for interpretation. Costs include the final newline of each response.
The summary measures the output of the [local verifier](../../../../scripts/check_edits/README.md#whole-line-marker-preview).
Compiler requests, previews and local checks still take place.

## Earlier release 1.1.0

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
Replay the historical driver with a compiler from before marker batching.
The later review uses the separate matched driver below.

## Matched marker-batching measurement

`compare_matched.py` runs the original and revised compiler binaries side by
side with AILANG v1.1.0, using disposable files and the same inputs. Provide
absolute paths to separately built binaries and SSD scratch storage.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/repairs -p 'test_compare*.py'
python3 -I -B benchmarks/cross-language-v1/ailang/repairs/compare_matched.py \
  --original "$SPX_ORIGINAL" --revised "$SPX_REVISED" \
  --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/repairs-matched.json"
```

The receipt pins binaries, scripts, tokenizer identities and exact response
hashes. It records bytes and both token counts. It includes 12, 13, 128 and
129 comment markers, a separate type failure, and 128 typed bindings. It
requires identical check bytes and, when both compilers produce a candidate,
identical preview bytes and suggestion fields apart from rounds. Refusals
must contain no partial edits. Three alternating-order subprocess observations
are recorded in nanoseconds for suggestion or AILANG fix. They include process launch
and wrapper overhead. AILANG's fix
rewrites a fresh disposable file each time. The [matched observations](matched-local.json)
pin the pre-batching compiler separately from the historical trial above.

| Comment markers | Earlier rounds | Revised rounds | Revised edits | Suggest tokens | Preview tokens | AILANG edits | AILANG fix tokens |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 12 | 12 | 1 | 12 | 271 | 193 | 4 | 909 |
| 13 | limit | 1 | 13 | 285 | 200 | 4 | 998 |
| 128 | limit | 1 | 128 | 1,720 | 774 | 4 | 11,233 |
| 129 | limit | limit | 0 | 78 | unavailable | 4 | 11,322 |

Each column counts one complete response in `o200k_base`. The two tools
perform different work. For 128 markers the AILANG response describes
remaining errors after writing four changes. The SEMAPRAX responses
describe a checked batch and its regenerated source. The small response
at 129 markers represents a refusal. On a separate input with two markers
and a type error, AILANG changed two lines while SEMAPRAX offered no edits.
The revised compiler preserved the prior check bytes in all six cases.
The 12-marker and 128-binding previews also matched the original bytes.
On 12 markers the medians were 13.53 and 13.63 ms for the earlier and
revised SEMAPRAX binaries. Fewer rounds did not yield a measured speedup
on that case.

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

## Verify a captured matched run

Use the same trusted binaries and tokenizer setup as the captured run. A
different build must have its own observation. Pass `--receipt` the path to
the saved JSON. All three executable paths and scratch are supplied by the
caller. The record never selects a tool.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/repairs/verify_matched.py \
  --receipt "$RECEIPT" --original "$OLD_SPX" --revised "$SPX" \
  --ailang "$AILANG" --scratch "$SSD_TMP"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/repairs -p 'test_*matched.py'
```

The verifier bounds the input and rejects duplicate keys, stale tool hashes
and changed measurements. It reruns the trial and compares all deterministic
fields, including the tokenizer fingerprints and response digests. Each
elapsed-time vector must contain exactly three positive integer observations.
The values are machine-dependent and excluded from equality. This cannot
authenticate historical durations or replace trust in the chosen binaries.
