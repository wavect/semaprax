# Two verified bodies for one byte-count contract

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-SEVENTH-REVIEW.md) · [Run the audit](../scripts/graph_review/REFINEMENT.md#find-two-answers-in-one-source)

For the words 0 and 256, one low byte matches. A contract can say that
the claimed number of bytes match and still accept a count of zero.
We reproduced that distinction with two independently compiled SEMAPRAX
bodies that return **1 and 0** at this input. Both passed the same scalar
contract checks. Adding one clause ruled out the alternative for every
admitted input in the model.

## What changed since the previous review

Rattle's [main revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained unchanged. The new lead came from [issue #1505](https://github.com/anthropics/rattle/issues/1505).
The [implementation](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/zlib/bytes/src/lib.rt#L86-L94)
counts trailing zero bits in the XOR of unequal 64-bit words and divides
by eight. Its two guarantees bound the result below eight and require
equality of the claimed low-byte prefix. The empty prefix always meets
that test. A function returning zero everywhere would satisfy these
clauses. A caller needing *some* matching prefix can use the contract as
written. A caller needing the *longest* prefix needs another fact.
This is a specification choice, with no evidence of an incorrect result
from Rattle's implementation.

The [discussion](https://github.com/anthropics/rattle/issues/1505#issuecomment-7904916009)
and the independent [Couplet checker](https://github.com/notrabbits/rattle-couplet/tree/60f19b833b28957a9724f2b2eb73b47fa087fc2d)
suggest a useful review standard. Couplet reads generated contracts,
tries to prove uniqueness, checks candidate witnesses with AnTT and
can build two bodies. Its [decision procedure](https://github.com/notrabbits/rattle-couplet/blob/60f19b833b28957a9724f2b2eb73b47fa087fc2d/README.md#how-it-decides)
separates candidate discovery from proof. The corresponding SEMAPRAX
implementation uses a fresh checked graph and a trusted bit-vector solver
with independent execution checks. AnTT-checked lemmas remain a different
assurance mechanism.

| Other upstream evidence | SEMAPRAX decision |
| --- | --- |
| [#90](https://github.com/anthropics/rattle/issues/90) asks when a stronger release preserves client guarantees. [#369](https://github.com/anthropics/rattle/issues/369) reports weak contracts surviving successful builds. | Keep old-to-new inclusion separate from single-source uniqueness. Two equally weak releases can pass the former. An intentionally strengthened guarantee can pass both. |
| [#262](https://github.com/anthropics/rattle/issues/262) and [documentation PR #313](https://github.com/anthropics/rattle/pull/313) describe proof obligations for guarded calls into a verified library. | Expand scalar helpers under the caller's path conditions. Evaluate arguments before entering a call and check the callee's requirements, body and guarantees. |
| [#1471](https://github.com/anthropics/rattle/issues/1471) reports a misleading message when a transitive contract input is missing. | Resolve every call against the checked module inventory. Preserve shortest dependency paths and an explicit reachable cycle. A malformed inventory is a refusal. A cycle is incomplete, with the cycle recorded. |
| [#356](https://github.com/anthropics/rattle/issues/356) proposes a worked threshold example for composed rules. | Let reviewers supply their own disputed input and proposed result. A rejected example has a separate verdict. It cannot certify uniqueness across the domain. |

The issues describe user reports and the open PR is a proposal. We did
not treat them as merged changes or as benchmarks.

## How to reproduce the experiment

Use the [local solver setup](../scripts/graph_review/BODY_PROOF.md#run)
plus `tiktoken` and the cached, pinned `o200k_base` tokenizer. Use absolute
paths and a private scratch directory.

```sh
"$PYTHON" -I -B benchmarks/cross-language-v1/rattle/ambiguity.py \
  --compiler "$SPX" --scratch "$SCRATCH"
```

The [fixture](../benchmarks/cross-language-v1/rattle/ambiguity.py)
restricts signed integers to distinct values in 0 through 65,535.
There are 4,294,901,760 ordered input pairs. Equality of both bytes is
excluded by the precondition, so the count must be zero or one.
A checked helper computes the low byte with remainder by 256.
The original clauses require a count in range, and for a nonzero count
they require the low bytes to match. The repair adds the converse.

```diff
     ensures result >= 0
     ensures result < 2
     ensures result == 0 || low(a) == low(b)
+    ensures result == 1 || low(a) != low(b)
```

1. **Find a witness.** Prove the selected root on a nonempty domain.
   Then search for an admitted input and a safe permitted answer different
   from the computed answer. The solver found a zero where the body returns
   one. The benchmark checks the low bytes independently using Python.
2. **Reproduce the reported pair.** Fix the two arguments to 0 and 256
   and the proposed result to 0. Check the complete predicate again, run
   the original implementation and re-evaluate the guarantee with the
   alternative. A rejected proposal is local evidence only.
3. **Build the second implementation.** Insert a conditional returning zero
   at that exact tuple and taking the original branch elsewhere. Recompile
   privately, recheck callable identities and contracts, prove the modified
   root and rule out any other changed return. The second interpreter
   invocation actually returned zero. The receipt includes byte insertions
   and the two source hashes.
4. **Test the repair in reverse.** The strengthened version admitted a
   unique result. Comparing it with the original exposed a newly allowed
   answer while the computed return stayed equal throughout the shared
   domain. This verifies sensitivity to deletion of the added clause.

## Time and agent context

Three local trials per command on an Apple M3 Pro with a debug compiler.
The harness rotates the order, includes subprocess startup, checks
identical tool pins and requires stable bytes for full and brief results.
Each replay runs a fresh command, verifies the full evidence and returns
a brief with a 2,048-byte limit. All positive witnesses fit.

| Question | Generate | Replay | Full bytes / tokens | Brief bytes / tokens |
| --- | ---: | ---: | ---: | ---: |
| Does any second answer exist? | 945 ms | 943 ms | 7,268 / 3,088 | 541 / 170 |
| Can a second body return zero at (0, 256)? | 1,539 ms | 1,530 ms | 9,925 / 3,948 | 635 / 216 |
| Does deleting the clause weaken the contract? | 2,487 ms | 2,487 ms | 13,466 / 5,112 | 1,585 / 451 |

A reviewer starting without a baseline can get an answer in 170 tokens,
94.5% fewer than the full single-source receipt. The brief binds the full
evidence by digest. Keep the full receipt for verification. The paired
command asks eight questions across two revisions. These unequal tasks
are useful for choosing a review path. The measurements provide no timing
comparison with Rattle or Couplet.

## Implementation and limits

- [#2484](https://github.com/wavect/semaprax/issues/2484), [#2485](https://github.com/wavect/semaprax/issues/2485), [#2486](https://github.com/wavect/semaprax/issues/2486) and [#2487](https://github.com/wavect/semaprax/issues/2487) add symbolic call expansion, nested replay, dependency paths and paired comparisons. The [previous version](https://github.com/wavect/semaprax/tree/bbd120f40c2f51279218e149985ba848c925d46c) refused a v34 graph when the step example called a generic identity helper. The [regression](../scripts/graph_review/test_refinement_live_calls.py) now detects the extra permission at (37, 909) through two call edges. Separate tests expose a helper-only return change and replay a failing nested requirement.
- [#2488](https://github.com/wavect/semaprax/issues/2488), [#2489](https://github.com/wavect/semaprax/issues/2489) and [#2491](https://github.com/wavect/semaprax/issues/2491) implement the single-source search, typed proposal and private variant. [Negative controls](../scripts/graph_review/test_ambiguity.py) include a hypothetical answer that triggers division by zero inside a helper, stale proof bytes, an excluded input and a reachable cycle.
- [#2490](https://github.com/wavect/semaprax/issues/2490) records the executable experiment. The two-byte model captures the maximality question. It does not check the upstream eight-byte routine, unsigned machine instructions or production code generation.

The proof scope is one ordinary pure Boolean or signed 64-bit scalar root
with acyclic direct calls and concrete scalar specializations. Verification
uses bounded solver calls, trusts the checked lowering and excludes general
recursion. The optional source transformation requires a recognized
[multiline layout](../scripts/graph_review/REFINEMENT.md#demonstrate-the-alternative).
The review commands do not change compiler acceptance or authorize an edit.
