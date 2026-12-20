# Vera VIII | Can two proved functions disagree?

Status: Comparative review.

Audience: verification and contract tooling contributors.

**Yes.** With `requires x == 1234567` and `ensures result >= 0`, changing
a function from returning zero to returning one preserves its guarantee.
The new [behavior comparison](../scripts/graph_review/BEHAVIOR_PREVIEW.md)
found the shared input and reproduced both different results with the
ordinary interpreter. This can catch a behavior change even when no
obligation was lost and the declared contract stayed identical.

[Reproduce the measurements](../benchmarks/cross-language-v1/vera/README.md#behavior-comparison-work-and-replay-traffic) ·
[Agent commands](../scripts/graph_review/AGENT_TRANSPORT.md) ·
[Earlier study](VERA-INCREMENTAL-REVIEW.md)

## Upstream review, 2026-12-20

The [released verifier](https://github.com/aallan/vera/releases/tag/v0.2.11),
[main revision](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
and the list of 100 open issues and eight open pull requests were unchanged
from the preceding review. The paired run uses released Vera. Pending
changes are design references only.

| Vera evidence | Consequence for SEMAPRAX |
| --- | --- |
| [Contract strength #2062](https://github.com/aallan/vera/issues/2062) and [self-repair #1893](https://github.com/aallan/vera/issues/1893) describe how an agent can optimize for a weak validator. | A proof delta, a change to allowed results and an actual change in output answer three different questions. Select the function by persistent identity and ask for a distinguishing input even after a clear preview. |
| [Overflow #1961](https://github.com/aallan/vera/issues/1961) concerns conclusions drawn after an operation that cannot return its mathematical value. [Unguarded obligations #1993](https://github.com/aallan/vera/issues/1993) concerns gaps between proof and enforcement. | Require each target to prove independently before comparison. Constrain evaluation safety and replay both successful typed values. Unsupported or incomplete targets cannot produce a positive equality finding. |
| [Function caching](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/cache.py) covers spans, dependencies, imports and timeouts. [Session logic](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/session.py) replays evidence per function. | Use distinct keys for body proof and contract comparison. Body reuse depends on the entire checked node. Contract analysis ignores only the body. Preserve work limits so a cache hit cannot give a later function more budget. |
| [PR #2066](https://github.com/aallan/vera/pull/2066) amortizes library parsing. [PR #2057](https://github.com/aallan/vera/pull/2057) moves expensive verification off the request path. | Measure the entire local edit loop as well as work counters. Combine adjacent identity checks while retaining a pre-execution digest and a fresh final digest. Keep independent replay outside both caches. |
| [Speculative edits](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/extensions.py) let an agent ask about a proposed source and a proof delta. | Price the baseline, edits, guide and exact replay as well as replies. Retain the full report on the verifier when possible. A reference alone gives no authority. |

## Comparing implementations

[Driver](../scripts/graph_review/behavior_preview.py) ·
[Live cases](../scripts/graph_review/test_behavior_preview.py) ·
[Earlier finite sampling](../scripts/graph_review/paired/README.md)

The caller supplies two sources and one stable function ID. Each source goes
through a cold compiler graph and body proof. The two targets must have matching
value signatures with up to four Boolean or signed 64-bit inputs and one
scalar result. Both lowerings must use the same positional variables.

1. Check that the conjunction of safe preconditions has a model. Disjoint
   domains cannot establish matching behavior.
2. On that domain, ask whether both bodies can safely return different values.
   Retain uncertainty when the bounded query cannot answer.
3. For a difference, run both original sources with the same model arguments.
   Validate interpreter envelopes, source revisions, function identities,
   arguments, return types and predicted values. Any mismatch refuses output.
4. Bind the report to both proofs and tools. Exact replay repeats the work.
   A compact summary can name the report but cannot substitute for it.

The example input lies outside the earlier seven-value sampling lattice.
A difference warrants review. It can be intentional. The query says nothing
about inputs removed by a new precondition, so keep contract comparison.
No result here proves production machine code, termination of arbitrary
recursive functions, or equivalence of complete modules.

## Cost of five edits to eight identity functions

[Trial](../benchmarks/cross-language-v1/vera/behavior-local.json) ·
[Repeat](../benchmarks/cross-language-v1/vera/behavior-replay.json) ·
[Compact reply costs](../benchmarks/cross-language-v1/vera/behavior-costs.json)

Both SEMAPRAX modes use the same current binary, body prover and edits.
The trial includes initialization, resubmission, a spacing change, a broken
body, a widened guarantee and restoration. Each complete receipt must match
a fresh preview byte for byte. Released Vera must agree with its own fresh
speculative response. The two runs matched outside timing fields.

| Work including initialization | Baseline reuse only | Incremental |
| --- | ---: | ---: |
| Compiler graph invocations | 13 | 7 |
| Full compiler reads for identity | 31 | 14 |
| Function proof calls | 54 | 11 |
| Attempted body queries | 264 | 54 |
| Actual solver calls | 214 | 42 |
| Contract rows evaluated | 45 | 11 |
| Compiler hashing, first run | 2.413 s | 1.116 s |
| Elapsed, first run | 7.369 s | 4.262 s |
| Elapsed, repeat | 7.382 s | 4.157 s |

The broken body needed one fresh proof and **zero** contract evaluations.
Its result was still refuted. Widening the guarantee required two contract
evaluations because the first changed the budget position for a later row.
The whole run reused 43 body proofs and 34 compatible comparisons. A literal
false conjunct or negated true term avoided 12 of 54 solver constructions.
[Cache policy](../scripts/graph_review/INCREMENTAL.md) · [Solver policy](../scripts/graph_review/BODY_PROOF.md)

Vera took **0.464 s and 0.461 s** in process. SEMAPRAX still launches the
compiler for checked graphs, performs contract comparison and replays
counterexamples. Its compiler hashing alone took more than the entire Vera
run. The previous incremental measurements were 5.040 s and 5.063 s.
These are two local repetitions in fixed order with instrumentation after
imports. The comparisons exclude the fresh oracles. Neither a speed ranking
across workloads nor a claim about editor responsiveness follows from this.

The filtered Rust test rebuilt the compiler. Its executable digest changed,
so both published trials above were repeated with the new binary. The
[pre-rebuild pair](https://github.com/wavect/semaprax/tree/e047c4fd3/benchmarks/cross-language-v1/vera)
had the same work counts and took 3.918 s and 3.908 s with reuse. Differences
between builds cannot be attributed solely to the cache.

On these five fresh responses, the ordinary compact format took 519
cl100k tokens, the packed format 295 and Vera 671. Removing the spacing
case gives 436, 253 and 345. With o200k the five-edit totals are 525, 294
and 692 respectively. The [recount](../benchmarks/cross-language-v1/vera/README.md#behavior-comparison-work-and-replay-traffic)
checks that decoding reproduces every compact byte. Vera and SEMAPRAX
expose different evidence. These counts measure replies alone.

## When a smaller packet helps

[Conversation costs](../benchmarks/cross-language-v1/vera/behavior-conversation.json) ·
[Packet rules](../scripts/graph_review/MULTI_EDIT.md) ·
[Receipt binding](../scripts/graph_review/LOCAL_REPLAY.md)

These are SEMAPRAX transport alternatives for the same seven
[archived edits](../benchmarks/cross-language-v1/vera/edit-local.json).
Each case counts its own baseline, request and reply, then repeats the
baseline and request for a fresh verification with a second reply.
One mode uploads the previously generated full receipt. The other assumes
the verifier already retains it and sends the expected digest. Both must
perform the same full comparison. The model excludes the original production
of that retained evidence, shell flags, paths, framing and surrounding
conversation. Token costs are measured separately per serialized component.

| Seven edits plus seven replays | cl100k | o200k |
| --- | ---: | ---: |
| Single replacement, compact replies, upload full receipts | 34,339 | 34,814 |
| Multiple replacements allowed, packed replies, upload full receipts | 33,725 | 34,174 |
| Single replacement, compact replies, local receipts | 3,409 | 3,404 |
| Multiple replacements allowed, packed replies, local receipts | 2,795 | 2,764 |
| Previous row plus full guides on first use | 4,961 | 4,939 |
| Previous transport with short agent reference on first use | 3,025 | 2,997 |

The first four rows assume known formats. With equal storage assumptions,
most savings came from reply packing. The request optimization saved only
two cl100k tokens per seven live edits. The complete guides for both codecs
recover their additional cost on batch four. The short CLI guide costs 230
cl100k or 233 o200k tokens and pays for itself on the first batch. This
assumes the agent can run the packaged encoder and decoder. It does not
measure how well a model learns either protocol.

For a separate request with `x + 0` inserted in two distant function bodies,
the single replacement spanned 838 bytes and cost 320 cl100k tokens. The
multi-edit request used 100 bytes and 56 tokens. A live test restored the
source, checked it, replayed the full report and round-tripped the packed
reply. A different file with a matching caller-supplied digest still failed
the fresh byte comparison. The token table excludes this eighth request.
[Live replay controls](../scripts/graph_review/test_local_replay.py)

## Evidence storage

The prior V24 page occupied 262,115 of 262,144 bytes. Updating the guides
exhausted both the ordinary writer and its V23 fallback. The
[custody refresh](../scripts/refresh-source-custody.py) can now recompress
the V24 skeleton and binary digest trailer as one DEFLATE stream with the
already supported pinned Zopfli package. The new page occupies 254,504 bytes.
Readers, logical bytes, inverse checks, historical views and page bounds
retain their existing rules. The [codec tests](../scripts/test_refresh_source_custody.py)
cover an exact inverse, excess bytes and cap refusal.

## OPT work on the branch

| Issue | Scope |
| --- | --- |
| [#1682](https://github.com/wavect/semaprax/issues/1682) | Share compiler identity checks at adjacent incremental proof boundaries |
| [#1683](https://github.com/wavect/semaprax/issues/1683) | Exercise compiler drift and count real digest reads under reuse |
| [#1684](https://github.com/wavect/semaprax/issues/1684) | Avoid solver construction for trivially impossible body counterexamples |
| [#1685](https://github.com/wavect/semaprax/issues/1685) | Differentially test scalar proof shortcuts against the ordinary solver |
| [#1686](https://github.com/wavect/semaprax/issues/1686) | Send separated source changes without retransmitting unchanged spans |
| [#1687](https://github.com/wavect/semaprax/issues/1687) | Measure token cost over a whole edit conversation including setup and replay |
| [#1688](https://github.com/wavect/semaprax/issues/1688) | Reuse checked contract comparisons across body-only edits |
| [#1689](https://github.com/wavect/semaprax/issues/1689) | Test comparison reuse across context drift, budgets and proof failure |
| [#1690](https://github.com/wavect/semaprax/issues/1690) | Find real behavioral changes hidden by weak scalar guarantees |
| [#1691](https://github.com/wavect/semaprax/issues/1691) | Replay a symbolic difference on both checked interpreter inputs |
| [#1692](https://github.com/wavect/semaprax/issues/1692) | Measure hashing, solver, and contract comparison work on the same edits as Vera |
| [#1693](https://github.com/wavect/semaprax/issues/1693) | Publish Vera follow-up with performance costs and proof limits |
| [#1694](https://github.com/wavect/semaprax/issues/1694) | Keep full proof receipts local during exact agent replay |
| [#1695](https://github.com/wavect/semaprax/issues/1695) | Quantify addressable local replay and amortization costs |
| [#1696](https://github.com/wavect/semaprax/issues/1696) | Cut first-use token cost with a tested agent transport reference |
| [#1697](https://github.com/wavect/semaprax/issues/1697) | Keep exact source custody when the normal V24 page fills |
