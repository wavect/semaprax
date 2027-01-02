# Review one function and its transitive dependencies

[Reuse a proved baseline](SESSION.md) for a stream of edit packets or
[trace proposed effects](FRONTIER.md) back through checked callers.
The [VS Code command](../../editors/vscode/README.md#preview-an-unsaved-proof-change)
defaults to a fresh run and supports an opt-in private worker. See [incremental checks](INCREMENTAL.md) for the cache rules and [strength review](STRENGTH_PREVIEW.md) for checking ambiguous results even on a compatible edit.

[Compare behavior under fixed contracts](BEHAVIOR_BATCH.md),
[measure pairwise test coverage](PAIR_TRIALS.md) or
[execute a full finite boundary grid](PAIR_CAMPAIGN.md).
You can also [attribute a mutation failure for concrete arguments](MUTATION_ARGS.md)
and [review up to 64 classified input leaves](LINKED-WIDE.md).

[Select distinguishing tests for proposed mutations](MUTANT_SUITE.md),
[choose integer test values](PALETTE_TRIALS.md) or
[inspect compact target states and gaps](TRIAL_MAP.md).
The [Vera comparison](../../docs/VERA-GENERATION-REVIEW.md) records measured coverage and cost.

[Start a resident compiler](BATCH.md#run-one-compiler-from-baseline-through-replay-of-a-witness) for seven-edit previews. The [local study](../../docs/VERA-RESIDENT-REVIEW.md) includes setup and replay costs.

[Compare candidate batches](BATCH.md) and [enumerate competing conflicts](CONFLICT_SETS.md).

[Explain contradictory premises](CONTRADICTION.md), [check a suggested
repair](REPAIR_CHECK.md) or [compare module structure](MODULE_SHAPE.md).

[Find a behavioral difference](BEHAVIOR_PREVIEW.md) between two proved
bodies or [check arithmetic refinement](REFINEMENT.md) for answers a
changed contract permits even if neither body returns them.
[Audit one contract](REFINEMENT.md#find-two-answers-in-one-source) without
a baseline and replay a private second implementation.
The [agent reference](AGENT_TRANSPORT.md) shows how to send
[separated edits](MULTI_EDIT.md) and [verify local receipts](LOCAL_REPLAY.md).

[Preview an edit](PREVIEW.md) to find lost or recovered proofs and changes
to the declared contract. [Exercise checked inputs](TRIALS.md) in the
interpreter. [Compare filesystem call edges](TOPOLOGY.md) when reachable
permissions stay the same but a call route changes.

[Check unspecialized generic contracts](TEMPLATES.md) using equality partitions.
[Validate linked countdown programs](../../proofs/darwin-countdown/README.md)
against the native depth limit on Darwin arm64.

[Verify a module with Z3](VERIFY-CONTRACTS.md) to select direct expansion
or induction automatically. This route also checks local Copy variants,
acyclic calls and bounded self-recursion with Copy variant parameters and
results, guarded matches and signed division and remainder.
Use [variant induction](VERIFY-CONTRACTS.md#induction-over-variant-payloads)
to check descent and mutual recursion without expanding the whole call tree.

[Check an owned String variant match](OWNED-VARIANTS.md) on every
Boolean input tuple and replay each result with the internal interpreter.

[Check recursion by induction](INDUCTION.md) for a local scalar module.
Inspect failing measures separately from replayed program errors.

[Check scalar calls and concrete generic instances](CALL_PROOF.md) to
find a broken call boundary, replay the selected failure or isolate
contradictory requirements across a module.

[Prove scalar bodies](BODY_PROOF.md) over the signed 64-bit and Boolean
domains with an optional trusted Z3 installation. Supply a baseline to check
both the implementation and contract preservation. Reproduce failures
through the interpreter and inspect the first affected clause.

[Check integer, floating-point, text and collection contract encodings against execution](OPERATION_COVERAGE.md)
to find operations without a concrete test row and inputs where the solver
terms and the program differ.

[Review every declared contract](AGAINST.md) across two module revisions.
Inspect lost inputs, weaker guarantees, duplicate clauses and ambiguous
results. [Generate wrong-body controls](BREAK_BODY.md) for a checked scalar
function and compare interpreter outcomes on explicit samples. The
[threat model](THREAT_MODEL.md) explains what each observation establishes.

[Interface comparisons](API_DIFF.md) explain changes across two checked
revisions. [Periodic model checks](PERIODIC.md) cover a limited class of
signed predicates. [Standalone verification audits](../verification_audit/README.md)
separate check acceptance, contract inventory and actual case outcomes.

[Checked mutation trials](MUTATION.md) run explicit assertion roots
against a baseline and proposed body changes. A complete report identifies
which changes still pass every supplied assertion.

Use Python 3.11+ with a caller-selected trusted SEMAPRAX executable. From
the repository root, set `SPX` to its absolute path. Supply a persistent
function ID and a standalone module. The caller chooses all paths.

```sh
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main > review.json
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main --verify review.json
python3 -I scripts/graph_review/review.py examples/effects.spx --compiler "$SPX" --root app.main --max-bytes 512
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -v
```

`semaprax.graph-review.v1` binds the raw UTF-8 module, executable bytes,
compiler graph bytes, semantic revision and requested root. It uses a private
temporary copy under a fixed name. Only compiler-generated module graphs
v10, [v15](../../docs/WHILE-LOOPS-V1.md#graph-projection) and the bounded
[v81](../../docs/TYPED-VEC-CONSTRUCTORS-V1.md) profile below are supported.
Missing targets, unsupported schemas, malformed checked facts and source
changes detected at the end of the read fail the request. The tool assumes a
stable trusted local executable and filesystem. It does not lock the source,
authenticate authors or protect against a malicious compiler.

The graph reader accepts bounded UTF-8 bytes and rejects repeated object
keys, isolated surrogate code points, nonfinite numbers and overflow to
infinity. This also applies to ignored metadata and to graphs inside
batch replies. JSON containers are limited to 1,024 nested levels.
The host JSON parser may refuse earlier. Escaped and literal spellings
can represent the same value while retaining different graph digests.

Root review, module policy and [paired impact](IMPACT.md) share the
decoded graph and function index during one analysis. Module policy
reuses the root's checked clause and divisor rows and separately analyzes
every disconnected function. A new snapshot starts from fresh bytes.

Each reachable function appears once in breadth-first order. Sorted direct
calls break shortest-path ties. A path is a static witness in the compiler's
call inventory. Effects are declared, branches may be dead and calls are
not execution counts. An empty contract list is visible as a zero count.

- Clause occurrences retain phase, zero-based ordinal and checked expression
  ID. Literal `requires false` blocks admission. Literal true does nothing
  in either phase. Literal `ensures false` restricts successful return.
  Other expressions are unexamined, with no solver or proof implication.
- For functions with no preconditions, `divisors` asks for review of
  i64 `/` and `%` by a direct, unprojected parameter. Each site identifies
  the expression and parameter. An internal guard may already suffice.
  This search descends scalar operators, calls, if branches, blocks,
  assignments, bindings and loops. Other shapes are opaque. An existing
  precondition suppresses this question even if unrelated to division.
  An empty result never certifies arithmetic safety.

`--max-bytes` selects `semaprax.review-brief.v1`. Each row keeps the
witness path, declared effects, contract counts and finding counts.
It omits individual expression IDs and direct edge lists. Priority order is
impossible admission, divisor question, restrictive postcondition, no-op,
unexamined and no clauses. Ties use witness length then ID. The first
non-fitting row ends the prefix. `omitted` counts whole functions excluded,
including when only the header fits. Totals cover the complete inventory.
The budget includes the final LF and must fit the header.

For either format, `--verify` with the original options compares every byte
to a fresh local computation. Packets never supply commands or parameters.
The brief binds the full report by SHA-256. A match grants no approval or
publication authority. Identical projections from different budgets match.
Recompute without a budget to inspect the full evidence.

The source limit is 1 MiB, compiler graph read limit 16 MiB, report and
handoff limit 4 MiB, function cap 4,096 and path cap 256 IDs. The trusted
compiler has a 60-second timeout. Its temporary output may occupy more
disk space before the graph read limit is enforced. A compact response
reduces transmitted bytes, not compiler work.

### Packed review

Add `--packed` to `--max-bytes` to encode the same brief as positional JSON.
The top array is `["sr1","none",digest,root,omitted,divisorSites,counts,rows]`.
The digest is the full report SHA-256 in unpadded URL-safe base64. Each row
is `[path,effects,requires,ensures,divisorSites,counts]`. Paths and effects
remain JSON arrays of strings. Both count vectors contain four integers in
the order impossible admission, restrictive postcondition, no-op and
unexamined. Use ordinary JSON string decoding. No delimiter splitting is
needed. The reference decoder in `test_review.py` checks equality with
the named JSON projection. Verification compares fresh bytes without
decoding the supplied packet. Use identical flags for a replay.

### Typed vector graphs

For `semaprax.graph.v81` the admitted base schemas are v17 and v23.
The supported examples use `vec_of<i64>` and the compiler's ordinary
capacity and push expansion. A full function row keeps all direct `calls`
and lists its builtin subset in `builtins`. Only reachable module functions
receive witness rows. The known terminal operations are Vec capacity, push,
get, set and length, plus the usize to i64 conversion. Unsupported edges
or expression shapes fail the request. The tool checks the call inventory
against the traversed body and clauses. It descends constructor statements
when looking for body divisor sites. The trusted compiler still owns type,
cleanup and constructor authentication. Scalar v10 and v15 reports keep
their existing shape.

## Contract coverage

Run from the repository root with a trusted absolute `SPX`. The following
request intentionally exits 3 because `app.main` has no contract. Its reachable
sort function has a checked length postcondition.

```sh
file=benchmarks/cross-language-v1/kodo/collections_spx/v019.spx
python3 -I -B scripts/graph_review/policy.py "$file" --compiler "$SPX" --root app.main --require ensures > coverage.json
python3 -I -B scripts/graph_review/policy.py "$file" --compiler "$SPX" --root app.main --require ensures --verify coverage.json --max-bytes 512
```

Every reachable function, including the root, must have a persistent ID.
`any` requires a precondition or postcondition. `ensures` requires at least
one postcondition. `nonliteral-ensures` requires a postcondition whose
outermost expression is not a Boolean literal. All literal findings remain
visible in full output. A tautology such as `x == x` can satisfy the last
rule. None of these syntactic policies checks truth, usefulness or safety.

Add `--before old.spx` to compile both versions independently. The current
source decides the exit. The comparison lists added and removed reachable
IDs, coverage changes, new effects and changed shortest paths, calls and
clause digests. A removed declaration can also indicate lost reachability.
Hashes cover ordered checked clauses including expression identities.
A changed digest calls for inspection and establishes no implication
between the old and new contracts.

| Exit | Result |
| --- | --- |
| 0 | All current reachable declarations meet the selected rule |
| 3 | One or more current violations, with a report |
| 1 | Refused input, unsupported graph, stale replay or insufficient display budget |
| 2 | Invalid CLI usage |

`semaprax.contract-coverage.v1` binds each snapshot, the compiler, root and
policy. The default wire is the full receipt. `--verify` accepts only an
exact full receipt, including the LF, and recomputes the original decision.
`--max-bytes` produces `semaprax.contract-coverage-brief.v1` after verification.
It includes a full receipt digest, totals, omitted count and an ID-ordered
prefix of failures as `[shortest_path, reason]`. It includes a count of newly
uncovered IDs when comparing revisions. A small budget can omit every
detail but cannot hide the violation count or turn a failure into success.
All paths and options come from the live caller. No report authorizes edits.

## Module-wide policy and change review

Add `--module` to inspect every ordinary function in the compiler's checked
single-module graph, including declarations disconnected from the chosen root:

```sh
python3 -I -B scripts/graph_review/policy.py "$file" --compiler "$SPX" --root app.main --require ensures --module
```

The `semaprax.module-contract-coverage.v1` receipt gives `total`, `reachable`,
`covered`, `complete` and `unsupported_kinds`. Each function has a persistent
identity and a row. A disconnected function has `reachable: false` and a null
`path`; no path is invented. `components` gives deterministic strongly
connected components of the checked call graph; each row identifies its
component and whether it is cyclic. These are graph facts, not claims about
runtime execution. Module-wide policy requires persistent IDs and refuses an
unresolved call. Function templates and instances are counted in
`unsupported_kinds` and make `complete` false: `total` and `covered` describe
only the inspected ordinary functions. If there are no violations but the graph
is incomplete the exit is 4; violations still exit 3. Other exit codes and
fresh full-receipt replay are as above. The compact view retains the incomplete
flag and counts and identifies failures by `[id, path_or_null, reason]`.

With `--before`, the diff includes disconnected functions, body digests,
component membership, cycles and reachability changes. `literal_body` marks
only a checked, statement-free block whose tail is an i64 or Boolean literal;
other shapes are `unexamined`. This is a syntactic observation, not a finding of
intent, a placeholder, or an error. Ordered body and clause hashes bind exact
checked representations; a change is not a proof of behavioral change or
contract strength. The entry points assume the supplied bytes are freshly
produced by the trusted compiler: hashes provide consistency, not compiler
authentication. No report grants authority or establishes program correctness.

## From a source edit to affected assertions

[Compare two checked revisions](IMPACT.md) and supply a list of persistent
root IDs. The full report records why each root was selected and a bounded
summary can refer to it. To execute selected assertions, explicitly request
the separate checked-interpreter command with the live inputs and full report.

## Focused follow-up checks

- [Review individual fields and variant cases](STRUCTURED-REVIEW.md)
  through updates and guarded matches. Require a visited sink when needed.
- [Review imported scalar calls and callbacks](LINKED-REVIEW.md) with
  named argument or return boundaries and replayable batch decisions.
- [Trace filesystem data and control dependencies](FS-FLOW.md), compare two
  revisions or refuse a modeled flow with a complete site inventory.
- [Review filesystem egress](FS-EGRESS.md) with explicit exceptions,
  repeated helper calls and independent detection of policy widening.

- [Trace filesystem sites and compare explicit policies](CAPABILITY-PATHS.md)
  to distinguish a newly reachable operation from a policy-only change.
- [Compare positional scalar contracts](CONTRACT_ORDER.md) for lost inputs,
  weaker guarantees and contradictions.
- [Find a paired behavioral witness](paired/README.md) and review a proposed
  assertion for a surviving change.
- [Inspect static host operation bounds](../graph_effects/README.md) for a
  caller-selected function and explicit limits.

[Bounded multi-variable comparison](SMT.md) checks an explicit signed
integer domain with a caller-selected local Z3 and replays inputs removed
by a new precondition against both module versions.

[Coordinate a review](COORDINATE.md) with separate before/after and
interface/impact tasks, or execute the same checks in one serial invocation.
