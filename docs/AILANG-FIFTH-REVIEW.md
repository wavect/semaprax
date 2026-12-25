# AILANG review V | What survives a repair?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review IV](AILANG-FOURTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [Review issue #1352](https://github.com/wavect/semaprax/issues/1352)

A comment after the last declaration exposed two different problems.
The AILANG release refused to format our example and left it intact.
SEMAPRAX already formatted it, but a separate identity repair could
silently delete comments. The repair now preserves them through preview,
ordinary application and evidence-gated application. This is the most
important correctness change in this batch.

The [development snapshot](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b)
was unchanged from review IV. We reviewed the open reports and both open
PRs again. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
includes a staleness advisory and model-registry changes. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
records triage outcomes and a timing referral. Neither is counted as a
shipped language capability. All new AILANG execution here used
[v1.1.0](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
at `154bc3aa5df701f331cfe7da7e44038e5060b26a`. The receipts identify
both measured executables by digest.

## How a final comment changes the result

[Issue #2541](https://github.com/sunholo-data/ailang/issues/2541) describes
attachment failures in tracked files. The development
[attacher](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/format/attach.go#L590-L715)
gives same-line trailing comments special handling. It refuses when it
cannot assign a boundary. The [corpus test](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/format/corpus_comment_test.go#L13-L32)
distinguishes refusals from marker loss. That distinction matters when
evaluating a tool that writes source.

We ran the [formatter experiment](../benchmarks/cross-language-v1/ailang/formatting/README.md)
twice. Both runs produced [identical observations](../benchmarks/cross-language-v1/ailang/formatting/local.json).
All seven valid pairs passed their respective pre-format checks. Numbers
below are `o200k_base` tokens in the formatted **source**. A refusal has no
formatted-source cost.

| Paired case | AILANG | SEMAPRAX |
| --- | ---: | ---: |
| Header and one function | 20 | 26 |
| Nested conditional | 38 | 37 |
| Two identical comments | 32 | 38 |
| Interior comments and comment-like string, no final comment | 43 | 49 |
| Only a final standalone comment | refused | 25 |
| Same interior case plus final comment, LF | refused | 52 |
| Same interior case plus final comment, CRLF | refused | 52 |

Every successful output passed its checker, retained the tested markers or
repeated lines, and formatted to the same bytes a second time. Removing
only the final comment from the LF case restored AILANG formatting. A single
final comment after a simpler declaration reproduced the refusal. Both
tools also refused a malformed parameter list without changing input.
AILANG produced shorter source in three of the four shared successes.
This small, deliberately selected corpus cannot estimate refusal rates
in a project or the average cost of either language.

For [#1348](https://github.com/wavect/semaprax/issues/1348) and
[#1349](https://github.com/wavect/semaprax/issues/1349), the
[repair implementation](../src/repair/comments.rs) attaches comments
using offsets after inserting `@id`. It independently checks the changed
AST, reparses the published candidate, compares ordered comment text,
requires a stable second rendering and retains the HIR and graph checks.
[Patch tests](../tests/semantic/patch_v3.rs) include CRLF, repeated and
interior comments, preview digest equality and stale evidence.
Bare v3 selectors bind the semantic revision. [Evidence v2](SEMANTIC-PATCH-EVIDENCE-V2.md#identity-assignment-and-comments)
additionally binds exact input bytes. A comment-only edit invalidated
evidence replay with `SPX-G132` before publication. The preview supplies
the exact candidate text digest. These results concern single-file repair.
[#1351](https://github.com/wavect/semaprax/issues/1351) records the separate formatter trial.

## How much context should an agent request?

AILANG's [diagnostic fixtures](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/diag/doc.go#L1-L16)
connect a recurring mistake to a diagnostic and an actionable suggestion.
Its [prompt implementation](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/prompt.go#L255-L271)
explains why the [version concern in #2617](https://github.com/sunholo-data/ailang/issues/2617)
needs care. The measured binary identified both its active prompt and
its embedded headers as `v0.16.21`. Prompts have their own release series.
A version difference alone cannot establish that an example is stale.
[Issue #2593](https://github.com/sunholo-data/ailang/issues/2593) gives a
stronger test. An example can type-check yet teach the wrong output order
when two values happen to coincide.

The [teaching trial](../benchmarks/cross-language-v1/ailang/teaching/README.md)
measures plain-text references and complete JSON responses separately.
[The receipt](../benchmarks/cross-language-v1/ailang/teaching/local.json)
replayed byte-for-byte, including the tool and tokenizer identities.

| Output | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| AILANG embedded full prompt | 123,359 | 35,666 | 35,942 |
| AILANG embedded compact prompt | 3,363 | 1,121 | 1,126 |
| SEMAPRAX embedded guide | 82,423 | 22,300 | 22,331 |
| SEMAPRAX diagnostic examples section | 7,955 | 2,616 | 2,605 |
| Same section with duplicate example text omitted | 6,593 | 2,104 | 2,093 |
| SEMAPRAX lesson for an observed `SPX-P220` | 1,025 | 337 | 338 |

The strong comparison is within the two section rows. Re-extracting all
examples from the same retained text confirmed the same metadata and
source digests. The compact wire saved **512 tokens** on either tokenizer,
19.7% on `o200k_base`. AILANG's compact sheet covers general syntax. Its
scope differs from both SEMAPRAX's examples section and its single-error
lesson. The latter also requires the caller's source and a live check.
We measured no model success rates, total session bills or latency gains.

[Guide tools](../scripts/guide_examples/README.md) now support these choices.

- [#1340](https://github.com/wavect/semaprax/issues/1340) and [#1354](https://github.com/wavect/semaprax/issues/1354) require an actual error on held source. The first experiment returned the same incorrect `vec_of(1)` example the caller supplied. The final lesson includes the live message and help plus the installed index's advice to supply an explicit type. Multiple rules for one code remain alternatives.
- [#1341](https://github.com/wavect/semaprax/issues/1341) and [#1355](https://github.com/wavect/semaprax/issues/1355) preserve an entire heading and its nested sections or refuse the budget. The compiler checks the examples. Narrative accuracy still requires review.
- [#1342](https://github.com/wavect/semaprax/issues/1342) compares historical rows by position against fresh results. A reorder can appear as several changes. Old provenance remains untrusted.
- [#1353](https://github.com/wavect/semaprax/issues/1353) binds the measured outputs to the selected binaries and guide. Replaying a different tool requires a new observation.

## Advice and edits have different obligations

[AILANG #539](https://github.com/sunholo-data/ailang/issues/539) describes
misleading diagnostics for foreign keywords. [#2302](https://github.com/sunholo-data/ailang/issues/2302)
describes irrelevant numeric advice. SEMAPRAX's parser already stops at
its first syntax error. Its actionable gaps were the advice and edits.

The [editor tests](../tests/projections/editor_buffer.rs) cover three changes.
[#1343](https://github.com/wavect/semaprax/issues/1343) keeps `255u8` as
a possible spelling and removes impossible `256u8` advice.
[#1344](https://github.com/wavect/semaprax/issues/1344) recognizes the
distinct `field` and `payload` diagnostics for record and variant literals.
It publishes a suffix edit only if the whole candidate checks.
[#1345](https://github.com/wavect/semaprax/issues/1345) uses lexer tokens
and error anchors for selected `data`, `switch` and `case` shapes. The
explanation carries source offsets. It leaves translation choices with
the author and preserves the ordinary diagnostic.

## Which checks actually ran?

[AILANG's CLI](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/main_run.go#L132)
and its [refusal test](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/run_contracts_e2e_test.go#L69-L85)
make [#2616](https://github.com/sunholo-data/ailang/issues/2616) explicit.
The checked run option refuses the bytecode VM. [#1955](https://github.com/sunholo-data/ailang/issues/1955)
reports a quantified contract verified by a solver but unavailable to the
evaluator. The inspected [Go lowering](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/gen/lower/expr.go#L119-L127)
also erases a `Forall` expression to true. This observation concerns that
code path. It does not characterize all verification or execution modes.

SEMAPRAX now provides three separate forms of local evidence.

| Question | Route and observation |
| --- | --- |
| What did the tool inventory? | [#1346](https://github.com/wavect/semaprax/issues/1346) adds `--functions` to the [audit](../scripts/verification_audit/README.md). A function with zero clauses is distinct from an unknown row. Brief output retains coverage counts when rows are omitted. [AILANG #2688](https://github.com/sunholo-data/ailang/issues/2688) motivated retaining the reason for incomplete coverage. |
| Which clauses ran? | [#1347](https://github.com/wavect/semaprax/issues/1347) adds [bounded clause events](INTERPRETER-V1.md#optional-contract-trace). The audit rechecks the ordinary outcome, source, graph and clause identities. Two passing obligations passed strict coverage. Adding an uncalled third obligation failed it. A nested precondition failure identified the helper and left the outer postcondition unobserved. A 2,048-byte limit dropped both events and strict coverage refused. |
| Did the backends agree? | [#1350](https://github.com/wavect/semaprax/issues/1350) runs the [local backend audit](../scripts/verification_audit/BACKENDS.md). All three returned `3` for the passing probe. Input `0` failed `requires` and `2` failed `ensures` across all three. A missing Node executable produced incomplete evidence. Agreement on failure still fails strict mode. |

The trace covers eligible zero-argument `i64` functions. The backend
comparison uses a checked pure scalar `app.main` with a postcondition.
It compares returned values and failing phases. It cannot certify matching
call frames across backends, universal machine-code correctness or support
for arbitrary quantified contracts. No new proof claim follows from these runs.

## Verification scope

Focused checks ran serially on one Mac with pressure and swap monitoring.
The editor suite passed 20 tests. Patch v3 passed 11, the capsule and receipt
known-answer test passed, and both selected ordinary interpreter checks
passed. Python checks passed for guide tools (18), audit and trace (19),
backend comparison (6), formatting (5) and teaching (6). Both paired
experiments ran with external programs restricted to local scratch writes
and no network. No full or changed quality route, Rust library-wide harness,
hosted CI, model evaluation or second host was run. Existing completion
claims remain unchanged.
