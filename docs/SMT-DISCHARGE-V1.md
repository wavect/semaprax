# Bounded SMT Discharge v1

Status: versioned bounded reference; the completion matrix owns product status.

Audience: agent and tool authors, plus compiler contributors working on
contract verification, the Assurance Manifest v1 obligation join (#129,
#183), and the later model-checking (#185) and proof-kernel (#186) backends.

Bounded SMT Discharge v1 (`src/assurance_manifest/smt_discharge/`) is the first
static proof backend for a small, closed, pure contract subset: integer/boolean
arithmetic without division, comparisons, `and`/`or`/`not`, `if`, and immutable
`let`, over
`{i64, i32, u8, usize, bool}`. It turns one function's `requires`, `ensures`,
and body into `QF_LIA` SMT-LIB2, uses an explicitly provisioned solver with
time and output bounds, and independently replays any `sat` model against
checked arithmetic. The result is proved, a validated counterexample, or a
distinct non-result. This is proof data, not authority to run a target or
tests, write source, or remove a runtime guard.

For checked graphs with calls, recursion, signed division and remainder
or local variants, use the separate [graph contract checker](../scripts/graph_review/VERIFY-CONTRACTS.md).
Those results do not enter this manifest.

## Why this exists

Issue #184 asks for a useful bounded subset to receive genuine SMT proof or
concrete counterexamples, with `unknown`/timeout/unsupported never reported
as proved, solver semantics matching SEMAPRAX's runtime numeric semantics,
reproducibility under a pinned explicit toolchain, and an explicit, tested
runtime-guard fallback. Every one of those constraints shaped a design
decision below; see "Explicitly deferred" for what a useful, honest v1
narrows away rather than ships unverified.

## Supported subset

`subset::check_declaration_supported` and `translate::translate_function`
jointly define the admitted grammar. A function is discharged wholesale or
not at all: this tranche never discharges half a function's clauses while
silently skipping the unsupported half, so a caller cannot end up trusting a
partial translation it did not ask for.

Admitted:

- Types: `i64`, `i32`, `u8`, `usize`, `bool` for every parameter, and (only
  when at least one `ensures` clause exists) the return type.
- Literals of those five types, including the `usize` truncated literal and
  the `i64`/`i32` extrema.
- `Var` referring to a parameter, an immutable `let` in scope, or (only
  inside `ensures`) `result`.
- Unary `!` (bool) and `-` (signed numeric only).
- Binary `+ -`, multiplication with at least one source integer literal,
  `== != < <= > >=`, `&& ||`.
- `if`/`else` where both branches share one sort.
- A `Block` whose statements are all immutable `let` (no `let mut`) and
  whose tail is itself supported.

Rejected, each with one closed [`subset::UnsupportedReason`] variant rather
than a generic "translation failed": closures, any kind of call (function,
method, `super`), floats, `char`/string/bytes/array literals, records,
variants, `match`, `try`, field projection, mutable locals, `assign`,
`unsafe`, `while`, `for`, and (see below) `/` and `%`.

### Explicitly deferred, not merely unimplemented

- **Nonlinear multiplication.** `a * b` for two computed operands is outside
  `QF_LIA`. A different solver theory requires explicit selection and
  validation. This profile returns `nonlinear_multiplication` instead.
- **Division and remainder.** SEMAPRAX's `/`/`%` truncate toward zero
  (matching Rust and C99), while SMT-LIB2's built-in `div`/`mod` are
  Euclidean (always non-negative remainder). The correct encoding needs a
  sign-correction term — for `b != 0`, with `ediv`/`emod` the built-in
  Euclidean quotient/remainder: `q_trunc = ediv + sign(b)` and
  `r_trunc = emod - |b|` whenever `a < 0 && emod != 0`, otherwise
  `q_trunc = ediv`, `r_trunc = emod`. That correction is algebraically
  straightforward but has not been given its own hostile-input test suite
  here (extrema, both signs of both operands, `MIN / -1`), and shipping an
  unverified arithmetic encoding directly contradicts the honesty bar this
  tranche is held to. Division/remainder are a closed, one-line follow-up:
  add the correction to `translate::translate_binary`, add the sign-and-zero
  divisor obligations, and add the property tests before enabling it.
- **Pure-call summaries, loops, recursion, effects, floating point, heap
  aliasing, records/variants/match.** This single-function API still rejects
  calls. [Modular Scalar Law v1](MODULAR-SCALAR-LAW-V1.md) adds a separate
  Project-bound, bounded inlining fallback for direct pure scalar calls; it
  does not change this no-call grammar or provide reusable summaries.
- **`cvc5`.** Not installed on any host this tranche was developed or
  evidenced on. [`solver::Provisioning::identity`] and
  [`solver::ENV_Z3_PATH`] are Z3-specific; adding a second transport is a
  new `Provisioning` variant plus its own SMT-LIB2 output dialect handling,
  not a rename.

## Numeric encoding

SEMAPRAX integers are **checked**, not wrapping: `i64: 42` in the agent
quick reference is documented as "default integer, checked overflow", and
an out-of-range operation traps rather than silently producing a wrapped
value. This matters directly for one of the issue's named failure modes:
*"Using mathematical integers where runtime operations wrap or check can
prove the wrong property."* For a **wrapping** language, mathematical
(`QF_LIA`) integers would indeed prove the wrong property — they would
accept an addition that actually wraps around as if it produced the
unbounded sum. For SEMAPRAX's checked semantics, mathematical integers are
instead exactly right: when a checked operation does not trap, its result
*is* the exact mathematical value, by definition. The soundness burden is
therefore not "model wraparound" but "prove every operation's checked value
actually stays in range wherever it is reachable" — which is what the
side-obligation machinery below does.

Each admitted type gets one `Int`-sorted SMT-LIB2 constant per free
variable (parameter, `let`-bound skolem constant, or `result`). Only a
parameter gets an unconditional range axiom
`(and (>= x MIN) (<= x MAX))` for its exact representable range
(`i64`: `[-2^63, 2^63-1]`; `i32`: `[-2^31, 2^31-1]`;
`u8`: `[0, 255]`; `usize`: `[0, 2^64-1]`, since SEMAPRAX's `usize` is a
target-independent checked unsigned 64-bit semantic integer, not a host
pointer width). Negative numerals render as `(- <magnitude>)`, since
SMT-LIB2 numeral tokens are non-negative only.

Every `+`/`-`/`*`/unary `-` contributes one **side obligation**: the
mathematical result of that specific operation must stay within its type's
range, guarded by the exact path condition under which the real runtime
would evaluate it (see "Path-sensitive obligations" below). This is not an
approximation of checked overflow — for `+ - *` and unary `-` over
bounded-width integers, "the mathematical result equals the checked result"
is exactly the definition of "did not trap."

### Path-sensitive obligations

An operation inside an `if` branch, or inside the right operand of `&&`/
`||`, only actually executes under the real runtime when its guard holds
(the branch was taken; the left operand's truth value did not already
short-circuit). `translate::Ctx` threads an accumulated guard term through
every recursive call and attaches it to each side obligation as
`(=> guard formula)`, so an operation that can only overflow on an
unreachable branch is correctly never asserted as a hard failure. `requires`
clauses and the function body itself use a constant `"true"` branch guard.
The query separately stages each `requires` clause's range goals: arithmetic
in clause `i` may assume only clauses before `i`. The body and
postconditions may assume the complete well-defined precondition. The shared
typed VC subject records the stage, scalar mode, authored operation order,
and lazy path choices. The SMT emitter lowers that typed expression tree
directly, using persistent binding IDs for parameters, immutable lets, and
`result`, then checks its goal inventory against the VC operations.

## The query

For `ensures` clause `i`, `render_postcondition_script` builds one
`(check-sat)` query proving

```
requires_conjunction  =>  (well_definedness_i  AND  ensures_i)
```

by negating the conjunction of staged `requires` well-definedness goals and
`requires_conjunction => (body_totality AND ensures_totality AND ensures_i)`.
Each `requires` range goal can use only preceding clauses. `unsat` means
the property holds for every admitted input, including safe evaluation of
the precondition itself.
Bundling well-definedness into the same query is deliberate: a checked-
arithmetic trap prevents `ensures` from ever being evaluated at runtime, so
"the postcondition holds" and "the postcondition holds and nothing traps
first" are the same real-world property for this subset.

The standalone `render_precondition_consistency_script` ends at
`check-sat`. To establish a nonempty domain, `check_domain` also asks for
a model. It requires a binding for every parameter and replays all
`requires` expressions with checked arithmetic. A bare `sat`, a missing
parameter or a failed replay leaves the domain unknown. Installed Project
Z3 proofs retain the witness query and validated model in their local
receipt.

When `requires` is present, `discharge_postcondition` needs this witness
before it can report a proof. The separate diagnostic
`discharge_precondition_consistency` always returns
`DischargeOutcome::Inconclusive`. Its reason distinguishes a replayed
satisfying input, a contradictory precondition (`unsat`), and unavailable
or invalid evidence. With no clauses it reports vacuous satisfiability
without starting a solver.

## Provisioning and process bounds

[`solver::provision_from_env`] reads exactly one environment variable,
[`solver::ENV_Z3_PATH`] (`SEMAPRAX_SMT_Z3_PATH`), and only accepts an
absolute path to an existing file — never a bare name resolved against
`PATH`, never a compiled-in default location. An unset, empty, relative, or
missing path is the ordinary "not provisioned" case
(`Verdict::NotProvisioned` / `DischargeOutcome::Inconclusive`), not an
error: this module must add zero ambient process authority to a build that
never opted in.

[`solver::run`] starts the provisioned binary with `-in` and writes the
SMT-LIB2 script to stdin while draining stdout and stderr concurrently.
Each stream has its own `RunLimits::max_output_bytes` cap (64 KiB by
default). Readers check one extra byte to detect overflow. The runner
kills the direct child if `RunLimits::timeout` (five seconds by default)
expires, independently of the script's `(set-option :timeout ...)`.
Detected overflow takes precedence over timeout because a full pipe can
stall the solver.

A definitive answer requires both streams to reach EOF within their
bounds and decode as UTF-8. Stderr must be empty or contain only
whitespace. On exit 0, stdout must contain exactly one of the following
responses, apart from surrounding whitespace.

- `unsat` alone
- `sat` followed by one complete model accepted by the parser below

The sole exception permits exit 1 when the script ends exactly in
`(check-sat)\n(get-model)\n`. Z3 cannot return a model for an unsatisfiable
query. For a script with `(get-model)` on line 4, the entire expected
stdout is

```text
unsat
(error "line 4 column 10: model is not available")
```

The line number must match the final `(get-model)` command's one-based
line in the submitted script. The column, message and both LF line endings
must match exactly.
Extra answers, encoding diagnostics, other errors, incomplete reads and
all other unsuccessful exits yield no proof or counterexample.

`Verdict` has eight outcomes. Only `Unsat` and `Sat` can supply evidence.
`Unknown`, `Timeout`, `CapacityExceeded`, `Crash`, `Malformed` and
`NotProvisioned` all leave discharge inconclusive. The runner treats
output as untrusted. These checks cannot establish that the solver
truthfully reported `unsat` for the submitted script. A `sat` model must
also pass independent replay before it can establish a counterexample.

Postcondition discharge checks the domain first when `requires` is
present. After an `Unsat` postcondition answer, [`solver::solver_version`]
runs a separate `--version` probe with a ten-second timeout and a 4 KiB
output cap. A proof requiring a tool version remains inconclusive if the
probe fails. Scheduling and bounded pipe draining can add time beyond the
per-process deadlines. The runner imposes no memory or process-tree
limits and does not kill helper processes forked by the solver.

## Model parsing and validation

The model parser accepts a single list of nullary
`(define-fun <name> () <sort> <value>)` entries.
Names start with an ASCII letter and continue with ASCII
letters, digits or underscores. Quoted aliases are rejected before
mapping names back to source parameters. A `Bool` value must be
`true` or `false`. An `Int` value must be a decimal numeral or one
`(- <numeral>)` expression within the signed 128-bit range. Excessive
nesting, repeated names, trailing tokens and unsupported entries
invalidate the whole model.

During counterexample replay, an omitted binding defaults to `0` or
`false`. Replay must still reproduce the failure. A supplied binding
with the wrong sort or outside the parameter's range invalidates the
witness. Domain checks require every binding explicitly.

`replay::replay_function` then re-evaluates `requires`, the body, and
`ensures` directly against `crate::ast`, using its own independent
checked-arithmetic implementation (not sharing code with
`translate.rs`, so a shared bug in both halves cannot silently agree). Three
outcomes:

- `Trapped`: a checked operation actually overflows for these concrete
  values — a genuine counterexample.
- `EnsuresViolated`: the body returns normally but the named `ensures`
  clause evaluates to `false` — a genuine counterexample.
- `Inconsistent`: `requires` is false under replay (meaning the SMT
  encoding produced a model that contradicts a fact the query asserted —
  a translation bug, not a real input), or neither a trap nor a violation
  occurred (the `sat` verdict is spurious relative to this evaluator). This
  is reported as `Inconclusive`, never as a proof of anything.

`DischargeOutcome::Refuted` is constructed **only** from a validated
`Trapped`/`EnsuresViolated` replay outcome — never from an unparsed or
unvalidated model.

## Refutation has no assurance class

The Assurance Manifest v1 lattice (`AssuranceClass`) has nine classes:
`open`, `assumed`, `attempt_inconclusive`, `test_evidenced`,
`runtime_guarded`, `compiler_proved`, `model_checked`, `smt_proved`,
`theorem_proved`. None of them means "definitively refuted" — every class
in that closed vocabulary is a flavor of positive evidence. `to_method_
record` therefore returns `None` for `DischargeOutcome::Refuted`: no method
record is ever produced from a validated counterexample. Reporting it as
`attempt_inconclusive` would misrepresent a definitive finding as a mere
non-attempt, which is strictly more dangerous than reporting nothing —
a caller might treat "inconclusive" as "try again later" rather than "this
program has a real, concrete, reproduced defect." Turning a `Refuted`
outcome into a hard compile diagnostic (or a new lattice class) is future
work belonging to the lattice's and the diagnostic pipeline's own owners,
outside the file lease this tranche was built under; `DischargeOutcome::
Refuted`'s `replay`/`script_digest` fields already carry everything such a
caller would need.

## Cache key

`cache::cache_key` hashes, length-prefixed (preventing the same boundary-
aliasing class of bug `obligation_id` already guards against): the exact
obligation locator, the exact rendered SMT-LIB2 script text (already a
complete function of the source's parameter types, contract clauses, and
body — a source edit that changes meaning always changes this string),
solver identity, solver version, timeout, the full sorted assumption-id
list, and a target/policy string. `tests.rs`'s
`hostile_cache_substitution_a_stale_proof_cannot_survive_any_single_field_
change` exercises the property the issue names directly: changing any one
of those fields must turn a cache hit into a miss.

This tranche ships the key computation and an in-memory, process-local
`DischargeCache`, not a persisted cross-run store: a durable cache is its
own artifact with retention, eviction, and multi-process-safety concerns
that deserve their own hostile-input review, deliberately deferred rather
than shipped unreviewed.

## Integration status

This is the section to read before assuming any of the above is wired into
`generate()`. It is not, and the reason is a real, load-bearing gap this
tranche's audit found rather than papered over:

1. **The manifest's `nonclaims` array is unconditional.**
   `assurance_manifest::render::NONCLAIMS_JSON` always includes
   `"no_smt_solver_invoked"` regardless of what `ExternalRecords` supplies.
   Merging a genuine `smt_proved` method record (produced by an actual
   solver run) into a manifest today would render an envelope that
   simultaneously claims "no SMT solver was invoked" and carries a method
   record whose `tool` is `"z3"` — a direct self-contradiction. Fixing this
   means making that nonclaim conditional on whether any external record's
   `tool`/`class` indicates a real solver ran, which is `render.rs`'s
   change to make, not this tranche's: `render.rs` is not part of this
   tranche's file lease, and it is under active concurrent development
   alongside this issue.
2. **`ExternalRecords` cannot yet merge a second method into an obligation
   `derive_obligations` already populated.** `validate_obligations_and_
   assumptions` in `assurance_manifest.rs` rejects any external obligation
   whose id collides with an automatically derived one (`SPX-Z101`,
   *"an external record collided with an automatically derived obligation"*)
   — which is exactly what happens for every `precondition`/`postcondition`
   obligation, since `derive.rs` already emits one with a `runtime_guarded`
   method for every `requires`/`ensures` clause. `tests.rs`'s
   `merging_an_smt_method_into_an_already_derived_obligation_fails_closed_
   today` locks in this exact, correct (fail-closed, not silently dropped)
   behavior as a regression test, not a workaround. Supporting genuine
   multi-producer method merging into one obligation id is the "candidate-
   assurance join" #129 was scoped to build; extending it to accept a
   second method for an obligation `derive.rs` already populated belongs to
   that module's owner.

Until both land, this tranche's real, demonstrated capability is: given one
supported function, produce a script-rendering, solver-backed, replay-
validated `DischargeOutcome` and its corresponding `MethodRecord` — fully
tested, including against a real provisioned Z3 — but not yet a way to
attach that record to the manifest a plain `generate()` call already
produces for the same obligation. `postcondition_obligation_id` computing
byte-identical ids to `derive.rs`'s own locator convention is exactly what
makes that future join possible without inventing a second id scheme.

## Runtime-guard fallback

Every `MethodRecord` this module produces (`Proved` and `Inconclusive`
alike) sets `runtime_fallback: true`: an SMT proof is additional assurance
alongside the compiled trapping guard `derive.rs` already attaches, never a
replacement for it, matching the issue's explicit *"Removing runtime guards
on `unknown` or timeout"* prohibition and the repository's own invariant
that *"a settlement or concurrency model is proof data, not permission to
perform a physical finalizer, spawn runtime work, or publish an artifact."*
No code path in this tranche ever removes, disables, or conditions a
compiled guard on any discharge outcome; deciding when an explicit
target/profile policy is allowed to do so is exactly the policy machinery
named in the issue's step 7 and is out of this tranche's scope.

## Evidence

Local, fixture-backed unit and integration tests exercise script
rendering, path-sensitive obligation guarding, model parsing (including
hostile malformed/duplicate/non-nullary cases), replay validation
(including the "model doesn't actually reproduce a failure" case), the
cache key's hostile-substitution property, and the `SPX-Z101` collision
documented above — all without a solver process. A second, `#[ignore]`d
tranche of tests requires `SEMAPRAX_SMT_Z3_PATH` and was run once locally
against a provisioned Z3 to confirm: a true postcondition proves; a false
one refutes with a validated counterexample; the exact `i64::MAX` extremum
refutes via a validated trap; a contradictory precondition is reported as
such; every admitted numeric type (including `bool`) proves a trivial
identity postcondition; and a branch-sensitive `if` postcondition proves.
The [consistency tests](../src/assurance_manifest/smt_discharge/tests/consistency.rs)
also exercised a satisfiable precondition locally with Z3 4.12.5.
[Controlled replies](../src/assurance_manifest/smt_discharge/solver/reply_tests.rs)
and [caller checks](../src/assurance_manifest/smt_discharge/tests/settlement.rs)
exercise process failures, mixed output and invalid witnesses. These
checks provide local evidence only.

## Explicit installed Project checking

[Installed Proof Tools v1](INSTALLED-PROOF-TOOLS-V1.md) adds a separate
opt-in Z3 runner for exact retained Project postconditions. It reuses this
checked-arithmetic formula, removes only the trailing model-retrieval command
for success-only checking, and requires settled exit 0 plus exact `unsat`.
Version probes and proof runs share bounded held-process execution and
cancellation; strict confinement requests refuse. The resulting opaque Project
evidence binds exact source, ProgramRoot, script and pinned tool version.
This does not upgrade the older environment-provisioned discharge route or
claim that an SMT solver result is an independently checked proof object.
