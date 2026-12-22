# Cross-project follow-up IV

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This batch revisits the [schema](AILANG-THIRTY-FIRST-REVIEW.md),
[rounding](AILANGCORE-NUMERIC-REVIEW.md), [editor](THERA-DISCOVERY-REVIEW.md)
and [linked-code](COMPARISON-THIRD-FOLLOW-UP.md) studies. All measurements
are local. The tokenizer comparison holds the engine, pattern tool and
documents fixed across two SEMAPRAX protocols.

## Prepared schema requests · #2668 and #2669

A previous prepared frame repeated an entire binding and encoded every
document separately in base64. A [slot session](../scripts/json_schema/BATCH.md#send-compact-document-groups)
confirms the ordered bindings once. Each group can then send one slot
number and several original document strings. Arbitrary bytes still use
base64. This keeps JSON escaping, whitespace, duplicate fields and invalid
input visible to the native validator.

The [paired measurement](../benchmarks/cross-language-v1/ailang/schema-paired/slot-measurement.json)
used the earlier 128 frames of five task IDs and tiktoken 0.12.0. Counts
include setup and confirmation on the request side and the ready line on
the reply side. Each line is tokenized separately.

| Cost in o200k tokens | Prepared | Slots | Reduction |
| --- | ---: | ---: | ---: |
| Five-document frame | 136 | 43 | 68.4% |
| All requests | 17,471 | 5,610 | 67.9% |
| Requests plus expanded replies | 34,026 | 22,165 | 34.9% |
| Requests plus packet replies | 28,394 | 16,533 | 41.8% |

Both output modes matched byte for byte. Offline packet expansion also
matched the expanded reports. A four-document mixed session kept three
distinct malformed inputs in order and accepted the escaped valid object.
It saved only 20 request tokens because setup was charged to one frame.
Different text and group sizes can change the savings.

To reproduce, use the [v7 installation](../scripts/json_schema/RE2.md)
and the [measurement driver](../benchmarks/cross-language-v1/ailang/schema-paired/slot_trial.py).

```sh
"$PY" -I -B benchmarks/cross-language-v1/ailang/schema-paired/slot_trial.py \
  --engine "$ENGINE" --engine-pin "$ENGINE_PIN" --scratch "$SCRATCH" \
  --re2-compiler "$RE2_COMPILER" --re2-pin "$RE2_PIN"
```

## Signed integer ratios · #2666 and #2667

A scalar Project can now import truncation, floor, ceiling and nearest-even
rounding from [std.num](../std/num/src/num.spx). Negative magnitudes let the
nearest-even implementation compare the remainder to its complement
without doubling or negating the minimum integer. A signed half rounds to
the even neighbor, so −5/2 rounds to −2 and −7/2 to −4.

The [importing consumer](../examples/std-num-ratio-consumer/README.md)
checked all four operations against Python exact rational arithmetic for
91 operand pairs on the interpreter and native code and 8,493 pairs on
Core Wasm. Each backend also rejected eight calls across the four modes
for a zero divisor and the minimum integer divided by −1. A Boolean divisor
produced SPX-T205 at the expected source span. These are finite checks.

## Editor discovery · #2670 and #2671

An editor can now supply a partial-result token to request all eligible
matches within a bounded response. The [live test](../scripts/editor_lsp/test_symbol_stream.py)
read 130 functions from a closed project file and 130 from an unsaved
standalone buffer. It checked the five progress chunks of 64, 64, 64, 64
and 4 items and the final empty reply. Module-group tests also checked
locations in UTF-8 and UTF-16. The normal route retains its 256-result cap.

The progress route checks the complete result before sending a chunk and
refuses more than 4,096 symbols or more than 8 MiB of framed output.
This does not raise compiler admission limits. Putting all 260 extra
functions inside a single linked project still produced SPX-G172 on
the tested profile.

## Fresh linked selection functions · #2664 and #2665

The [validator](../proofs/darwin-select/README.md) accepts fresh canonical
sources in a restricted fragment. It derives one expression from the
checked graph and another from the instructions of the linked arm64 leaf.
For each [recorded binary](../proofs/darwin-select/receipt.json), Z3 found
no possible difference in the wrapper return for any pair of signed 64-bit
inputs. The cases were minimum, maximum, a two-threshold bucket and two
constant choices with a reversed comparison. Each ran 64 native boundary
pairs as a separate check.

All four inverted select conditions and all three applicable changed
register comparisons produced counterexamples. Unsupported words, extra
returns, a source using addition and a stale receipt were refused. The
complete receipt replayed byte for byte on this machine.

[General production correctness](https://github.com/wavect/semaprax/issues/2528)
remains open. This validator assumes a fresh private context, the stated
ABI and a small set of straight-line instructions. It cannot certify
other profiles. [Direct aggregate match results](https://github.com/wavect/semaprax/issues/2541)
also remain outside the [v1 match contract](RFC-0002-ALGEBRAIC-DATA.md).
