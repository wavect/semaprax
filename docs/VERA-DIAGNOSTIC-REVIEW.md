# Vera IX · Which premise broke the proof?

Status: Comparative review.

Audience: verification and contract tooling contributors.

On a small identity function, Vera correctly detected that no input could
meet all three requirements. Its diagnostic highlighted the one requirement
that could be deleted without fixing the contradiction. The new SEMAPRAX
[explanation](../scripts/graph_review/CONTRADICTION.md) identifies both
conflicting requirements and supplies an input for each possible deletion.

This comparison follows the [behavior study](VERA-BEHAVIOR-REVIEW.md).
The upstream review covered [Vera at 8002da3](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae),
100 open issue titles and eight open pull request titles. The experiments
used the released [0.2.11 package](https://github.com/aallan/vera/releases/tag/v0.2.11).
Open proposals below are design inputs. The measured behavior belongs to
the release. [Reproduction steps and tool pins](../benchmarks/cross-language-v1/vera/README.md#diagnostic-and-module-trials)
cover all four local captures.

## A diagnostic location can mislead a repair agent

[Vera #1471](https://github.com/aallan/vera/issues/1471) describes a top-level
assumption receiving blame. The released
[site selector](https://github.com/aallan/vera/blob/v0.2.11/vera/verifier.py#L6251-L6273)
prefers the first assumption, falling back to an early nontrivial requirement.
We tested the second path with no assumptions. The ordered comparisons use
small integer constants common to both languages. The two integer types
have different semantics in general.

| Requirements in order | Vera | SEMAPRAX, zero-based indices |
| --- | --- | --- |
| `x != 42`, `x > 5`, `x < 3` | E538 on `x != 42` | 1 and 2 |
| `x > 5`, `x < 3`, `x != 42` | E538 on `x > 5` | 0 and 1 |
| `x != 42`, `x > 5`, `x < 10` | accepted | satisfiable |

For either contradiction, dropping `x > 5` admits 2. Dropping `x < 3`
admits 6. Both inputs also satisfy `x != 42`. The
[trial](../benchmarks/cross-language-v1/vera/premise_trial.py) checked
the returned locations against the source lines and evaluated each model
independently. See the [capture](../benchmarks/cross-language-v1/vera/diagnostic-premise.json).

The existing call proof already reduces expanded premises. For the scalar
body profile, the new tool checks that any retained expression remains safe
under its earlier requirements. Dropping a guard that makes a later division
unsafe stops the explanation. A separate pass checks the surviving
contradiction and every single deletion again. Eight requirements is the
limit. There can be several subset-minimal explanations of different sizes.
An unknown result gives the agent no proposed core. A compact response can
point back to the full proof, which is replayed against live inputs.

## Check the edit and the next diagnostic

[Vera #1992](https://github.com/aallan/vera/issues/1992) proposes testing
whether fixes actually clear errors. [Vera #1916](https://github.com/aallan/vera/issues/1916)
illustrates the extra burden of preserving imports, bindings and qualified
calls during a rename. We took two steps for standalone buffers.

1. The [live census](../benchmarks/cross-language-v1/vera/diagnostic-repair.json)
   checks six examples, one per admitted suggestion code. It pins the
   original diagnostic span and expected edit, rebuilds candidate bytes
   independently, compares compiler preview and checks candidate validity.
   The cases cover hash comments, an extra equals sign, an explicit integer
   suffix, two narrower integer contexts and string concatenation.
2. The [repair checker](../scripts/graph_review/REPAIR_CHECK.md) accepts an
   agent's proposed buffer. In a negative control, fixing a comment cleared
   `SPX-P001` and exposed a return type error. An agent requiring that code
   to clear receives `invalid`. A missing original error yields `absent`.
   Only an original error followed by a valid candidate yields `cleared`.

Tests also cover two occurrences after multibyte comments, a diagnostic
splitting a UTF-8 character, duplicate JSON fields, inconsistent status,
unsupported lookalikes, size limits and stale evidence. Reports grant no
source-writing authority. Code sets collapse repeated occurrences, so use
the full diagnostics to locate them. A valid candidate may change behavior.
This evidence covers neither project-wide renaming nor arbitrary compiler
fix prose.

## Ask for structure when structure matters

[Vera #698](https://github.com/aallan/vera/issues/698) and
[#523](https://github.com/aallan/vera/issues/523) credit
[Aver](https://github.com/jasisz/aver) for function classification and compact
agent context. Our [module summary](../scripts/graph_review/MODULE_SHAPE.md)
counts observable facts. A disconnected recursive helper stays visible even
when a root-only walk would miss it. Equal histograms can hide two functions
exchanging effects, so a comparison retains stable IDs and both observations.
Body changes that preserve those facts still require a source or proof review.

| Five programs combined | UTF-8 bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Source | 1,156 | 433 | 433 |
| Checked graphs | 100,538 | 27,360 | 28,091 |
| Full summaries with provenance | 8,132 | 3,260 | 3,300 |
| Brief summaries, 768 bytes per file | 3,643 | 1,134 | 1,144 |

The [five captures](../benchmarks/cross-language-v1/vera/diagnostic-shape.json)
cover direct and repeated calls, self and mutual recursion, and a disconnected
component. A separate bounded transitive closure checked reachability and
recursion against the graph. Every histogram fit. Ten of eleven function
rows fit, with one omission reported for mutual recursion. The brief form
saved 95.9% of cl100k graph tokens. Reading the tiny sources cost less than
either summary. Choose the summary for checked relationships and counts.
These are within-SEMAPRAX token comparisons. No Vera implementation of the
proposed output was measured.

## Seven edits in one process

Vera's [LSP scheduling work](https://github.com/aallan/vera/pull/2057) and
[library parsing change](https://github.com/aallan/vera/pull/2066) address
editor responsiveness at different layers. We instrumented the local
SEMAPRAX session before deciding which repeated work could safely be shared.
The [capture](../benchmarks/cross-language-v1/vera/diagnostic-session.json)
compares [62320f3ee](https://github.com/wavect/semaprax/commit/62320f3eebadf5b9cf11b2a0ea83284a67cc5213)
with the new scripts using the same compiler binary. The sequence includes
unchanged text, spacing, a broken body, a weakened guarantee, restoration
and two repeated edits.

| Work across seven previews, excluding initialization | Prior | Current |
| --- | ---: | ---: |
| Body tool inventories | 28 | 14 |
| Reads measured inside those inventories | 756 | 378 |
| Sum of file sizes at those reads | 972,638,884 | 486,332,042 |
| Deep copies of retained baseline / proof cache | 7 / 7 | 0 / 0 |
| Isolated cache clones | 0 | 7 |
| Compiler hashes / checked graphs | 15 / 8 | 15 / 8 |
| Function proofs / query attempts / solver calls | 2 / 10 / 6 | 2 / 10 / 6 |
| Row comparisons / replays | 11 / 1 | 11 / 1 |
| First timed sequence | 4.287 s | 4.048 s |
| Second timed sequence | 4.305 s | 4.057 s |

Each request still checks tools before and after the operation. Only the
inner proof step reuses that request's inventory. Endpoint checks cannot
detect transient changes restored before the second check. Pending caches
share immutable serialized bytes and isolate order and counters. A refused
edit cannot publish staged changes. The internal baseline is read directly
and the public accessor still returns an independent copy. Tests cover drift
during comparison and attempted mutation through the public copy.

The size sums describe instrumented file accesses. Operating-system caching
can reduce physical reads. Timing runs used no counter wrappers. Each output
matched its fresh cold result exactly. The cross-revision comparison excluded
only the four changed tool hashes in tool fields. Initialization took
0.571–0.582 s previously and 0.542–0.543 s now. The observed mean reduction
for the edits was 5.7% in two runs on one host.

Vera initialized in 0.199 s and took **0.309 s** across the seven speculative
edits in one reference run. That remains a substantial latency advantage.
Vera checks candidate obligations. SEMAPRAX also compares the revision
against a saved baseline, checks tool identities and rejects the weakened
guarantee. The extra work makes these different services. This experiment
cannot attribute the timing gap to one check. It measures local verification
and supplies no proof of production machine-code correctness.

## Branch work

| OPT issue | Deliverable |
| --- | --- |
| [#1698](https://github.com/wavect/semaprax/issues/1698) | Identify the actual contradictory scalar preconditions |
| [#1699](https://github.com/wavect/semaprax/issues/1699) | Prove ordered safety and necessity for every reported contradictory clause |
| [#1700](https://github.com/wavect/semaprax/issues/1700) | Bind contradiction explanations to live proof replay and a compact report |
| [#1701](https://github.com/wavect/semaprax/issues/1701) | Remove redundant proof tool inventory reads inside incremental sessions |
| [#1702](https://github.com/wavect/semaprax/issues/1702) | Reduce allocation when staging incremental proof cache updates |
| [#1703](https://github.com/wavect/semaprax/issues/1703) | Avoid deep copying the retained baseline on every edit |
| [#1704](https://github.com/wavect/semaprax/issues/1704) | Check each admitted machine repair on its own live reproduction |
| [#1705](https://github.com/wavect/semaprax/issues/1705) | Evaluate agent-proposed repairs against original and candidate diagnostics |
| [#1706](https://github.com/wavect/semaprax/issues/1706) | Summarize checked function structure across the entire module |
| [#1707](https://github.com/wavect/semaprax/issues/1707) | Diff module structure by stable identity and retain explanations under a byte limit |
| [#1708](https://github.com/wavect/semaprax/issues/1708) | Quantify module summary savings on real recursive and call-heavy programs |
| [#1709](https://github.com/wavect/semaprax/issues/1709) | Compare premise attribution directly against the released Vera verifier |
| [#1710](https://github.com/wavect/semaprax/issues/1710) | Recount incremental work across seven edits and instrument trust checks |
| [#1711](https://github.com/wavect/semaprax/issues/1711) | Publish Vera comparison for verified repairs, explanations and structural context |
| [#1712](https://github.com/wavect/semaprax/issues/1712) | Require a reproduced error and a valid candidate for automated repair acceptance |
| [#1713](https://github.com/wavect/semaprax/issues/1713) | Test multi-edit repair evidence at UTF-8 boundaries and fail closed on invalid projections |
