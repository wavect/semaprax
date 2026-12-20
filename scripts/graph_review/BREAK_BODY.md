# Sample checked wrong-body mutations

This opt-in experiment generates private source candidates for one persistent,
pure scalar function and compares their observed interpreter outcomes with the
baseline. The input must already be canonical, check successfully, and have a
body consisting of a single decimal or Boolean literal or one value parameter
of the same return type. The supported scalar types are `i64`, `i32`, `u8`,
and `bool`. The compiler, source, argument list and scratch directory are
explicit absolute paths. The original source is never edited. Use a one-line signature,
individual one-line `requires` or `ensures` clauses, and the canonical block
layout. Integer replacements retain the `i32` or `u8` suffix when required.
The generator selects candidate source bytes. Fresh compiler output determines
whether the mutation is eligible.

```sh
python3 -I -B scripts/graph_review/break_body.py \
  --compiler "$SPX" --source "$SOURCE" --target demo.identity \
  --cases "$CASES" --scratch "$SSD_TMP" > receipt.json
python3 -I -B scripts/graph_review/break_body.py \
  --compiler "$SPX" --source "$SOURCE" --target demo.identity \
  --cases "$CASES" --scratch "$SSD_TMP" --verify "$PWD/receipt.json"
```

`CASES` is a JSON array of 1–16 argument arrays, in parameter order. Each
argument is a string in the interpreter's scalar syntax, for example
`[["0"],["2"],["-1"]]`. Zero-argument functions use `[[]]`. The request
allows at most four parameters, an 8 KiB case file and eight generated
candidates. Integers must be canonical decimal values in range and booleans
are `true` or `false`. The generator tries a bounded deterministic set of
constants and same-type parameter names. It does not search arbitrary bodies.

The baseline and each candidate are compiled to checked graphs. A candidate is
admitted only if the full checked comparison used by `mutation.py` confirms
that the named body alone changed, all other declarations and non-function
metadata remain identical, and the checked contract dependency interface is
unchanged. Compile refusal, unsupported graphs and changes outside that body
are reported as invalid, never as observed failures. Each admitted candidate
and the baseline run on every supplied case using the checked interpreter.
Every case records arguments, full outcomes and interpreter-envelope digests.

A case is `changed_return` only when both executions return successfully and
their returned outcomes differ. `same_sampled_behavior` means the successful
outcomes match on that case. `postcondition_failure` records the interpreter's
specific contract status after a successful baseline. The status does not
identify the failing frame. Other failures and non-returning baselines remain
`other_failure` or `baseline_not_returned`. None of these observations proves
that a mutant is incorrect, equivalent, killed by a test, or representative of
unseen inputs. Exit 0 means the bounded analysis completed, including any
invalid or inconclusive candidates. Exit 1 means refusal or stale replay.

The complete LF-terminated receipt binds compiler and analysis-tool hashes,
source bytes, exact case-file bytes, target, private candidate digests and
observations. `--verify` performs the full generation, graph checks and
interpreter executions again, then compares exact receipt bytes. It refuses
changed inputs, tools or evidence and grants no authority. The compiler and
stable filesystem are trusted. Hashes bind data without authenticating it.
Scratch files are temporary and stay under the supplied directory.
