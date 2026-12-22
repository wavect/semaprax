# When both implementations return 38 and the contract permits 909

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-SIXTH-REVIEW.md) · [Run the comparison](../scripts/graph_review/REFINEMENT.md)

A narrower question exposed a blind spot in the [previous result challenges](../scripts/verification_audit/BOUNDARY-DELTA.md).
Could a future implementation return something the old contract forbids,
even if the current one behaves identically on every input? One extra
alternative in a postcondition was enough.

## What we learned from Rattle

Rattle's [contract guide](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md#L50-L100)
describes mathematical propositions over arguments and results. Its maximum
example specifies an exact answer. A weaker relation can admit several.
The author of [issue #369](https://github.com/anthropics/rattle/issues/369)
reports that mutants exposed omissions in AI-written specifications that
had already passed verification. That report motivates a separate test of
the specification. A successful body proof answers only whether the given
body satisfies the written contract.

We revisited the public release at [3237c149](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
and screened open issues and proposals. In particular, AnTT's
[witness search](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/antt/crates/antt-tactics/src/grind/witness.rs#L22-L33)
bounds the candidates in view, small numerals and search depth. A goal can
give a useful clue about which value to try. The following pull requests
were proposals at review time. These are observations about individual
tactics and tools, with no implication that the proof kernel accepts a
false proposition.

| Upstream finding | Consequence for SEMAPRAX |
| --- | --- |
| [#271](https://github.com/anthropics/rattle/issues/271) reports missed integer disjunctions. [#273](https://github.com/anthropics/rattle/issues/273) describes a limit on variable-divisor reasoning. | Keep every direction independently visible when a search is inconclusive. Use signed, checked, truncating arithmetic here. AnTT's Euclidean identities would change the question. |
| [#162](https://github.com/anthropics/rattle/issues/162) and [PR #200](https://github.com/anthropics/rattle/pull/200) concern finding a record from constraints on its fields. [#207](https://github.com/anthropics/rattle/issues/207) and [PR #217](https://github.com/anthropics/rattle/pull/217) concern a text value already visible in a goal. | Reuse a concrete answer from an adjacent question. Require the complete destination predicate to accept it before assigning credit. |
| [PR #216](https://github.com/anthropics/rattle/pull/216) proposes constant function witnesses for [#206](https://github.com/anthropics/rattle/issues/206). [PR #190](https://github.com/anthropics/rattle/pull/190) handles distinct literals for [#163](https://github.com/anthropics/rattle/issues/163). | Constructing a candidate and establishing that it differs are distinct obligations. Keep the answer independent of the body and check inequality explicitly. This review implements only scalar witnesses. |
| [PR #140](https://github.com/anthropics/rattle/pull/140) concerns configuration matching in counts. [PR #293](https://github.com/anthropics/rattle/pull/293) concerns a trailing comment that changes benchmark renaming. | Use compiler-resolved identities for comparisons. Check source and compiler hashes across benchmark lanes. Require the intended semantic outcome before counting performance. |

## A reproducible missed regression

Both revisions of `bounds.step` accept integers from 0 to 100 inclusive
and return `x + 1`. The only edit is

```diff
-    ensures result == x + 1
+    ensures result == x + 1 || (x == 37 && result == 909)
```

With the [prior tooling](https://github.com/wavect/semaprax/tree/c2dc1632e6d5623fc83c29095cbe023b53db12fa),
the selected body proved, but the order-based baseline comparison returned
`inconclusive`. The finite comparison with midpoints checked 0, 1, 50, 99
and 100. Both contracts rejected all 32 alternate answers tried there.
Even enumerating **every** possible output at those five inputs would
still miss the edit. The missing dimension was the input.

The new checker kept x and the proposed result independent. It found
(37, 909) for both `added_result` and `after_ambiguous`. The two graphs
disagreed on whether 909 satisfied the postcondition. Both interpreter
runs returned 38. The solver found no change to the actual return on any
shared input in the model. A separate witness at 0 established overlap.
Two distinct inputs required four real calls, with both reasons attached
to the one shared counterexample.

A second example exposed the cost of division. Both bodies return 1.
The original guarantee was `result == 1 || (result == 0 && 1 / result == 0)`.
The candidate permitted 1 or 0. Searching directly for a newly permitted
answer exhausted the solver budget, while searching for ambiguity found
0. Substituting that model into the original comparison established
`added_result` without raising any limit. Independent evaluation recorded
an arithmetic fault in the old guarantee at the hypothetical 0. The real
body returning 1 still short-circuited safely. A failed substitution can
never rule out a different witness.

## Local measurement

Run the [fixture](../benchmarks/cross-language-v1/rattle/refinement.py)
with the [body checker environment](../scripts/graph_review/BODY_PROOF.md#run),
`tiktoken` and the local pinned `o200k_base` cache.

```sh
"$PYTHON" -I -B benchmarks/cross-language-v1/rattle/refinement.py \
  --compiler "$SPX" --scratch "$SCRATCH"
```

The harness alternates order over three trials per lane, checks stable
full and brief bytes and verifies each full receipt in a fresh subprocess.
Medians include process startup on one Apple M3 Pro with a local debug
compiler. Replay regenerates the receipt before printing a brief within
1,536 bytes. Token counts cover the complete JSON including the newline.

| SEMAPRAX lane | Finding | Generate | Replay | Full bytes / tokens | Brief bytes / tokens |
| --- | --- | ---: | ---: | ---: | ---: |
| Finite challenges | Preserved on sampled cases | 3,835 ms | 3,833 ms | 17,604 / 6,163 | 768 / 242 |
| Scalar refinement | Newly permitted result | 1,966 ms | 1,956 ms | 9,215 / 3,735 | 1,217 / 342 |

On this pair, the full symbolic receipt used 39.4% fewer tokens than the
finite receipt. Its brief used 100 more tokens than the finite brief and
included all positive witnesses. Sending that brief instead of the full
symbolic receipt saved 90.8% of its tokens. These are local results for
one constructed regression. Neither timing measures a Rattle executable.
Finite probing remains useful for examples where the body proof is open.

## Changes and checks

- [#2477](https://github.com/wavect/semaprax/issues/2477), [#2478](https://github.com/wavect/semaprax/issues/2478) and [#2479](https://github.com/wavect/semaprax/issues/2479) implement checked arithmetic translation, bidirectional inclusion, uniqueness, overlap and return comparisons. A [finite oracle](../scripts/graph_review/test_refinement_queries.py) enumerates input and answer sets for all 16 ordered pairs of four small scenarios.
- [#2480](https://github.com/wavect/semaprax/issues/2480) and [#2481](https://github.com/wavect/semaprax/issues/2481) replay real calls and hypothetical answers separately. [CLI controls](../scripts/graph_review/test_refinement.py) include disjoint domains, empty premises, signature drift, changed returns under equal contracts and stale receipts.
- [#2482](https://github.com/wavect/semaprax/issues/2482) pins the example and measurements. [#2483](https://github.com/wavect/semaprax/issues/2483) adds bounded recovery and negative controls for unrelated and inconclusive witnesses.

The comparison covers one pure, call-free scalar declaration. It trusts
the local translation and Z3 for absence claims. Real calls check positive
examples. They cannot certify the translation for every input or establish
production machine-code correctness. A shared omission in both contracts
still needs an independent reference, mutation test or human review.
