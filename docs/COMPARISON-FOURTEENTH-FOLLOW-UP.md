# Cross-project follow-up XIV

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This review revisits the Intent contract comparison, editor interoperability,
the [paired AILANG trial](AILANG-THIRTY-FIFTH-REVIEW.md) and the
[selector proof](COMPARISON-THIRTEENTH-FOLLOW-UP.md). It tests SEMAPRAX's
own behavior. The language comparison uses new Claude responses and the
same pinned AILANG release as the earlier run.

## Can a repair hide a weaker promise? · #2785

Yes. Consider a function on zero and one with the promise that the result
equals the input. It returns zero correctly and returns two at one.
An edit returns the input in both cases but permits **any** answer at one.
Checking that the new return satisfies the old promise finds the repair.
Trying other results only at inputs where both versions returned misses
the newly permitted answers.

The [comparison](../scripts/verification_audit/BOUNDARY-DELTA.md#check-the-old-promise-and-compare-alternate-answers)
now includes a repaired call after establishing the old obligations.
It challenges both graphs around the single verified result. An unverified
repair contributes no challenge coverage. The strict replay of the example
reported `weakened` and exit 1. Sampling remains bounded. A partial set of
challenges cannot establish preservation.

## Can a serializer break the editor connection? · #2786

The [LSP reader](../scripts/editor_lsp/wire.py) previously terminated the
session on `charset="utf-8"`. It now accepts quoted and unquoted UTF-8
and legacy utf8. Fragmented reads of consecutive frames preserved both
messages. Duplicate parameters, unsupported encodings, control whitespace
and unbalanced quotes failed before message dispatch.

## Can an agent submit four files intact? · #2787–#2789

The [new command and trial](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/README.md)
use named JSON strings. A complete source response can carry an exact
terminal LF. When declarations are already fixed, an agent can instead
send just expressions. The command checks all four projects before emitting
the bundle. A bad fourth candidate left stdout empty.

Both languages passed **8 of 8** full files as decoded. The previous
SEMAPRAX plain-file result was 0 of 8. The new prompts included templates
and batched the tasks, so several factors changed together. AILANG still
used fewer tokens for full files, 5,597 against 6,693.

Both languages passed **16 of 16** expression tasks over two rounds.
SEMAPRAX used seven more tokens in round one and 521 fewer in round two.
Haiku accounted for the overall saving. Sonnet favored AILANG. These four
problems and two models cannot establish a general token advantage.

The [receipt](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/results.json)
replayed byte for byte. All 24 SEMAPRAX files returned by the CLI matched
the scorer's source hashes. The run used the existing direct compiler build,
AILANG v1.3.0 in the macOS sandbox, the evaluator and strict bytecode VM.
The corpus is public and prior model exposure is unknown.

## What happens if a failing import returns? · #2790

The [host proof](../proofs/wasm-select/HOST.md) connects exact source and
module admission plus both decoded guard blocks to a terminal outcome for
every initial i32 depth. Under a non-reentrant host that preserves the
depth global, each failed check records one call. A returning host resumes
at `unreachable` and traps. A throwing host exits with an exception.
Neither path produces a value.

Five fresh selector modules and ten edited copies produced
[330 Node observations](../proofs/wasm-select/host.json). Replacing a
single trap with `nop` let one copy call the host **twice** and another
return a value after failure. The Lean checks rejected both mutations
for every fixture. A second build reproduced the receipt.

The [general proof issue](https://github.com/wavect/semaprax/issues/2528)
remains open. The scope here is a checked selector profile, a handwritten
host and Wasm model and the recorded toolchain. This provides no proof for
arbitrary memory, ownership, cleanup, runtime effects or all production
targets.

## Focused verification

The editor reader passed five tests. The challenge and boundary suites
passed eight and eleven respectively. The transport command and scorer
passed seven tests, and the host replay passed two. Lean 4.34 checked the
general theorem and five concrete instantiations with the recorded axiom
inventory. The two offline comparisons used private scratch on the external
SSD. No full quality gate ran.
