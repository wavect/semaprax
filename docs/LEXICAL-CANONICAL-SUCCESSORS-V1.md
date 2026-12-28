# Lexical canonical successors v1

Status: private source contract; executable qualification is pending.

Audience: compiler contributors and reviewers.

This source-only #884 candidate retains primitive receiving frames in the actual
ordinary canonical traversal. Compilation, focused execution, application fit,
and measured savings are pending. It changes neither language semantics nor
capabilities, admitted budgets, work quotas, or retry profiles.

## Owner and admission

`canonical_shared::lexical_successors::frame_loop` implements the actual
`Canonicalizer::id_inner_into` method. Its unit and general macro expansions
physically contain the old successor and one-pass traversal bodies. Only the
existing ActiveBuilder payer enters them. Selected, Oracle, and Legacy routes
retain their original helper. No runtime pricing function, callback, forwarding
method, or second payment is introduced.

The existing `id_with_receiving` validates the held ClosureReceiving and Memo
before the loop or resident flags are used. Each real frame-loop invocation
resets both flags. Thus HIR and PLAN are separate activations; a cached result,
function identity, or flag cannot authorize a foreign budget or ledger. Flags
are resident fields in the already-paid full Canonicalizer initializer and
receiver. They become true only after the complete original-frontier request
succeeds, and never choose an account or convey authority.

## Typed receiving and atomic frontier

Let U be twice the actual/formal tuple
`(&mut ReplayBudget, &ResolvedFunction, usize, &str)` plus twice
`Result<(), Diagnostic>`. Let V be the corresponding node tuple without usize
and its two Result slots. The retained primitive bank is P = 24U + 5V for EACH
of the two distinct lexical expansions. The typed ledger lists every site.
Only the established narrow primitive-frame criterion applies: fixed function
and budget places, nonrecursive sequential use, ZST success, one terminal owned
Diagnostic, and no escaped or overlapping receiver. Both owned weighted-finish
helper transports are excluded from P. Fresh Option, tuple, enum, iterator,
label, target, vector, Rc, and backing formation remains paid at every actual
old lexical position, including the dynamic PaidMany calls.

D is the complete unchanged old `one_pass_receiving` typed expression, including
its original helper transport inventory. R is four bool slots plus two usize
slots per use for resident flag tests/stores and the selected scalar operand.
A is the actual constructor-control difference due to the real field layout;
no zero layout change is assumed. A full Self payment precedes flag formation,
and the existing original reserve operand frame receives the selected usize.
The extra R is charged on every expansion; it is not retroactive authority for
an otherwise unpriced helper or transient aggregate.

One original-frontier reservation requests D+R when cold or D-P+R when warm.
These are compile-time constants selected by the resident place, without new
runtime arithmetic or pricing-call transports. Admission is atomic. Failure
leaves the flag unchanged and retains the original first-refusal/sticky rules;
its six fields match the real reserve primitive at the actual request.
A short new frontier may differ in requested bytes from the old D frontier;
this is disclosed and exercised, not projected into an old raw diagnostic.

For N actual one-pass entries and M cold expansion banks, the conservative paid
reduction is (N-M)P-A-NR. A single id_inner activation has M<=2; one complete
HIR/PLAN comparison has M<=4. No removed outer helper/compound Result is credited.
N and M must come from actual current diagnostic counters. Small inputs may pay
more; the original full algorithm remains the measured baseline. No gain,
application-fit, or two-attempt recovery is inferred from this formula.

## Semantics, history, and owning controls

The same left-to-right closure walk, subset request of moves.len()+1 per node,
weighted addition, checked overflow, real distinct-child promotion observation,
ordered label publication, frame push/scheduling, and teardown remain. The
macro uses the already-held refusal destination rather than constructing an
intermediate helper Err. The selected first diagnostic and all owning Drop
remain real. Complete states/signatures and ordinary/skeleton work are compared
against a separately compiled complete immediate a6c Canonicalizer, including
its own terminal-leaf impl and unchanged helper/pricing dependencies. A complete
old production comparison caller exercises both real HIR and PLAN roots.

The fixed diagnostic census has 12 old/current x other/HIR/PLAN x general/unit
cells with checked counters, real function/budget addresses, and a diagnostic
invocation serial. It does not allocate or grant authority. Overflow invalidates
the report. Synthetic routing checks are not actual reservation evidence.
Actual observers are explicitly installed by the new owning controls; an
application without such an observer has no new N/M evidence.

All original tests/caps and whole source snapshots remain. New owners cover
complete graph outputs, repeated and distinct targets, equal Observation values
in distinct Rc owners, overflow/cycles, real work cuts, cold/warm unit/general
exact/short/zero/floor frontiers, independent full-six-field primitive oracles,
empty sticky retries, foreign/restored scopes, and complete allocator/Drop.
The existing exact-two-attempt owner at CORE300 index11 remains an independent
required application target. No fixture, cap, profile order, or assertion is
changed to make it pass. Later qualification must report actual paid, allocated,
peak, work and failed-prefix outcomes, including any regressions.

## Source custody and qualification boundary

`docs/evidence/opt884-lexical-successor-owner-20261017` retains whole immediate
root/helper/caller/terminal sources, finite full-byte inverses and typed ledger.
The old borrowed-label helper is byte-exact. Six new Rust modules must enter all
owning raw inventories and finite source acquisitions at a later combined
source freeze; this candidate deliberately does not run or retarget binders.
Scoped rustfmt preserves literal contents and keeps all modules <=1500 lines.
The source checkpoint alone does not implement the completion matrix's gate.

## Outer application diagnostic successor

A separately retained source successor adds test-only `SuccessorAppCensus`
scopes as the first local in the existing codec808 preparation and catalog
normalizer owners, before fixture/source/ledger construction. Their Drop emits
fixed counters only after later locals and unwind cleanup. The codec owner
continues to resume its original panic; no status or refusal is replaced.

The outer scope is independent of the original hostile single-function/budget
observer. Actual current and complete-before `id_with_receiving` entry guards
bind function address, budget address, diagnostic serial and current HIR/PLAN
phase. This records identity, not authority: all real Memo/ClosureReceiving
checks and their order remain unchanged. The guard resets invocation state and
settles pending bank refusals before a later pair can enter. Fixed aggregate
cells distinguish attempted/acquired entries, attempted/acquired primitive
banks, requested/acquired bytes and refused entries. HIR, PLAN and other cells
remain separate. A refused cold request is not an acquired M bank.

The new copy-only TLS state never reads a ledger, allocates an event buffer,
spends replay work, changes payer selection or enters production compilation.
Nested observation, foreign/missing identity, unexpected pending ownership,
serial overflow and checked counter overflow mark the report incomplete/lost.
Such a report cannot establish savings. A complete failed-prefix report is
still a failed-prefix measurement, not full-path N or fit. The successful-path
(N-M)P-A-NR equation must not be applied to failed attempted entries as if all
banks were acquired. Actual application execution remains pending.

Application reporting restores the fixed counter state before best-effort writes
to locked stderr. Closed diagnostic streams and unavailable TLS cannot panic
through the new application scope/invocation cleanup or replace an original
owner unwind. The source-only closed-writer control covers normal return and
fixture teardown during an unchanged synthetic panic; it does not intercept an
actual application producer. Missing or truncated report output grants no
measurement or qualification claim. Execution remains pending.

## Inline singleton Exit (#889)

The separate `canonical_shared::inline_singleton::Canonicalizer` keeps a
completed one-label group inline until its Exit frame. Empty and multiple-label
outputs keep their original Vec producer and scheduling continuation. The
complete immediate Canonicalizer, its helper implementations, tests and tariff
constants remain compiled independently; a whole immediate comparison caller
also retains both original HIR and PLAN traversals.

The [frame layout assertions](../src/cleanup_plan/replay/factored/canonical_shared/inline_singleton.rs)
require equal frame widths outside wasm32. On wasm32 the extra variant needs
a tag. The new width must equal the size of the original frame paired with a
`u8`, including alignment padding. Each replacement pays for its whole
capacity at the actual element width. The original push order, alignment
and constructor charge stay fixed. The one-label result is a narrow
`(u64, &Label, Rc<SmallWeighted>)`. Its label borrow points into the immutable
automaton held for the complete Canonicalizer lifetime. A miss alone clones the
label into the final owned signature; the original automaton-owned Rc backing
cannot die earlier. Both state and child Rc owners retain their old Drop points.
No wide result enum or runtime callback is introduced. The old zero-byte authentication, full Result transport invoices,
ordered target accumulation, work charges and checked overflow remain. The
child Rc on a signature miss dies before arena insertion; a hit retains the
whole row through state insertion, matching the old Vec teardown order.

New selectors, retained primitive sites, actual output/row/borrow receivers,
miss-clone arguments/results and explicit vector-continuation Drop boundaries
are charged before formation. All vector branches converge lexically on one
scheduling body. The earlier owned-label candidate's eight extra growth-site
invoice remains an independent historical constant; the live implementation
has two extra growth sites. Their complete headers are acquired at root
admission. Direct branch assignments use the original producer-output/caller
scalar and Vec receiving places, with every original transport fee retained.
Legacy field-place assignment consumes the original returned Some payload; it
constructs no additional tuple. No initialized Option, extra Vec alias,
predicate or callback carries the continuation.
The fixed diagnostic census records actual completed arities and reached
vector Drop sites. It grants no authority. Empty, cold and multiple-label
inputs can cost more; their old invoices must not be padded to report savings.
The long-singleton owner asserts its full old-minus-current typed equation,
positive net debit and fewer physical allocations at the unchanged 64 MiB cap.
The [focused controls](../src/cleanup_plan/replay/factored/canonical_shared/inline_singleton/tests.rs)
enter the same chain with fresh owners at depths 0, 1, 2, 4, 8, 16, 32 and 64.
At depth `d` the last Enter above `d` pending Exits needs `d + 1` slots.
Each push reserves one slot and [growth doubles the backing](../src/cleanup_plan/replay/physical_storage.rs).
Reading both capacities before Drop at each crossing gives separate replacement
totals for the two arms. The existing four-to-eight-slot refusal test checks
the exact debit and one byte short. A separate acyclic case groups two
different children under one label in reverse insertion order and checks
the retained weighted state, signatures, work, arities and teardown.

Focused owners additionally compare every signature/state and real frame
capacity, distinct equal observations, cycles and arithmetic overflow, all
small work cuts with six diagnostic fields, foreign and restored ledger
custody, exact/short/zero/floor refusal, and complete Drop. The complete ordinary
comparison pays production skeleton preflight inside the same measured payer
on both sides. Source custody joins and actual qualification belong to the
combined batch; older source controls and generation-specific equations remain
required.

### Historical scope

The [24 controls at `fcc9ae0ad`](evidence/opt903-loan-release-20261113/README.md#opt-889-current-singleton-controls)
measured 40-byte frames in both arms on macOS arm64. The 64-link chain
reserved 814 fewer bytes with the same peak requested heap. The cached empty
case reserved 1,440 more bytes and multiple-label cases also cost more.
That run predates the additional capacity and two-child checks. The wasm32
build in [#3092](https://github.com/wavect/semaprax/issues/3092) establishes
layout admission on that target. The native saving cannot be carried over.

Both [native codec tests](evidence/opt903-loan-release-20261113/README.md#external-application-checks-for-opt-886)
passed at `a9cec46db` with the 64 MiB limit restored and separate replay
accounting. The [application checks](ORDINARY-LEXICAL-PLAN-CURSOR-V1.md#current-application-and-predecessor-controls-at-64-mib)
at `540d5ee48` passed the declared Catalog and ShiftSim tests and all 49
LogLens checks. Stronger Catalog23 and ShiftSim15 derivations and the
Normalizer still refused. Scoped production Clippy passed on the shipping
build. These later runs include other changes and cannot isolate a singleton
effect on application admission.
