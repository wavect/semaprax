# Contract review: semantic deltas and law non-vacuity (Rattle comparison, #1004)

A read-only, deterministic Python (stdlib) laboratory with two tools:

- `delta`: for one stable function ID with an unchanged signature, reports
  which concrete inputs a contract edit loses or gains and which typed results
  it newly allows or excludes.
- `laws`: tests what a frozen requirement rules out by checking it against a
  bounded bank of plausible wrong implementations and degenerate inputs.

Both read authentic `semaprax graph` output (`semaprax.graph.v10`). Neither
executes supplied code. Reports carry `"authority":"none"` and
`"approval":"not_granted"`. They never approve a specification, relax a guard
or bypass #378.

## Admitted subset

This is the direct, pure, call-free scalar subset of
[Bounded SMT Discharge v1](../../../docs/SMT-DISCHARGE-V1.md): `i64 i32 u8 usize bool`;
`+ -`; `*` with a literal operand; comparisons; lazy `&& ||`; `! -`; `if`;
immutable `let`. Non-generic records with scalar leaves are also admitted,
but only for field reads and construction. Calls, `/ %`, nonlinear `*`,
variants/`match`, mutation, loops and effects each produce one explicit
`unsupported` reason. A function is never partially translated.

## Semantics

- **Valid inputs.** An input is valid when every `requires` clause evaluates,
  in order, to `true` without a checked fault. The first clause that is not
  true decides the outcome. A *Boolean rejection* (`rejected`) is kept
  separate from a *predicate fault* (`fault`, such as overflow in
  `x + 1 > 0`).
- **SMT encoding.** Each expression is encoded as a value plus a definedness
  term. The definedness term is guarded on its path, so an operand skipped by
  short-circuit evaluation or an untaken branch cannot fault.
- **Delta queries.**
  - `inputs.lost.{rejected,fault}`: accepted before, excluded now.
  - `inputs.gained.{rejected,fault}`: the reverse direction.
  - `exclusions.{now_fault,no_longer_fault}`: inputs excluded on both sides
    whose exclusion changed between a Boolean rejection and a fault.
  - `results.{newly_allowed,lost}.{rejected,fault}`: over the common domain,
    a typed result one postcondition accepts and the other excludes.
  - `domain.{old,new,common}`: each domain is reported as `nonempty`,
    `empty` or `unestablished`.
- **Replay.** Before any `sat` model is reported, it is replayed by
  `checked_eval.py`, an independent checked evaluator (left-to-right, lazy,
  trapping). A result witness is labeled `specification_witness`, because
  neither implementation need ever produce it.
- **Outcomes stay distinct:**
  - `witness`: a difference is disproved-equivalent
  - `established_none`: `unsat`
  - `vacuous`: the gating domain is empty
  - `unknown`
  - `timeout`
  - `unsupported`
  - `replay_mismatch`
  - `solver_failure`
  - `not_provisioned`
  - `unestablished_domain`

  The overall status is one of `different`, `equivalent_established`,
  `vacuous`, `inconclusive`, `unsupported` or `inconsistent`.
  `inconsistent` means a finite enumeration contradicted an `unsat`.
- **Redaction.** Values are redacted by default. Pass `--reveal-values` to
  include them.
- **Reviewer explanation.** The report lists changed clause slots with their
  rendered checked expressions, links in the form `<source>#requires.0`, and
  the fault expression IDs.
- **Structural report.** The structural per-slot projection digests are
  retained.
- **Law assessment.** Mutants are type-preserving rewrites of the checked
  body, held only in memory: `noop`, `constant_success`, `drop_operand`,
  `swap_operands`, `commute`, `wrong_boundary`, `omit_then`/`omit_else` and
  `identity_swap`. The bank holds at most 64. Invalid mutants (type error,
  identical to the original, no parameter of the result type) are rejected
  before scoring.
  - **Mutant statuses:**
    - `killed`: lists each protected clause, or `checked_operation_failure`
    - `surviving_with_difference`: with a distinguishing example
    - `equivalent_within_enumerated_domain`
    - `equivalent_within_approved_domain_smt`
    - `invalid`
    - `inconclusive`: empty domain, timeout or unknown
    - `unsupported`
  - **Independent scenarios** are reported separately from the protected
    clauses. An `expected_result` scenario lists which mutants it rejects.
    For an `undesirable_result` or an `excluded_input` scenario, the report
    says whether the specification allows it.
  - **Branch reachability** is reported over the enumerated approved domain.
  - `missing_distinctions` lists the review questions, highest value first,
    and links to #1011.

## Binding and replay

Each `.spx` source is read once and its bytes are hashed. A copy is then
compiled in a private temporary directory, so the graph always belongs to the
hashed bytes. The report binds:

- source and graph digests, the graph revision, the function ID and the policy;
- the requirement digest (`laws` only);
- the analyzer file digest, compiler binary digest, and Z3 path, digest and
  version.

`verify-delta` and `verify-laws` first compare the current input digests
(exit 3, `source_drift`). They then recompute from the explicitly supplied
inputs and compare every byte (exit 4, `report_mismatch`). Facts inside a
submitted report are never trusted.

## Commands

```sh
CR=benchmarks/cross-language-v1/contract_review
python3 $CR/review.py delta --function review.ge_to_gt \
  --old-source $CR/fixtures/delta_old.spx --new-source $CR/fixtures/delta_new.spx \
  --semaprax "$PWD/target/debug/semaprax" --z3 /absolute/path/to/z3 \
  --finite-bound 3 --output /tmp/delta.json
python3 $CR/review.py verify-delta --report /tmp/delta.json [same inputs as above, without --output]
python3 $CR/review.py laws --source examples/law-packs/money-state.spx \
  --requirement $CR/fixtures/transfer_exact.json --semaprax "$PWD/target/debug/semaprax"
```

`--old-graph/--new-graph/--graph` accept a pre-rendered graph. That binds only
the graph bytes (`"binding":"graph_only"`).

## Tests

```sh
# Offline: authentic snapshot + labeled JSON mutants; no compiler or solver.
python3 -m unittest discover -s benchmarks/cross-language-v1/contract_review -p 'test_*.py' -v

# Full: real compiler and Z3 (both absolute paths; otherwise those classes skip).
cargo build --locked -p semaprax
SEMAPRAX_BIN="$PWD/target/debug/semaprax" SEMAPRAX_SMT_Z3_PATH=/absolute/path/to/z3 \
  python3 -m unittest discover -s benchmarks/cross-language-v1/contract_review -p 'test_*.py' -v
```

**Fixtures:**

- `delta_old.spx` and `delta_new.spx` cover these cases:
  - `x >= 0` changed to `x > 0` loses the input 0
  - an exact result weakened to a range
  - an equivalent reordering of total clauses
  - contradictory preconditions
  - disjoint domains
  - overflow inside a predicate
  - a skipped failing operand (lazy) versus an eager faulting operand
- `conservation_only.spx` is a hypothetical specification edit of the
  money/state `law07.transfer`. It keeps only the conservation clause.
- The `transfer_*.json` and `attempt_*.json` files are frozen requirements.
  They cover an empty domain and an unreachable success branch.

## Project candidate cross-check

Run the ignored test with both executables explicitly provisioned.

```sh
SEMAPRAX_OPT_PYTHON="$(command -v python3)" SEMAPRAX_SMT_Z3_PATH="$(command -v z3)" \
  cargo test --locked -p semaprax --test project_candidate semantic_delta_lost_input -- --ignored
```

The existing Project candidate harness checks the redacted solver witness and
enumeration counts against concrete interpreter outcomes from both sources at
every integer in [-3, 3]. The structural candidate report remains available
unchanged. The semantic report is a separate read-only consumer.

## Limits

- The mutation bank rewrites typed expressions in memory. Re-admission in
  disposable Projects and integration with Requirement Traceability v1 remain open.
- **Dependencies are trivial.** Dependency and protected-dependency lists are
  empty by construction, because the admitted subset is call-free.
- **Source links point to slots.** Source links name clause slots
  (`file#requires.0`), not byte spans; the graph carries no spans. Clause text
  is rendered from the checked graph, not taken from source.
- **Weak process bounds.** Z3 output is capped after capture (not streamed).
  There are no memory or process-tree limits, only `-T` and a wall clock.
- **Timeout control is a test double.** The deterministic timeout control
  injects a runner that raises the timeout; it is not a real slow solver.
- **Reachability is enumeration-only.** Branch reachability is computed only
  over an enumerated domain (the cap is 200,000 inputs). Larger domains report
  `not_enumerated`.
- **Shared loader.** Replay is independent of the SMT encoder but shares the
  graph loader.
- **Scores are not proofs.** A finite score establishes neither completeness
  nor intent.

## Current-source controls for #1012

The [Project tests](../../../tests/project/source_protocol_law/opt_bank.rs)
compile disposable sources. For money they resolve the frozen requirement
IDs, domains, scenarios and protected slots to the actual compiler
obligations. Each criterion requires current runtime guards. A no-op keeps
balances 4 and 1 while the independent debit of 3 requires 1 and 4.
Conservation alone permits it. The exact guards reject both the no-op and
swapped amounts. Reordered credit addition succeeds.

For retry the independent table fixes all 48 state/event outcomes, including
the default rejection. The static protocol obligation must first replay
against each exact candidate. The model checker and interpreter then check
the reference and four body-only changes for 240 observations. Omitting
failure, returning success on failure, using the wrong request boundary
and accepting the wrong identity each change exactly one expected cell.
Each fails with SPX-LP406. Static protocol validation alone cannot establish
these behaviors. All checks use isolated copies and compare source bytes
after evaluation.

```sh
cargo test --locked --offline -p semaprax --test project request_identity::opt_bank:: -- --test-threads=1
```

## Directional contract compatibility (#1032)

Use `caller_compat.py` from this directory. Supply the two source hashes from
your reviewed revisions, including their `sha256:` prefixes. Repeating an ID
or selecting an absent baseline declaration is an input error.

```sh
python3 caller_compat.py --semaprax "$SPX" --z3 "$SEMAPRAX_LAW_Z3" \
  --old fixtures/delta_old.spx --old-sha256 "$OLD" \
  --new fixtures/delta_new.spx --new-sha256 "$NEW" \
  --id review.ge_to_gt --id review.exact_to_range
SHOW_REVIEW=1 python3 test_caller_compat.py
```

The reviewer reads both sources, checks the pins before compilation, compiles
each copy once and rechecks the originals and both tool digests at exit.
Select one through 32 persistent functions. Selection defines the API for this
review. Other declarations, module renames and unselected additions are out of
scope. A removed declaration or changed function name, parameter name, input
mode, parameter order or scalar type is conservatively breaking. Effects and
unsupported contract translations remain unresolved.

For each selected scalar function under the existing delta semantics, test

1. Every previously admitted input still passes the new guards without faults.
2. On these inputs, every result admitted by the new exits satisfies the old
   exits without faults.

A checked counterexample suffices to classify a break. A positive result
requires nonempty input domains and overlap, no counterexample in any required
query, and a replayed input/result pair satisfying both contracts. The last
check rules out a completely empty intersection. It cannot show that every
input has a result. Bodies, termination, ABI, runtime behavior, dependency
resolution and package version choice are outside this judgment. The solver
and scalar translation remain trusted for negative searches. No model values
are returned. Use the existing single-function delta for deeper inspection.

Exit 0 means every requested relation refines. Exit 1 means at least one
break, including on a mixed surface. Exit 2 means unresolved or invalid
input. Check the per-ID statuses even on a breaking result. The
[nine-function example](caller-compat.json) found six breaks and three
refinements. Reversing the stricter guard and weaker exit examples gave two
refinements. Tests also cover contradictory inputs and exits, a missing ID,
changed signature, unsupported effects, uncertain solver and stale pins.

The focused test also adapts the example from
[Rattle discussion #90](https://github.com/anthropics/rattle/issues/90)
to nonnegative i64 inputs. Changing the upper bound from 100 to 200
while strengthening the result from at least the input to strictly above
it refines in the forward direction. The reverse order replays two breaks,
one for an excluded input and one for a newly allowed result.
