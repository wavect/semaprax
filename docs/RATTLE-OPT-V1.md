# Rattle comparison and SEMAPRAX experiments

Status: branch experiment record. Results apply only to the cases described here.

Audience: contributors, tool authors and reviewers.

[Tracker #1004](https://github.com/wavect/semaprax/issues/1004) records the
sources, design review, historical token counts and hypotheses. Work here
uses SEMAPRAX main at `b9da4c83f`. The original comparison used `6564903`.
The [Rattle preview](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
is pinned throughout. The ninth review ran a matched Rattle expression CLI.
The separate paid agent trial has no measurements.

The [second review](RATTLE-SECOND-REVIEW.md) covers #1023 through #1028,
including the compact verdict response to the dense-edit regression.
The [third review](RATTLE-THIRD-REVIEW.md) covers #1029 through #1033,
including caller compatibility, read-only formatter edits, filesystem
staging, human diagnostic fields and per-density cost checks.

The [fourth review](RATTLE-FOURTH-REVIEW.md) covers #1034 through #1038.
It tests projection boundaries, comment-preserving Project revisions,
distant formatter edits and checked variant selection across three engines.

The [fifth review](RATTLE-FIFTH-REVIEW.md) covers #1039 through #1043.
It tests Unicode diagnostics, invisible characters, scalar spelling and
portable Project edit batches at two checkout roots.

The [sixth review](RATTLE-SIXTH-REVIEW.md) covers #1044 through #1047.
It compares complete and selective check responses, keeps direct terminal
fields on one line and verifies which tests actually ran.

The [seventh review](RATTLE-SEVENTH-REVIEW.md) covers #1048 through #1054.
It separates Project target policy from CPU requirements, corrects the
OCI mapping and compares focused decisions with an entire inventory.
It also tests checkout paths, indexed bytes and Apple platform selection.

The [eighth review](RATTLE-EIGHTH-REVIEW.md) covers #1055 through #1064.
It follows a small compiler from the input file to checked generated source,
compares three execution engines and measures the cost of replaying traces.

The [ninth review](RATTLE-NINTH-REVIEW.md) covers #1066 through #1073,
#1075 and #1076. It checks executable bytes in Lean and compares nine
pairs of running x86-64 programs with both input layouts controlled.

The [tenth review](RATTLE-TENTH-REVIEW.md) covers #1077 through #1082.
It follows the emitted instructions into byte-addressed stack memory,
checks write failure and compares both compilers on Anthropic's executable
x86 user-process model.

The [eleventh review](RATTLE-ELEVENTH-REVIEW.md) covers #1083 through #1087.
It connects a decimal expression target to the upstream Lean process
theorem and compares both complete executables under the same output protocol.

The [twelfth review](RATTLE-TWELFTH-REVIEW.md) covers #1089 through #1098.
It checks two independent SEMAPRAX encoders, validates actual native
and Core Wasm output from the release compiler and extends the direct
Rattle comparison across the accepted grammar corpus.

The [thirteenth review](RATTLE-THIRTEENTH-REVIEW.md) covers #1099 through #1102.
It derives the machine proof from raw input bytes and compares both
SEMAPRAX expression encoders with the Rattle CLI on 363 inputs.

The [fourteenth review](RATTLE-FOURTEENTH-REVIEW.md) covers #1103 through #1105.
It proves packed output with partial writes and compares three expression targets.

The [fifteenth review](RATTLE-FIFTEENTH-REVIEW.md) covers #1106 through #1108.
It checks the release compiler’s arithmetic and argument instructions against
the x86 model and compares nine native executables directly with Rattle.

The [sixteenth review](RATTLE-SIXTEENTH-REVIEW.md) covers #1109 through #1111.
It proves release overflow branches and compiles canonical scalar modules into
standalone Linux executables with a source-to-process theorem.

The [seventeenth review](RATTLE-SEVENTEENTH-REVIEW.md) covers #1112 through #1115.
It measures lossless diagnostic runs, rejects ambiguous editor check records
and reduces UTF-16 index storage for ASCII source.

The [eighteenth review](RATTLE-EIGHTEENTH-REVIEW.md) covers #1116 through #1121.
It separates frame extraction from workspace refresh, validates latency
evidence and bounds pending hot reload operations.

The [nineteenth review](RATTLE-NINETEENTH-REVIEW.md) covers #1122 through #1125.
It profiles a 100-caller edit, shares the checked entry during Web root
selection and compares complete responses from two local compilers.

The [twentieth review](RATTLE-TWENTIETH-REVIEW.md) covers #1126 through #1130.
It adds revision-bound UTF-8 edits to JSON-RPC and MCP, measures both
directions of the exchange and checks redundant scalar validation.

The [twenty-first review](RATTLE-TWENTY-FIRST-REVIEW.md) covers #1131 through #1137.
It measures brief feedback, recovery and MCP discovery, verifies receipt
identities independently and introduces opt-in edit-only sessions.

## What to take from Rattle

- [Proof derivation](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/derivation/README.md)
  gives a repair agent named goals and local facts. A useful measure is how
  often an agent can resolve one without fetching another complete proof.
  Count expansions, unsuccessful attempts and the final check. The list
  search below saved supplied steps but cost more kernel time.
- The [audit](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL_DETAILS.md)
  makes stale reuse and specification interpretation concrete concerns.
  Check a changed callee before consuming any caller cache hit. Evaluate
  generated programs independently so that several backends sharing a
  frontend error cannot validate each other.
- The [development workflow](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills/rattle/SKILL.md)
  motivates a short feedback cycle. Report startup, refresh, proof and
  artifact build independently. Retaining a session eliminated most startup
  cost in one small Project. Its refresh time says little about a large build.
- The [bootstrap boundary](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#bootstrapping)
  matters to a consumer. Record separately which proposition was checked,
  which artifact bytes were examined, how a model interprets them, what the
  foreign host must guarantee and what actually ran. A conditional result
  stays conditional even when every observed example succeeds.

## Decision record

Most experiments ran locally. The [Linux consumer job](https://github.com/wavect/semaprax/actions/runs/50524912733) reproduced the Wasm proof and the paired benchmark fixtures independently. None promotes a completion matrix row.
Follow each linked directory for its inputs and focused replay instructions.

| Issue | Branch evidence | Remaining work or decision |
| --- | --- | --- |
| #1005 | [Paired lane](../benchmarks/cross-language-v1/rattle/README.md) freezes three tasks, common properties, hostile cases, qualification and cost accounting. 68 fixture tests passed. | Synthetic qualification and recount reproduced on Linux and macOS. No real trials were authorized and no language ranking follows. |
| #1006 | [Request selector](../benchmarks/cross-language-v1/repair_context/README.md) compares complete framed requests after exact replay, under both pinned tokenizers. | Keep automatic selection opt-in. The external adapter still needs production integration and held-out repair data before any default change. |
| #1007 | [Targeted help](../benchmarks/cross-language-v1/repair_context/README.md) reproduced five diagnostics and checked their fixes. Unchanged examples can be suppressed within a revision. | Five held-out local choices per arm gave short 0, topic 1, targeted 0. Keep opt-in. Project profiles fall back to routes and supplied type facts remain a limitation. |
| #1008 | [Strict snapshots](LAW-SET-V1.md#experimental-strict-comparison) preserve verdict and counts across sparse pages in a 100-law test. | [Five edits at six densities](../benchmarks/cross-language-v1/repair_context/README.md#authenticated-proof-goal-changes) matched all 3000 decisions. With one affected law o200k replies fell 90.7%. With 100 they rose 61.6%. Keep opt-in. |
| #1009 | [Opaque caller cache](MODULAR-PROOF-TASK-CACHE-V1.md#experimental-opaque-caller-reuse) checks the changed callee first. See the 100-caller sample below. | Retain opt-in. The diamond invalidated inlined work. Failed edits saved no solver calls. See the paired edit samples below. |
| #1010 | [Source evaluator](../tests/scalar_status_backend_equivalence/differential/source_oracle.rs) detects wrong binding, comparison and eager evaluation. A 32-seed campaign required native O0/O2 and Wasm. | [Binding-preserving shrinking](SEMANTIC-KERNEL-V1.md#generated-source-oracle), 100 grounded SMT queries and 320 further cases over 64 seeds passed. Coverage is finite and single-module. |
| #1011 | [Contract review](../benchmarks/cross-language-v1/contract_review/README.md) distinguishes rejection, predicate faults and changed allowable results. A Project candidate test replayed all inputs from −3 to 3 and found the lost zero. | Keep this bounded read-only review separate from approval. |
| #1012 | [Law bank](../benchmarks/cross-language-v1/contract_review/README.md) exposes the conservation-only no-op and independent debit witness. | Current-source criteria and disposable candidates passed five money checks and 240 finite retry observations. Static protocol coverage alone misses all four changes. |
| #1013 | [Scalar Wasm](../proofs/shifted-wasm/README.md) checks one exact code payload with Lean, nine Wasm corruption controls and nine interpreter/Node observations. | The block semantics and source translation are trusted. The clean Linux replay matched. The result is limited to this export and its explicit model. |
| #1014 | [Guarded summaries](MODULAR-SCALAR-LAW-V1.md#experimental-guarded-summary-profile) check conditional and lazy calls with explicit replay. | Retain opt-in. Four conditional terms used 26 obligation scripts and 143737 bytes versus one script and 14914 bytes inlined. Seven runtime controls passed on four lanes. |
| #1015 | [Countdown](../proofs/rattle-countdown/README.md) checks progress and a source iteration bound. The sum driver at 1000 returned 500500 with 14019 interpreter steps and exhausted 14018. | Keep the restricted proof profile. No native resource bound follows. |
| #1016 | [Foreign review](../benchmarks/cross-language-v1/boundary_review/README.md) traces one public wrapper through a checked forwarder to a guarded Rust import. | [Two Linux SDK tests](https://github.com/wavect/semaprax/actions/runs/50526210608) replayed both routes. A wrong zero passed the range guard. The view stays conditional and read-only. |
| #1017 | [Accumulator reversal](../proofs/rattle-list/README.md) has pinned Lean replay, physical list counts and full vector observations on Linux. | Keep the reference. The accumulator lost one depth slot (253 versus 254). Interpreter admission refused SPX-F102. |
| #1018 | [Target review](../benchmarks/cross-language-v1/boundary_review/README.md) derives per-entry changes and checks physical transcripts, pipe failure and repeated cleanup. | Preserve explicit target refusals. The observed paths have no authority over other targets. |
| #1019 | [Consumer replay](../proofs/shifted-wasm/README.md) rebuilds locally and can require an exact caller-supplied artifact. | Released v0.10.1 compilers on macOS and Linux reproduced the exact bytes. CI rejected nine corrupt packs including rehashed changes. |
| #1020 | [Proof search](../proofs/rattle-list/comparison.json) established five goals automatically and ten with one supplied step. Median kernel time was 2.472 s against 0.219 s by hand. | Stop rule reached. Keep the experiment disabled by default. Both harness arms used zero model calls. External authoring cost is unknown. |
| #1021 | [Thirty paired edits](../benchmarks/cross-language-v1/rattle/local-refresh.json) had median/p95 refresh of 67.479/78.692 ms retained and 614.458/745.272 ms including fresh setup. | [540 measured refreshes](../benchmarks/cross-language-v1/rattle/README.md#paired-edit-and-delivery-measurements), 60 measured law comparisons and three cold native builds. Profile high-fanout refresh. No cross-host ranking. |

## Request tokens

Aggregate [live counts](../benchmarks/cross-language-v1/repair_context/local-selection.json)
for six views. Each row makes six separate choices. Three favored JSON and
three favored model-text. Five of six historical views had changed bytes.
The measured inputs came from the live producer and its exact replay.

| Tokenizer | Frame | Always JSON | Always model-text | Selected |
| --- | --- | ---: | ---: | ---: |
| cl100k_base | JSON string | 228306 | 193080 | 192717 |
| cl100k_base | Raw | 215525 | 182130 | 181775 |
| o200k_base | JSON string | 230291 | 193376 | 193008 |
| o200k_base | Raw | 220150 | 184672 | 184314 |

For the o200k JSON frame, selection saved 37283 input tokens against JSON
and just 368 against always using model-text. Large graphs dominate these
totals. The smaller views still benefit from JSON. A count does not establish
extraction accuracy, provider charges, output tokens or accepted fixes.

## Caller cache sample

A single local run used 100 separate installed-tool requests for each row.
A shared Project cache served all callers within each row. The equivalent
edit changed `value + 1` to `1 + value`. The third row started with an
empty cache at the edited revision.

| Phase | Fresh tasks | Reused tasks | Reserved solver queries | Elapsed ms |
| --- | ---: | ---: | ---: | ---: |
| Initial | 401 | 99 | 802 | 43041 |
| Equivalent edit | 1 | 499 | 2 | 2844 |
| Cold edited revision | 401 | 99 | 802 | 36963 |

All warm plans equaled the cold plans. Substituting `value` for the
increment caused the installed solver to refuse every caller in both
caches. This refusal also covers unknown or incomplete evidence. It
does not by itself establish a counterexample. Reserved queries measure
host work, and the sample does not estimate p95.

The targeted test was linked separately against the existing library.
For a focused replay with a provisioned build, set `SEMAPRAX_LAW_Z3` to
the absolute solver path and `SEMAPRAX_LAW_Z3_VERSION` to its exact
version output. The test is opt-in.

```sh
cargo test --locked --offline -p semaprax --test project one_hundred_opaque_callers_recheck_the_leaf_before_reuse -- --ignored --nocapture --test-threads=1
```

### Paired edit latency

The [raw observations](../benchmarks/cross-language-v1/rattle/opaque-edits.csv)
cover 30 alternating-order pairs per edit on macOS with Z3 4.12.5. Every
warm sample reloads the same 2164-byte authenticated payload. The timer
starts with edited source on disk and cache in memory, includes tool open,
Project authentication and proof, and ends at the returned decision for
one law. The failed leaf returns its first diagnostic at that decision.
Nearest-rank percentiles use observations 15 and 29. The sampled test
process group peaked at 46192 KiB. Short-lived children can escape sampling.

| Edit | Warm p50 / p95 ms | Cold p50 / p95 ms | Warm / cold reserved queries |
| --- | ---: | ---: | ---: |
| Equivalent leaf, full requested law | 112.292 / 128.700 | 649.558 / 702.545 | 2 / 16 |
| Wrong leaf, first refusal | 107.040 / 123.241 | 107.219 / 124.375 | 2 / 2 |

All paired proof traces or refusals matched. The diamond test also checks
the chains from both parents to the leaf. The leaf and both inlined parents
needed fresh work. Changing the proof timeout displaced every slot. Returning
to the original configuration paid the cold cost once. A missing dependency
failed authentication and a truncated snapshot failed to load. The existing
installed cache test separately exercised stale source, cross-Project input,
tampering, cancellation and timeout. These tests cover the fixed empty
assumption set of this profile. They grant no cross-policy reuse.
