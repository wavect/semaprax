# Vera III | Which caller depends on a broken promise?

Status: Comparative review.

Audience: verification and contract tooling contributors.

[Continue to Vera IV](VERA-INDUCTION-REVIEW.md) for recursive dependencies,
termination measures and interpreter depth.

Both tools accepted the valid program and rejected all three faulty ones. The difference
that matters for an agent fixing the code was **where to look next**.
When `keep` returned zero instead of its input, Vera rejected `keep` but
still reported the caller's postcondition as verified. SEMAPRAX reproduced
the failure inside `keep` from `app.main` and marked the caller's own
postcondition blocked. Fix the callee first.

[Run the trial](../benchmarks/cross-language-v1/vera/README.md#call-trial) ·
[Use the proof command](../scripts/graph_review/CALL_PROOF.md) ·
[Capture](../benchmarks/cross-language-v1/vera/call-local.json) ·
[Repeat](../benchmarks/cross-language-v1/vera/call-replay.json) ·
[Backend controls](../benchmarks/cross-language-v1/vera/call-backends.json)

## The matched experiment

Each program defines an identity function on nonnegative integers. A
zero-argument caller promises to return one. We changed an argument, added a second call
or changed the callee body. The caller is `score` in Vera and `app.main` in
SEMAPRAX. Vera spells the negative argument `0 - 1` and checks the
subtraction too. The two integer domains need not agree in general.
These failures use only small constants at the caller.

| Fixture | Vera v0.2.11 verifier | SEMAPRAX local proof |
| --- | --- | --- |
| [Good](../benchmarks/cross-language-v1/vera/calls/good.vera) | Five verified obligations, including the call precondition | [Both roots](../benchmarks/cross-language-v1/vera/calls/good.spx) proved |
| [Bad argument](../benchmarks/cross-language-v1/vera/calls/bad_argument.vera) | E501 at the call. Caller guarantee deferred to runtime, E522 warning. Arithmetic check verified | [Caller](../benchmarks/cross-language-v1/vera/calls/bad_argument.spx) refuted at the first callee requirement. Callee still proved on its domain |
| [Bad result](../benchmarks/cross-language-v1/vera/calls/bad_result.vera) | E500 on the callee guarantee. Caller guarantee and admission verified | [Callee and caller](../benchmarks/cross-language-v1/vera/calls/bad_result.spx) both refuted. Two interpreter replays identify the same callee clause |
| Repeated calls | First call verified, second rejected. Two Tier 3 rows for addition and the caller guarantee | Right-hand call refuted after the first succeeds |

Vera's modular result is useful when callers and callees are repaired
independently. The application's overall verification failed. Treating
a single verified caller row as permission to ship would lose that
fact. SEMAPRAX spends more solver work inlining actual bodies to answer
a different question about execution with this exact dependency. Keeping
that expansion bounded makes the tradeoff explicit.

## What we learned from Vera

We inspected the [release](https://github.com/aallan/vera/releases/tag/v0.2.11),
the [development snapshot](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
57 commits ahead and the queue of 100 open issues and eight PRs. The
release and snapshot were unchanged since [Vera II](VERA-BODY-REVIEW.md).
The executed tool was the pinned release wheel. Open proposals helped identify design questions. The experiments below
establish the observed behavior.

### Share facts but keep an independent check

The [released verifier](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L1309-L1321)
consumes a typed program, checks preconditions at use and can assume
imported guarantees. [#1525](https://github.com/aallan/vera/issues/1525)
explains why the verifier and generator need the same targets.
[PR #2066](https://github.com/aallan/vera/pull/2066) explores avoiding
repeat parses. [#2050](https://github.com/aallan/vera/issues/2050) shows
why an import spelling alone cannot establish a declaration exists.
Here a single checked module graph supplies resolved slots, targets,
types and expression IDs to both the symbolic and concrete paths.
The evaluator implements its own checked operations and control flow.
Sharing the graph still leaves common exposure to a compiler graph bug.
Imports stay outside this profile.

### Keep the original site and the actual failure

Vera [locates a call obligation at its use](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L2360-L2375)
even when the predicate comes from another declaration. This distinguishes
two calls on different lines. [#1951](https://github.com/aallan/vera/issues/1951)
asks how positions, outcomes and diagnostics stay synchronized.
SEMAPRAX records the root obligation and the selected failure's execution
stack, phase, ordinal and clause. Replay requires the complete event
sequence. A repeated call makes the
distinction visible. The [Vera fixture](../benchmarks/cross-language-v1/vera/calls/repeated.vera)
has two calls at column 3. The first is verified on line 14. The
second fails on line 15, where E501 also points. In the
[SEMAPRAX fixture](../benchmarks/cross-language-v1/vera/calls/repeated.spx),
the graph evaluator selects `body.tail.right`. The interpreter confirms
three clause events in order. The first call passes its requirement
and guarantee. The second fails its requirement. The graph supplies
the exact call expression ID, while the interpreter supplies the event
order. Expression IDs are scoped to this revision.

### Retain the costs and identity of specialization

Vera [combines instance results by source site](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L3833-L3857)
and preserves the worst outcome. [#1561](https://github.com/aallan/vera/issues/1561)
shows how generic termination measures can make a result depend on the
particular specialization. SEMAPRAX keeps each execution row as well as a
summary. The [good generic](../benchmarks/cross-language-v1/vera/calls/generic_good.spx)
returns its first input. In the [faulty generic](../benchmarks/cross-language-v1/vera/calls/generic_bad.spx)
it returns the second. Main fails in the Boolean call before reaching the
integer branch. Independent typed callers also reproduce failures for
both Boolean and signed integer instances. The latter is a separate root
test. Its failure says nothing about reachability from main. The live
unused-template test covers v14 and the instantiated examples use v34.
An unused template stays incomplete. Recursive termination and arbitrary
type substitution remain open research questions for this command.

### Expose empty domains and missing evidence

Vera [distinguishes author contradictions from inconclusive attribution](https://github.com/aallan/vera/blob/3f74d772768ed6d227018174e2dceb526170379f/vera/verifier.py#L6374-L6401).
[#1471](https://github.com/aallan/vera/issues/1471) asks which premises
actually contribute. In [our contradiction](../benchmarks/cross-language-v1/vera/calls/empty.spx),
`x >= 0` and `x < 0` suffice. A deletion pass removes `x < 10`. Removing
either surviving clause makes the domain satisfiable. The receipt
identifies the first two predicates by ordinal and graph ID. This is
one inclusion-minimal explanation for local requirements. It does not
attribute arbitrary axioms or verifier-derived facts.

[#1396](https://github.com/aallan/vera/issues/1396) highlights the danger
of counting an entire contract block. [#1993](https://github.com/aallan/vera/issues/1993)
tracks obligations without a demonstrated guard. This tool records every
declared requirement and guarantee separately and refuses to call a
function proved if it lacks a guarantee. A blocked or unknown check gives
no runtime assurance. For changes to the specification itself, the
[earlier comparison](VERA-REVIEW.md) and [baseline workflow](VERA-BODY-REVIEW.md)
remain useful. The [contract-strength discussion](https://github.com/aallan/vera/issues/2062)
and [roadmap proposal](https://github.com/aallan/vera/pull/2063) address
a similar concern. A body can satisfy a weakened promise.

## Token accounting

The costs below include raw file contents and exact emitted response
bytes, counted separately. The four matched cases are summed without
the additional SEMAPRAX controls. Counts exclude prompts, schema
explanations, retries and tool startup. The compact view presupposes a
reader that knows the positional schema. Vera emits readable diagnostics
and suggestions. The full SEMAPRAX receipt binds tooling and replay
hashes. These payloads do different jobs.

| Matched sum | cl100k_base | o200k_base |
| --- | ---: | ---: |
| Vera sources | 314 | 314 |
| SEMAPRAX sources | 267 | 267 |
| Vera verifier JSON | 3,233 | 3,256 |
| SEMAPRAX full JSON | 7,283 | 7,413 |
| SEMAPRAX compact JSON | 909 | 918 |
| Vera source plus verifier JSON | 3,547 | 3,570 |
| SEMAPRAX source plus compact JSON | 1,176 | 1,185 |

Compact responses used about 72% fewer tokens than Vera's default
verification JSON and about 88% fewer than the full SEMAPRAX receipts. Full
receipts cost more than twice as many tokens as the Vera responses.
For an agent, request compact output first and retain full evidence when
the precise tool and event bindings matter. All full and compact calls
perform the verification work. Reducing the output does not reduce the
number of solver queries.

| Additional SEMAPRAX control | Full / compact cl100k | Full / compact o200k |
| --- | ---: | ---: |
| Good generic | 1,900 / 281 | 1,929 / 282 |
| Bad generic | 2,990 / 519 | 3,043 / 525 |
| Contradiction | 1,640 / 237 | 1,671 / 239 |

## Work delivered

| Implementation | OPT issues |
| --- | --- |
| [Call lowering](../scripts/graph_review/call_terms.py) and bounds | [#1578](https://github.com/wavect/semaprax/issues/1578) [#1579](https://github.com/wavect/semaprax/issues/1579) [#1581](https://github.com/wavect/semaprax/issues/1581) |
| [Target validation](../scripts/graph_review/call_inventory.py) and [template status](../scripts/graph_review/prove_calls.py) | [#1580](https://github.com/wavect/semaprax/issues/1580) [#1582](https://github.com/wavect/semaprax/issues/1582) [#1583](https://github.com/wavect/semaprax/issues/1583) |
| [Clause-level decisions and contradictory cores](../scripts/graph_review/call_proof.py) | [#1584](https://github.com/wavect/semaprax/issues/1584) [#1585](https://github.com/wavect/semaprax/issues/1585) |
| [Concrete evaluator](../scripts/graph_review/call_eval.py) and [interpreter replay](../scripts/graph_review/call_replay.py) | [#1586](https://github.com/wavect/semaprax/issues/1586) [#1587](https://github.com/wavect/semaprax/issues/1587) [#1588](https://github.com/wavect/semaprax/issues/1588) |
| [Receipt regeneration and compact output](../scripts/graph_review/prove_calls.py) | [#1589](https://github.com/wavect/semaprax/issues/1589) [#1590](https://github.com/wavect/semaprax/issues/1590) |
| [Release comparison and measurements](../benchmarks/cross-language-v1/vera/call_trial.py) | [#1591](https://github.com/wavect/semaprax/issues/1591) [#1592](https://github.com/wavect/semaprax/issues/1592) |
| [Production backend controls](../benchmarks/cross-language-v1/vera/call_backends.py) | [#1594](https://github.com/wavect/semaprax/issues/1594) |
| [Failing expression identity](../scripts/graph_review/call_eval.py) and [repeated calls](../benchmarks/cross-language-v1/vera/calls/repeated.spx) | [#1595](https://github.com/wavect/semaprax/issues/1595) [#1596](https://github.com/wavect/semaprax/issues/1596) |
| This review and [usage guide](../scripts/graph_review/CALL_PROOF.md) | [#1593](https://github.com/wavect/semaprax/issues/1593) |

Two independent captures, each with two passes, matched byte for byte.
The focused Python suites covered 22 graph and proof tests and nine
trial and backend tests. The production interpreter, native executable
and Wasm module returned 1 for the valid fixture and selected a
requirement failure for the negative argument. These are two concrete
controls on one host. The solver trusts the compiler graph and its own
translation. Neither those checks nor the controls prove production
machine-code correctness. No full or changed quality gate ran.
