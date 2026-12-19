# Modular Scalar Law v1: checked pure-call summaries

Audience: Project authors and maintainers evaluating bounded law and proof support.

Status: bounded LAW-06 Project proof profile. The completion matrix records the
executable gate and any remaining gaps. Neither a proof record nor a certificate
grants execution, source mutation, publication, or runtime guard removal.

`modular_law::plan` accepts a stable declaration ID in one retained authenticated
Project revision. It walks linked HIR for direct monomorphic pure scalar calls,
orders acyclic transitive callees before callers, and records resolved call
occurrences. A summary digest binds the exact callee source slice, contracts,
compiler profile, and ordered transitive summary digests. Project revision is
recorded separately so an unrelated edit can be identified without silently
reusing a proof token from an older revision. Self or mutual recursion, generic
instantiation, dynamic or foreign calls, effects, and unsupported scalar forms
refuse under named reasons.

`summary::prove_straight_line` checks a callee's own postconditions before its
postconditions may be used at a caller. Direct call results become fresh typed
output variables. It proves each actual argument is well defined and each
callee precondition in evaluation order using only earlier checked summaries.
The caller postcondition is then proved with the exact instantiated callee
summaries. Branches and lazy boolean operands refuse this straight-line
profile explicitly. Abstract SAT does not claim a concrete caller witness.
The bounded `prove::prove_postconditions` path remains an explicit capture-free
inlining fallback, with checked-model replay for a concrete witness where
supported. Source bodies and runtime checks are not rewritten.

`certificate` exports canonical `semaprax.modular-scalar-summary-proof.v2` JSON
with the linked dependency graph, ordered query digests, exact Project revision,
solver identity/version, and trust boundary. Each checked callee clause, staged
argument and callee precondition, and caller postcondition has an explicit
stable obligation ID. Per-call IDs include the retained resolved call expression
identity and source-order clause/argument index, so repeated calls cannot alias.
Version 1 transcripts lack those bindings and refuse replay under version 2.
A digest authenticates the envelope
shape only. `replay` rederives the live plan and reruns every query with the
explicit solver; the installed variant uses the registered held Z3 process
provider. Stale, missing, unknown, SAT, malformed, oversized, or mismatched
transcripts refuse. `classify_drift` is advisory: it distinguishes a relevant
summary change from a Project-only unrelated revision but never attaches a
proof to the latter.

`proof_export::installed_project::prove_modular_postcondition` returns an opaque
`VerifiedProjectProof` for the exact retained source, postcondition index,
ProgramRoot, and Project revision after all modular queries pass through the
registered installed Z3 provider. LAW-04 strict policy has a distinct
`pinned_modular_smt_source` requirement, which checks the installed version and
modular translation bounds. The host selects `open_modular_scalar` explicitly;
its held process ledger caps the whole tool session at 128 invocations and
8 MiB reserved input/output, while ordinary installed proof tools retain their
smaller budget. A native contract law can select a postcondition
`result` binder only at the subject function's exact return type. Existing
pinned SMT policy does not accept a modular method under its older profile.
Selected Project execution and strict managed-Workspace publication rederive
their ordinary host-selected inventory and acquire their ordinary authority;
the proof token is only evidence for the corresponding law. Publication still
performs the same final `ACTIVE` pivot and does not rewrite original files.

The direct SMT and Lean source profiles remain call-free. No branch or lazy-call
summary theorem is claimed. The explicit installed Z3 gate exercises a
three-function, two-module accounting law, a replayed caller precondition
witness, capture-free repeated calls, weakened-summary refusal, certificate
replay and drift, selected Project attachment, and selected physical Workspace
publication. An admitted `environment-io.v1` Project supplies the named
effectful-function refusal gate without altering its capability policy. Run
`cargo test --offline --locked --test project modular_law::`
for bounded non-solver tests and explicitly provision the pinned installed Z3
for ignored `modular_law::real_z3_` and `modular_law::installed_modular_` tests.

## Experimental guarded summary profile

`certificate::export_guarded` and `replay_guarded` select
`semaprax.modular-scalar-guarded.v1` in the v2 transcript. Both require
the current Project and a provisioned solver. The ordinary entry points
keep their existing profile. Live replay reconstructs the transcript and
checks the entire document after checking profile, revision and target.

A conditional arm carries its branch polarity. A lazy right operand
requires a true left operand for AND and a false one for OR. At most two
guards and sixteen call sites are admitted. Check each reached argument
and precondition before assuming the corresponding guarded postconditions.
Nested conditionals preserve the order of guard evaluation. An inactive
path contributes a true obligation and no unconditional fact. Guarded
zero-argument calls with no precondition are refused because this path
lacks an earlier obligation establishing guard definedness. There is no
change to runtime checks, source syntax or evaluation order.

The guarded payload records ordered calls, revision-local source expressions,
branch identities with their required polarity, argument and requires
obligation IDs, total postcondition script bytes, query count, guard and
call caps, wall deadline and output limit. The script budget is 262144
bytes across all rendered obligations. Domain checks and solver version
probes are separate. Every query is translated before the first discharge.
The guarded cache binds the ordered inventory and profile in a dedicated
key domain in addition to the complete ordinary summary and dependency
keys, solver pin and installed resource limits. A cache entry cannot
substitute for a live certificate replay.

The [strict diagnostic](LAW-SET-V1.md#held-context-and-local-transport)
can run the same preparation and ordered discharge loop to report the
first unproved call with its ordered guards. The seven runtime controls in
`guarded_call_first_failure_across_backends` compare hand-written results
and first failures with interpreter, native O0/O2 and Core Wasm. They
include the skipped and reached invalid call, negation, identical arms,
skipped and reached overflow, and an overflowing predicate that fails
before either call. The runtime checks remain present.

### Cost of repeated conditional calls

The [focused Linux replay](https://github.com/wavect/semaprax/actions/runs/50527430524)
at e2f8822a0 compared a sum of one, two and four conditional expressions.
Both arms call the helper. The table counts the exact rendered negated
postcondition scripts, including argument and requires checks on the
summary route. Every query has a nonempty domain predicate here and also
runs a separate domain check. Version probes are excluded.

| Conditional terms | Guarded scripts | Guarded bytes | Inlined scripts | Inlined bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 8 | 9736 | 1 | 2712 |
| 2 | 14 | 32962 | 1 | 6200 |
| 4 | 26 | 143737 | 1 | 14914 |

Guarded reuse costs more on this fixture. Each later query repeats earlier
guarded assumptions. Keep the explicit profile and the expansion cap.
The same job exercised exact path tampering, live callee drift, the
installed warm cache and thirteen guard scenarios. The ordinary
straight-line route and the inliner keep their original admission rules.
