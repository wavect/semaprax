# When the answer still breaks the original promise

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-FIFTH-REVIEW.md) · [Run the audit](../scripts/verification_audit/BOUNDARY-DELTA.md)

An edit to one postcondition turned a failing function green while it
continued to return the wrong number. The previous comparison correctly
detected changes to the input domain but treated a failure followed by
any return as a repair. Checking the answer against the original promise
exposed the mistake. Comparing alternative answers also found a weaker
contract when **every observed return stayed the same**.

## What Rattle checks

[Rattle main](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained on its initial release. The latest search returned 269 open
issues and 214 open PRs. This review read the contract guide and prover
sources, followed a field report and examined nine proposed patches.
Open PRs below describe proposals. The reported upstream experiments
were not rerun here.

The [guide](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md#L50-L100)
makes the proof obligations precise. Rattle clauses are mathematical AnTT
propositions. Callers establish preconditions. A postcondition is conditional
on returning, while termination and absence of panics have separate rules.
For mutable references, a specification can relate the old and new values.

Two implementation details help separate different questions about assurance.

- The prover's [coverage check](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/prover/src/contracts.rt#L522-L547)
  looks up the identities of library functions and traits in the available
  summaries. A missing summary has a direct diagnostic. A present summary
  can still leave an important behavioral choice open.
- [The handling of omitted ghost members](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/prover/src/contracts/owed.rt#L4-L8)
  separates specifications from untrusted proof material and limits where
  the latter can be used. An analogous review question is which inputs
  determine the expected answer when an agent changes both code and tests.

In [issue #369](https://github.com/anthropics/rattle/issues/369) an author
reports that changing a rejection reason broke a proof, while damaging a
rollback snapshot and skipping a reset both survived. The missing condition
was about what had to be saved and restored. A size bound could hold for
either snapshot. A reviewer should exercise the round trip, check a fresh
state and consider a call that ought to succeed as well as a forbidden one.
The scalar experiment below models a missing constraint on the result.
It does not reproduce that state machine.

## Reproduce the false repair

At [the previous revision](https://github.com/wavect/semaprax/tree/8168efb0efa04615a9bdade51b16f28aa53fd35f)
the [wide.edge fixture](../benchmarks/cross-language-v1/intent/wide.spx)
returned 101 instead of 100 at (100, 100). Changing `ensures result == x`
to `ensures result >= x` yielded `repaired` with 15 unchanged returns.
The new [original contract check](https://github.com/wavect/semaprax/issues/2468)
reports `original_violation` with the original clause ID and index 0.
Returning `x` in the body instead still passes strict review.

Try the following from the repository root with a trusted compiler and a
fresh private scratch directory. The final command should exit 1.

```sh
old="$PWD/benchmarks/cross-language-v1/intent/wide.spx"
sed 's/result == x/result >= x/' "$old" > "$SCRATCH/weak.spx"
python3 -I -B scripts/verification_audit/boundary_delta.py --compiler "$SPX" \
  --scratch "$SCRATCH" --before "$old" --after "$SCRATCH/weak.spx" \
  --function wide.edge --max-cases 16 --strict --max-bytes 2048
```

The interpreter supplies each concrete call. A bounded evaluator binds
the candidate's typed return to the original graph's result and visits
the postconditions in declaration order. It retains checked arithmetic,
short-circuiting and nested contract checks. A trap cannot count as a
false predicate. If the original invocation failed before reaching its
body, the entry guards themselves need review. A failed or unsupported
assessment yields `unverified_repair`.

## Compare what the contracts allow

[OPT #2469](https://github.com/wavect/semaprax/issues/2469) adds
`--challenge-results N`. With the body fixed to return `x` on both
sides of the wide example, the 16 planned calls all returned the same
values. Of 96 alternate values across these calls, 36 newly satisfied
the candidate contract. The other 60 failed both. The combined decision
was `weakened`.

For an independent check, the [measurement script](../benchmarks/cross-language-v1/rattle/contract_updates.py)
reduces the domain to 0 through 3 so both the compiler's
[result mutation search](PROPERTY-MUTATIONS-V1.md) and the paired planner
cover every input. Both bodies return `x`. The two tools agreed on the
aggregate counts for each side.

| Contract | Alternatives tried | Rejected | Permitted |
| --- | ---: | ---: | ---: |
| `result == x` | 22 | 22 | 0 |
| `result >= x` | 22 | 14 | 8 |

[OPT #2470](https://github.com/wavect/semaprax/issues/2470) schedules
one alternative per eligible input per round. With a budget of four, all
four inputs receive one comparison and 18 alternatives remain untried.
The result stays incomplete in the absence of a decisive regression.
Only calls returning on both sides enter this pool. A masked failure or
a lost input remains visible in the ordinary comparison.

| Response on the four-input fixture | Bytes including LF | Pinned o200k_base tokens |
| --- | ---: | ---: |
| Full receipt | 13,275 | 4,819 |
| Brief under 3,072 bytes | 2,548 | 763 |

The brief included all eight new permissions and used 84.2% fewer tokens.
It retains each argument, typed alternative and rejecting clause. Exact
digests affect token counts. Replay still regenerates the full report.

```sh
python3 -I -B benchmarks/cross-language-v1/rattle/contract_updates.py \
  --compiler "$SPX" --scratch "$SCRATCH"
```

## Apply the same scrutiny to benchmark evidence

| Upstream observation | SEMAPRAX change |
| --- | --- |
| [#299](https://github.com/anthropics/rattle/pull/299) describes a disappearing final test and [#302](https://github.com/anthropics/rattle/pull/302) short corpus slices. | [#2471](https://github.com/wavect/semaprax/issues/2471) fixes the required steps and task definitions independently of the chosen manifest. The old subset test admitted an empty acceptance list. Arguments are checked before running a reference loop. |
| [#327](https://github.com/anthropics/rattle/pull/327) expands a cache inventory. | [#2472](https://github.com/wavect/semaprax/issues/2472) checks both cache path claims, exact command and arm inventories, hardware counts and hidden-case denominators. A root directory or double-slash alias cannot establish separate caches. |
| [#306](https://github.com/anthropics/rattle/pull/306) finds silent truncation and [#175](https://github.com/anthropics/rattle/pull/175) addresses malformed scalar payloads. | [#2473](https://github.com/wavect/semaprax/issues/2473) reads one byte past the 4 MiB limit to detect excess data. The shared reader refuses nonfinite numbers, invalid UTF-8 scalar escapes, excessive depth and overlong integers. |
| [#96](https://github.com/anthropics/rattle/pull/96) rejects repeated inline attributes and [#139](https://github.com/anthropics/rattle/pull/139) checks CLI digits. | [#2474](https://github.com/wavect/semaprax/issues/2474) rejects duplicate paired audit options and noncanonical limits before compiler activity. |
| [#297](https://github.com/anthropics/rattle/pull/297) describes matching artifacts after two failed checks. | [#2475](https://github.com/wavect/semaprax/issues/2475) requires the canonical qualification report and freshly replayed raw evidence before admitting a comparative claim. The previous positive test supplied only a Boolean and a digest string. |
| [#305](https://github.com/anthropics/rattle/pull/305) shows how a missing repetition distorts a summary. | [#2476](https://github.com/wavect/semaprax/issues/2476) checks distinct trial IDs, exact pair and attempt positions, timing status and nested receipt shapes before counting usage. |

The [offline comparison guide](../benchmarks/cross-language-v1/rattle/README.md#paired-qualification-replay)
documents the inputs. Frozen qualification and recount fixtures reproduced
byte for byte. Synthetic receipts remain ineligible for a comparative claim.
Consistency checks cannot authenticate a worker or establish physical cache
isolation. No real paired provider trial was run.

## Scope of verification

The focused run covered 21 tests of graph predicates, challenges and paired
review, plus 98 tests of benchmark accounting, evidence and service readers.
The compiler checks used a local debug build. Integer alternatives are a
finite sample even on a complete input domain. A shared surviving answer
can expose a weakness in both contracts. The audit cannot infer intended
behavior, establish a universal implication between specifications or
prove production machine-code correctness. These results do not rank
SEMAPRAX and Rattle on execution speed.
