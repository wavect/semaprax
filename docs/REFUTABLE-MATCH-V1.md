# Refutable Match v1 (Literal Patterns + Guards)

Audience: language users, tool authors, and compiler contributors.

Status: Partial — this tranche adds refutable `match` arms over an explicitly
admitted Copy-scalar profile, evidenced by `tests/language/refutable_match.rs` and
`examples/refutable_match.spx`. The broader matching rows of
[COMPLETION-MATRIX.md](COMPLETION-MATRIX.md) are unchanged by this document
alone.

## Objective

Earlier matching supported exhaustive Copy-variant matches and irrefutable
Copy-record destructuring. This tranche adds bounded refutable arms without
changing cleanup, ownership, or backend rules:

```text
match <scalar> {
    0 => <value>,
    -1 | -2 => <value>,
    7 if scrutinee > 3 => <value>,
    n => <value>,
}
```

Match remains an **expression** producing exactly one arm value; evaluation
order is arm order, and the scrutinee evaluates exactly once.

## Syntax and canonical form

New pattern forms, all parsed only in match-arm position:

- Integer literals (`0`, `-5`, `9u8`, `1i32`) with sign folding at parse time.
  Suffix typing rules are identical to expression literals because the same
  lexer tokens feed both, and so is the signed-minimum rule:
  `-9223372036854775808` and `-2147483648i32` are admitted patterns, while the
  bare magnitude keeps its `SPX-P003` out-of-range rejection.
- Bool literals (`true`, `false`) and char literals (`'a'`, `'\u{fc}'`).
  Float and string literal patterns never parse (`SPX-P206`) — bit-exactness
  hazards keep floats outside v1 by design.
- Or-patterns `a | b | c` over literal alternatives of one type. The lexer's
  single `|` becomes a token consumed only here; nesting or non-literal
  alternatives are rejected with `SPX-M105`.
  Over a variant scrutinee, `|` instead joins payload-free case patterns of
  the scrutinee's variant; see
  [Record Invariants v1](RECORD-INVARIANTS-V1.md#or-patterns-over-payload-free-cases).
- Irrefutable whole-scrutinee bindings (`n => ...`), immutable and `Value`
  owned.
- Guards: `pattern if guard => value`. The guard is an ordinary bool
  expression resolved under the arm's pattern bindings plus outer locals. It
  evaluates once, after its pattern matched and before any part of the arm
  value; a false guard falls through to the following arms.
  A guard may consume an outer owner. The arm value then sees it as moved, and
  every later arm as possibly moved (`SPX-O107`), like the right side of `&&`.

The canonical formatter renders match arms inline exactly as pre-feature
output did for aggregate matches; guarded arms render `pattern if guard =>
value`. Programs without refutable-match syntax format byte-for-byte
identically to pre-feature output.

## Semantics

1. The scrutinee evaluates once into backend-owned staging (a C temporary, a
   dedicated Wasm local, or one interpreter value); every arm test re-reads
   that single evaluation.
2. Arms test in source order. A selected arm whose guard passes produces the
   arm value; a failed pattern or a false guard falls through. Later arms are
   reachable only while no earlier arm selected; unreachable-arm detection is
   NOT performed in v1 (deliberate nonclaim).
3. Guards may fail (checked arithmetic, propagated calls) exactly like any
   expression; failure selection stays sticky and poison-preserving.
4. Arm values must agree on type and ownership across all arms
   (`SPX-T259`).
5. An arm value may be a scalar, a `string`, a Copy variant or a flat Copy
   record: explicitly identified, monomorphic, with one to eight direct
   scalar fields. Only the selected arm constructs its record. Record
   invariants run at that construction. Nested, generic and owning records
   are refused with `SPX-T258`. An owned prelude value such as
   `Result<i64, string>` whose arms each end in a prelude constructor is
   [rewritten by the parser](PATTERN-SUGAR-V1.md) to a selecting `match` and a
   plain `if`; any other arm shape keeps `SPX-T258`, whose help names that
   form. The
   [regressions](../tests/language/scalar_match_records.rs) compare the
   interpreter, native C11 and Core Wasm.

Independent cleanup replay evaluates scalar-match guards and arm values on its
existing bounded heap continuation machine. Nested scalar matches do not start
a recursive evaluator. Arm selection, guard-false fallthrough, sticky failure
and owned String conditional-result transfers retain their exact order; the
actual continuation frame layout is reserved before stack backing allocation.
The existing depth, path and work limits remain unchanged.

The original OPT752 workspace build passed with the default Rust test stack
and ordinary builder cap. The `std.pattern` interpreter, native C11 and
Core-Wasm conformance passed with its existing compiler worker stack. Four continuation
regressions covered nested guards and String results, sticky failures, late
hostile input, and exact and one-short work and backing reservations.

## Admitted profile (v1 only)

Refutable matches require a Copy scalar of exactly `i64`, `i32`, `u8`,
`char`, or `bool`. Literal patterns compare against exactly their own
scrutinee type (`SPX-T255`); there is no numeric widening anywhere in v1.

Every refutable match REQUIRES one trailing irrefutable guard-free catch-all
arm — `_` or a binding (`SPX-T257`). Exhaustive bool matches written as
`true => ..., false => ...` therefore still need a catch-all in v1; this is a
deliberate simplification of exhaustiveness reasoning, not a claim that such
matches are non-exhaustive.

Everything else is rejected fail-closed rather than approximated:
guards/literal/or/binding patterns against record, variant, class, string,
float, or generic scrutinees (`SPX-T254`), aggregate patterns on scalar
scrutinees (`SPX-H001`), and refutable-match syntax inside generic function
templates (materialization rejects all matches there, unchanged). While-loop
bodies keep their existing admission profile: match expressions inside loop
conditions/bodies remain rejected exactly as before this tranche, so
`while { match ... }` nesting is a nonclaim; the reverse nesting (loops as
arm-value statements) is admitted and evidenced.

The later [Owned String Loops v2](OWNED-STRING-LOOPS-V2.md) widens that loop
admission: Copy-scalar matches (including their scalar guards) may appear in
conditions and bodies, and Copy-payload variant matches may appear in bodies.
The later [Copy Variant Guards v1](COPY-VARIANT-GUARDS-V1.md) additionally
admits scalar-operator guards on exact cases of concrete Copy-payload variants,
with exhaustive unguarded fallback coverage. Other variant guards retain their
refusal.

## Cleanup-plan contract

The cleanup CFG stays acyclic. An admitted refutable match linearizes one
decision pass mirroring the while model:

- each non-final arm authenticates one additive
  `EdgeCondition::ArmSelected { scrutinee, arm, selected }` edge pair;
- a guard lowers as an ordinary bool expression whose
  `EdgeCondition::BooleanResult` joins route to the arm value or to the next
  decision block;
- the next decision block joins the state of a pattern that did not match with
  the state after a false guard, so a consumed owner is released exactly on the
  paths that did not consume it;
- every path joins at one block, and the builder fails closed unless joined
  owned liveness equals decision-entry liveness (`Refutable Match v1`
  admission makes this equality exact);
- binding arms bind Copy scalars, so no new slots, transitions, or finalizers
  exist for any admitted program.

Plans for programs without refutable syntax are byte-identical to pre-feature
output (schema selection below proves the gating; the shared pre-feature
graph pin proves the bytes). CleanupPlan v2 remains canonical; no plan-schema
bump was needed because the new edges carry no ownership events.

## Graph projection

Graph serialization gains additive node/attr spellings — `"kind":
"literal_pattern"`, `"kind": "or_pattern"`, `"kind": "binding_pattern"`,
per-arm `"guard"` objects, and `"exhaustive":false` — plus program-level
schema **Graph v16**, selected above the whole v10–v15 lattice exactly when
an authenticated refutable node exists (guard, literal, or-pattern, or
binding arm). Wildcard-free programs without refutable syntax keep their
exact previous schema and bytes (pinned digests, including the shared
pre-feature scalar pin and a pinned aggregate corpus carrying variant
matches, record patterns, and cleanup projections).

Patch/evidence/workspace flows stay fail-closed: their verifiers
authenticate only `semaprax.graph.v10`–`v14`, so generation refuses both
additive schemas up front (`SPX-G410`).

## Diagnostics

| Code | Meaning |
| --- | --- |
| `SPX-P206` | Malformed literal/negative pattern syntax at parse time. |
| `SPX-T254` | Refutable-match construct on a non-admitted scrutinee. |
| `SPX-T255` | Literal pattern type differs from the scrutinee type. |
| `SPX-T256` | Guard is not exactly `bool`. |
| `SPX-T257` | Refutable match lacks a trailing irrefutable guard-free catch-all. |
| `SPX-M105` | Or-pattern misuse (non-literal, mixed-type, or empty alternatives). |
| `SPX-T259` | Match arms disagree on the result type. |
| `SPX-G410` | Evidence/patch generation from a Graph-v15/v16 source (extended message, unchanged code). |

Unknown names inside guards reuse the established diagnostics; immutable-
target and assignment errors are untouched.

## Layer behavior

- **Parser/AST**: `MatchArm.guard`, `MatchPattern::{Literal, Or, Binding}`,
  and `PatternLiteral`; lexer emits `TokenKind::Pipe` for single `|`.
- **Canonical formatter**: inline arms with `pattern if guard => value`;
  budgets account for guards; non-refutable bytes unchanged (frame-order
  regression covered by the example gate).
- **Resolver/HIR**: iterative resolver gains `ScalarMatchNext`/
  `ScalarMatchAfterArm` frames; the recursive oracle twin mirrors them
  producing identical identities; generic templates reject all matches
  (unchanged).
- **Verifier twins**: `source_verify` gains a `ScalarMatchState` machine
  (iterative) plus the recursive oracle branch; HIR validation re-checks the
  full admission structurally against hostile HIR.
- **Cleanup plans**: builder frames + `lower_scalar_match` recursive twin;
  replay authenticates `SkeletonObservation::ArmSelected`, complementary
  pairs, census weights, scenario-driven execution
  (`CleanupScenario::arm_selections`), and hostile-HIR skeleton expectations.
- **Native C11**: staged scrutinee temporary, sequential
  `if (!matched && (<literals>))` tests, inner guard branch selecting before
  the value, defensive no-arm runtime-invariant check; O0/O2 identical.
- **Wasm**: core lane stages the scrutinee into a per-expression local and
  emits nested reject blocks with `br_if 0` fall-through and a result-carrying
  `$done` block; the aggregate lane shares the shape over its own planned
  locals. Binding arms alias the staging local (core) or planned locals
  (aggregate). Checked-arithmetic failures reuse existing traps/host imports.
- **Interpreter**: structural admission scan admits scalar decision chains,
  evaluation charges fuel per node, guards evaluate once after selection, and
  fuel exhaustion reports the existing fail-closed outcome.

## Evidence

`tests/language/refutable_match.rs` pins canonical round-trips, deterministic
Graph-v16 serialization plus untouched v10/v13 selections and the historical
pre-feature byte pins, slot-free/finalizer-free plans with explicit
`ArmSelected` structure, stable regressions for every new diagnostic, native
C11 O0/O2 agreement across the full corpus (negative i64 dispatch, u8
boundaries, char routes, guarded bindings, or-pattern fall-through, nested-if
guards, loops inside arm bodies), Node/Wasm equivalence on `main()`, full
interpreter agreement including recursion through guards, and fuel-exhaustion
fail-closed behavior. `examples/refutable_match.spx` exercises the surface
under the example check/fmt gates.

## Non-claims

This tranche does not claim float or string literal patterns, range patterns
(`0..=9` — deliberately not implemented; the parser rejects `..` as
unexpected tokens and no range admission exists), exhaustive-bool special
casing, or-patterns over bindings/aggregates, nested or-patterns, guards or
literal patterns on record/variant/class/string scrutinees, refutable matches
inside while conditions/bodies (the while profile is unchanged), refutable
matches in generic templates, unreachable-arm detection, match-failure
witness reporting beyond the codes above, patch/workspace-evidence admission
for Graph-v16 sources, property-test/hygienic generation over the new
patterns, or any hosted-CI promotion beyond the gates listed above.
