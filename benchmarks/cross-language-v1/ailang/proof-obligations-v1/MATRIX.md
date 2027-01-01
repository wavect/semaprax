# Obligation matrix

This extends the [matched square comparison](README.md) for #3995 to the other
categories in the issue. The [measured comparison](matrix-macos-arm64.json) used compiler
`09c740b724` on macOS arm64, AILANG 1.10.0 at `819838b`, a network-denied
AILANG wrapper, Z3 4.12.5 on its path and z3-solver 5.5.0.0 for SEMAPRAX.
Each lane covered the same 52 authored function obligations across 34 paired
cases with a 60-second command budget. The earlier square sample is separate.

| Observation | SEMAPRAX | AILANG |
| --- | ---: | ---: |
| Static proof | 33 | 27 |
| Bounded proof | 2 | 3 |
| Replayed refutation | 14 | 5 |
| Refutation without confirmed replay | 0 | 7 |
| Unknown | 3 | 3 |
| Unsupported | 0 | 4 |
| Runtime check only | 0 | 2 |
| Assumed helper | 0 | 1 |
| Total verification time | 13.129 s | 2.498 s |
| Maximum leader RSS | 178.8 MiB | 43.4 MiB |

Neither lane reported a contradiction, timeout or tool error. AILANG
decided the exact division and the false leap-year rule where SEMAPRAX
returned unknown (#4005). The latter also blocked the caller. AILANG
reported unsupported generic encoding and inconclusive recursive unrolling.
The checkout controls refused a stale receipt, refuted the altered helper
and withheld a full claim after its guarantee was removed. A weak guarantee
can still prove. This is a coverage comparison on these programs only.

## Division and calendar follow-up

After #4005, a [focused rerun](arithmetic-macos-arm64.json) of the
unchanged `failure_path` and `application_calendar` pairs yielded six static
proofs and three replayed refutations across all nine SEMAPRAX function
obligations. There were no remaining unknowns or contradictions in these
categories. The correct division table is exhaustive over four integers.
The false century rule fails in both the helper and its caller. The
[focused tests](../../../../scripts/graph_review/test_input_search.py)
also exercise replay of the unmodified receipts, signed overflow,
a zero divisor and a wrong table entry.

The rerun used the development CLI (`1ec27c20fd90`) with the new verifier
embedded. Compare decisions only. Its size, build profile and latency differ
from those of the optimized binary used for the 52-obligation sample.

## All categories after the fixes

The [repeat across all 34 pairs](replay-macos-arm64.json) used the development
compiler from `b3326dbec4` with the same solver installations and AILANG binary.
The new [replay checks](witness.py) cover record arguments, failures inside
a helper, and division by zero at the reported operator. The original source
hashes, tool digests and per-process observations are in each report.

| Outcome across 52 targets | SEMAPRAX | AILANG |
| --- | ---: | ---: |
| Static proof | 34 | 27 |
| Bounded proof | 2 | 3 |
| Replayed refutation | 16 | 12 |
| Unknown | 0 | 3 |
| Unsupported | 0 | 4 |
| Runtime check only | 0 | 2 |
| Assumed helper | 0 | 1 |

Every counterexample reproduced. Neither tool contradicted an expected
outcome. No SEMAPRAX function remained undecided in this sample. The controls
again rejected stale and partial evidence. The development compiler took
14.940 s across the verification processes and peaked at 393.8 MiB leader
RSS. AILANG took 1.878 s and reached 43.3 MiB. Build profiles, solver versions
and the work included in verification differ. The timed AILANG command does
not include the separate interpreter replay.

The square used exhaustive enumeration in that run. A [three-case follow-up](record-constructor-macos-arm64.json)
also decoded AILANG's `mk_Input(0)` model directly and confirmed the count
against the unique failing input. These runs cover the matched cases only.

## Cases

Each category has a true, a false and a weak contract. A weak contract holds
but leaves room for a wrong answer. Both languages get the same bodies, domains
and guarantees over checked signed 64-bit integers.

| Category | Source | Functions per case |
| --- | --- | ---: |
| `records` | The bounded square | 1 |
| `variants` | A tagged local value and a match | 1 |
| `utf8` | [record_text](../record_text.spx), optional text starting with `é` | 1 |
| `nested_calls` | [shipping](../shipping.spx), three functions | 3 |
| `recursion` | [Countdown](../../../../scripts/graph_review/record-countdown.spx) over every nonnegative count | 1 |
| `recursion_bounded` | The true countdown limited to 0 through 3, AILANG depth 6 | 1 |
| `collections` | [manifest_names](../manifest_names.spx), at most eight strings | 1 |
| `generics` | A generic choice and its integer caller | 2 |
| `overflow` | An increment with and without an upper bound | 1 |
| `failure_path` | Division with and without zero in the domain | 1 |
| `application_calendar` | [calendar](../calendar/README.md), including the century shortcut | 2 |
| `application_checkout` | The two [application-repair](../application-repair/README.md) predicates and their caller | 3 |

[matrix_cases.py](matrix_cases.py) derives variants from the existing fixtures
and stops if an anchor changes. The checkout case joins the application's three
modules into one file and adds contracts from its stated requirements.

## Reading a result

The denominator counts authored functions with a matched contract, once per
case. It excludes the SEMAPRAX entry point and internal solver queries.

| Category | Meaning |
| --- | --- |
| `static_proof` | The tool proved the declared domain |
| `bounded_proof` | A proof whose case limits collection length, or AILANG recursion by unrolling |
| `assumed_helper` | A guarantee is missing, or AILANG verified a caller while a helper stayed unproved |
| `runtime_only` | Proof unsupported, but one input passed with runtime checks |
| `unsupported`, `timeout`, `unknown`, `tool_error` | No verdict, for the stated reason |
| `refuted_replayed` | The counterexample failed again in that language's runtime |
| `refuted_unreplayed` | A reported counterexample without a confirmed execution |

`checked_semantics` in the JSON says whether checked execution satisfies each
guarantee. It is not a predicted verdict. It is null for a caller whose answer
depends on whether its helper is checked by body or by guarantee. A proof of a
false guarantee, a refutation of a true one, or a counterexample that returns
normally appears under `contradictions` and makes the command exit 3. Undecided
rows do not change the exit status. `semaprax_deficits` lists obligations that
AILANG decided and SEMAPRAX did not.

## AILANG witness replay

For the false square, [witness.py](witness.py) enumerates the 201 admitted
inputs and finds that only `count = 0` fails `result > 0`. It then runs four
programs with `ailang run`.

| Program | Required outcome |
| --- | --- |
| False guarantee at 0 with `--verify-contracts` | `ensures` fails in `bounded` on `result > 0` |
| The same program without checks | Returns 0 |
| False guarantee at 1 with checks | Returns 1 |
| Exact guarantee at 0 with checks | Returns 0 |

All four are needed for `confirmed`. If AILANG's record model can be read, its
count must also be 0. Otherwise `reported_count` is null, and the replay confirms
the failure at 0 without confirming what the solver reported. The current runner
also checks the observed single-field constructor syntax. Other cases decode
integers, booleans and the three observed record shapes. For selected pairs,
the failing clause and named function, unchecked execution and a passing
neighbor must all agree. A nested failure must occur on the named path.
Division by zero must fail even without contract checks. Unrecognized record
layouts, lists and generic arguments remain unconfirmed.

## Hostile controls

Using the proved checkout application, the runner replays its unchanged receipt,
then changes `total >= 100` to `total > 100` in a helper. The old receipt must be
refused as stale and a fresh check must not prove the helper. Removing that
helper's guarantee must stop both tools from getting a full claim. AILANG has no
receipt in this comparison.

## Run

Use the tools and network-denied wrapper described in the [README](README.md#run).

```sh
TMPDIR="$SSD_TMP" "$PYTHON" -I -B \
  benchmarks/cross-language-v1/ailang/proof-obligations-v1/test_matrix.py

"$PYTHON" -I -B benchmarks/cross-language-v1/ailang/proof-obligations-v1/matrix.py \
  --compiler "$SPX" --ailang "$AILANG" --ailang-wrapper "$WRAPPER" --python "$PYTHON" \
  --scratch "$EMPTY_SSD_DIR" --timeout 60 > "$SSD_TMP/obligation-matrix.json"
```

Repeat `--category NAME` to select categories. The report then sets
`complete_selection` to false. Each process has the given deadline and a 4 MiB
limit per output stream. SEMAPRAX also applies its own query limits. The report
includes elapsed time and peak memory for each verification process. Replays and
controls are excluded from the totals. One run cannot rank performance.

## Unresolved scope

- The strict AILANG command prints an error summary even for structured
  skipped and inconclusive outcomes. Only a complete matching negative
  inventory and a recognized summary qualify for these categories.
- Variants cover local values, not parameters or results. Collections cover
  string lists, not maps or integer lists. Generics use one integer instance.
- Uniqueness of weak contracts is measured only for the square, by the earlier
  script and for SEMAPRAX only.
- The `z3` found on `PATH` is pinned, but this does not prove which solver
  AILANG loaded. The two tools may use different versions.
- The focused rerun does not replace the 52-obligation sample. See also
  #3893, #3934, #3939, #3940 and #3955 for related proof scope.

These results apply only to the listed pairs, tool digests and budgets.
