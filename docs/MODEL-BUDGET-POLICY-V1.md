# Model Budget Policy v1 (issue #179)

Status: **LOCAL** bounded design + reference implementation, fixture-backed.
No live provider call, budget charge, or billing record was produced to
support any claim here.

Audience: implementers of issue #179 ("Enforce model call, token, context,
latency, retry, failover, and cancellation budgets") and reviewers of the
pre-dispatch admission gate it adds ahead of `live_invocation`.

`src/model_budget_policy/` checks model-call limits before dispatch. Beyond
issue #113, it covers call count, retries permitted only after a proven-safe
classification, provider switches within the deployment's ordered and
confidentiality-checked list, and per-attempt and cumulative context/output
token ceilings.

## Relationship to #113 and `live_invocation`

`src/live_invocation/model_invoke.rs` documents its
`InvocationBudgetHook` seam as the one place "issues #113/#179 attach
cumulative budget policy behind." Issue #113
(`src/live_invocation/budget.rs`'s `CumulativeBudgetLedger`) already,
completely, and correctly delivers that seam's two dimensions:

- one opaque monetary ceiling, nonrefundable, reserved-and-committed in one
  atomic call before the kernel's own dispatch;
- one absolute deadline (an *instant*, not a duration), so a resumed
  invocation cannot reset it by supplying a fresh duration;
- crash-safe resume, by folding over an already-persisted journal prefix
  rather than trusting a second durable counter;
- the distinctness of `budget_exhausted`, `deadline_exceeded`, and
  `cancelled` as three separate refusal reasons, never collapsed into one
  tag or into a provider-reported failure.

None of that is reimplemented here. `src/live_invocation/**` stays
read-only for this module: this module does not modify the kernel, the
journal, or `CumulativeBudgetLedger`, and does not invent a second monetary
or deadline seam. `ModelPolicyLedger` (below) is a *second*, independent
admission gate a caller consults before it ever builds a
`ModelInvocationRequest` and calls into `InvocationBudgetHook::reserve`. A
deployment wiring both reserves against each independently for the same
attempt: this ledger decides whether an attempt of a given *kind* (fresh,
retry, failover) and *shape* (token counts, provider) is admissible at all;
`CumulativeBudgetLedger` (or an equivalent `InvocationBudgetHook`) still
separately charges the monetary/deadline cost of the one attempt this
ledger admits.

## What #179 asks for beyond #113

Reading #179's "Required outcome" and "Implementation sequence" against
what #113 shipped:

| #179 dimension | Owned by #113? | Owned by this module |
| --- | --- | --- |
| Monetary ceiling | Yes (`CumulativeBudgetLedger`) | Not duplicated |
| Absolute deadline | Yes | Not duplicated |
| Cancellation checkpoints (model call, authorization, effect) | Yes (5 checkpoints in `kernel.rs`) | Adds a 6th: before this ledger's own `reserve_attempt`, so a cancelled attempt costs nothing on *this* ledger either |
| Maximum calls | No | `ModelBudgetLimits::max_calls`, `ModelPolicyLedger::calls_committed` |
| Maximum retries + retry-safety classification | No | `classification::AttemptOutcomeClass`, `classification::retry_is_permitted`, `ModelBudgetLimits::max_retries` |
| Maximum providers / failover, exact order, confidentiality | No | `provider_policy::ProviderPolicy`, `ModelBudgetLimits::max_providers` |
| Context/output/aggregate token ceilings | No | `ModelBudgetLimits::{max_context_tokens,max_output_tokens,max_aggregate_tokens}` |
| Effective-limit intersection (source Agent x deployment x invocation) | No | `limits::intersect` |
| Reject contradictory/zero-impossible policy before handler access | No | `limits::intersect`'s validation, refused before a `ModelPolicyLedger` can even be constructed |
| Failover is not a free retry, separately accounted, never a replay | No | Every `AttemptReservation` carries a unique, strictly increasing `ordinal` and an explicit `AttemptKind`; a failover's ordinal is never reused for the attempt it followed |

**#179 is not a duplicate of #113.** #113's scope is exactly two
dimensions (money, deadline) plus the cancellation-checkpoint completion
work; #179 additionally requires call/retry/failover/token accounting and
a retry-safety classification that #113 has no concept of at all (every
`live_invocation` kernel turn is an unconditional fresh attempt — there is
no retry or failover primitive anywhere in that module). This module adds
exactly that remaining surface, without touching #113's files.

## Effective limits: `ModelBudgetLimits` and `intersect`

`ModelBudgetLimits` is one source's declared ceiling across all eight
dimensions above. `limits::intersect(source_agent, deployment_policy,
invocation_budget) -> Result<EffectiveModelBudget, PolicyRejection>`
computes the elementwise minimum and validates it before returning:

- a negative ceiling on any dimension is `PolicyRejection::NegativeLimit`;
- an intersected `max_calls` of `0` is `PolicyRejection::ZeroImpossible` — a
  model policy that can never dispatch a single call is a contradiction,
  not a meaningful restriction, and is refused before a `ModelPolicyLedger`
  can be constructed from it at all (`ledger::ModelPolicyLedger` has no
  constructor that accepts anything but an already-validated
  `EffectiveModelBudget`).
- `max_retries == 0` or `max_providers == 0` are legal, meaningful,
  restrictive policies (no retries; no failover) and are *not* rejected.

## Retry/failover safety: `AttemptOutcomeClass`

A closed classification, distinct from
`live_invocation::model_invoke::ModelFailure` (a transport-shaped failure
taxonomy) and answering one narrower question: is retrying or failing over
after this outcome provably safe?

- `NotDispatched`, `RejectedBeforeProcessing`, `ProviderReportedRetryable`:
  safe — `retry_is_permitted` returns `true`.
- `CompletedWithResponse`, `Uncertain`: never safe — `retry_is_permitted`
  returns `false`. `Uncertain` is the *model-attempt uncertainty* case
  (the call may or may not have happened, and may or may not have billed);
  `CompletedWithResponse` is *effect-delivery certainty* the wrong
  direction (the call is known to have happened, so "retrying" it would
  not be trying the same thing again).

A value of this type is only ever constructed by trusted adapter/host code
that already knows the outcome out of band; nothing in this module decodes
one from raw provider response bytes. This is a direct instance of "model
data carries no authority": the classification that gates a retry cannot
be produced by the model whose call is being classified.

Both `AttemptKind::Retry` and `AttemptKind::Failover` require
`prior_classification` to be `Some(class)` with `retry_is_permitted(class)`
true; `AttemptKind::Fresh` requires it to be `None`. Failover is checked
against the *same* safety rule as retry — it is not a free escape hatch for
an uncertain outcome.

## Ordered, confidentiality-checked failover: `ProviderPolicy`

`ProviderPolicy` holds an ordered `Vec<ProviderSlot>`; index `0` is the
primary provider (already in use before any failover), and failover always
advances forward through the list one index at a time.
`ProviderPolicy::admit_failover(next_index, requested_id)` refuses:

- `AlternativesExhausted` — past the end of the list;
- `OutOfOrder` — the requested id is not the exact next-in-order id (a
  caller, or anything acting on model output, cannot skip ahead or invent
  an id not present at that position);
- `NotAuthorized` — the next-in-order provider exists but is not cleared
  for the task's confidentiality classification, even though it is
  correctly positioned.

`ModelPolicyLedger` calls this before admitting any `AttemptKind::Failover`
attempt, in addition to its own `max_providers` ceiling check.

## The ledger: `ModelPolicyLedger`

`reserve_attempt(cancellation, &AttemptRequest) ->
Result<AttemptReservation, AttemptRefusal>` is the single admission point.
Order of checks: cancellation first (a cancelled attempt costs nothing, not
even a call-count unit) → absolute deadline → `max_calls` → kind-specific
checks (retry-safety + `max_retries`, or failover policy + `max_providers`)
→ per-attempt context tokens → per-attempt output tokens → cumulative
aggregate tokens → cumulative cost. Every check that passes commits its
ceiling in the same call, before `Ok` is returned — there is no window
between "decided admissible" and "durably committed."

`record_outcome(AttemptUsage)` is evidence-only: it is appended to a
retained list and never adjusts any committed counter, regardless of what
it reports (including a reported zero-cost, zero-token outcome). This is
the direct analogue of `CumulativeBudgetLedger::record` never crediting a
reservation back, applied to every dimension this ledger tracks.

`ModelPolicyLedger::resume` reconstructs committed counters by folding over
an already-committed `&[AttemptReservation]` prefix, mirroring
`CumulativeBudgetLedger::resume`'s "resume from the journal, not from a
second counter" discipline.

## Planning the next request

Status: implemented in source for local hosts. Regression tests are included;
they use local fixtures only.

A host attaches a `ModelLimitGrant` with `with_model_limits` on
`ModelPolicyLedger`, `LiveModelPolicyHook` or `RetryFailoverScheduler`.
`ModelPolicyLedger::request_limits(cancellation, &ModelLimitQuery)` then
returns `ModelRequestLimits`. An approved routing profile offers the same query
for a new invocation through `ApprovedProfile::request_limits`.

| Report field | Meaning |
| --- | --- |
| `provider_*_tokens` | Host-declared provider ceiling, `Known(n)` or `Unknown`. Unknown never means unlimited. |
| `output_shares_context` | Output also counts against the provider context ceiling, so the two together must fit in it. |
| `policy_*_tokens` | Intersected per-attempt policy ceiling. The integer maximum means no policy limit. |
| `remaining_*` | Calls, aggregate tokens and estimated cost left after committed reservations. |
| `output_reservation` | Output tokens the caller asked to keep available. |
| `max_context_tokens` | Largest context that fits beside that reservation. |
| `max_output_tokens` | Largest output when the context is empty. |
| `blocked` | The refusal dispatch would return now, such as exhaustion, cancellation or a passed deadline. Both maxima are then zero. |

A query takes `&self`. It reserves nothing and constructs no adapter, so it
needs no credential, network access or spending. Names resolve exactly against
the granted provider ids, model ids and aliases. An absent name and an
unauthorized name both return `NotGranted`, an ambiguous name is refused, and
there is no listing operation. A grant may only cover providers the policy
already authorizes.

The report carries no authority. `reserve_attempt` repeats the same admission
check and also enforces known provider ceilings. Before `start`, the scheduler
checks the plan against the constructed adapter's own declared token ceilings;
this applies with or without a grant. Resuming from the same reservations,
grant, clock and cancellation state reproduces the same report.

When `ModelLimitMetadata::output_shares_context` is set, the output reservation
is subtracted from the known context ceiling, and `reserve_attempt` refuses an
attempt whose context plus output exceeds it (`context_window_tokens`).
Deployments do not say whether output has its own allowance. Approved profiles
therefore plan with a shared window, and durable dispatch refuses a larger sum
before `start`.

### Asking from source

A checked program asks with the existing [`yields`](RESUMABLE-EFFECTS-V1.md)
interaction. It includes the declarations in `REQUEST_LIMITS_DECLARATIONS` and
yields a `ModelLimitRequest` holding a provider id, model id or alias as UTF-8
`Bytes`, plus an output reservation:

```text
fn plan_context(wanted: i64, reply: i64) -> i64
    yields ModelLimitRequest -> RequestLimits
{
    let limits = yield ModelLimitRequest { name: model_name(), output_reservation: reply };
    match limits { ... }
}
```

The function suspends and gains no authority. The host answers with
`answer_source_query(&program.declarations, request, query)`, where `query`
calls `request_limits` on its own ledger, live hook or approved profile, and
then resumes the program. The answer is one `RequestLimits` case:

| Case | Meaning |
| --- | --- |
| `Known` | Both provider ceilings are known. |
| `OutputUnknown`, `ContextUnknown`, `ProviderUnknown` | The named ceiling, or both, is unknown and has no field. |
| `Blocked` | No request with this reservation is admissible now. |
| `Refused` | The query itself was refused. No limits are disclosed. |

The first four cases also carry the policy ceilings, remaining calls, tokens and
cost, and `max_context`, the largest context beside the requested reservation.
`Blocked` carries the remaining budget.

| `reason` | `Blocked` | `Refused` |
| --- | --- | --- |
| 1 | Cancelled | Invalid name encoding or negative reservation |
| 2 | Deadline passed | Not granted: absent or unauthorized |
| 3 | No calls left | Ambiguous name |
| 4 | Reservation exceeds the output policy | Granted, but not the provider a fresh attempt uses |
| 5 | Reservation exceeds a provider ceiling | Invalid host grant or deadline |
| 6 | Not enough aggregate tokens left | |
| 7 | Any other refusal | |

Resuming replays the recorded answer without repeating the query. Like the
report, that answer can be stale, and dispatch checks every limit again.

Limits of this query:

- The source interaction runs on the interpreter's resumable channel. Public
  native and Wasm emission still refuse `yields` functions.
- A function can ask once, because a request carrying `Bytes` admits one direct
  `yield`. Source queries describe a fresh attempt, not a retry or failover.
- The answer omits `max_output_tokens` and `output_shares_context`, because a
  `yields` case holds at most eight fields. `max_context` already accounts for
  a shared window.
- Provider ceilings are host declarations, not values verified with a provider.
- Token counts need the host's tokenizer. Remaining cost is reported but is not
  converted to tokens.
- `LiveModelPolicyHook::request_limits` does not query its inner work hook,
  which may still refuse.
- `ApprovedProfile::request_limits` describes a new invocation. It does not
  include reservations from a running or recovered one.

Focused checks:

```sh
cargo test --locked -p semaprax --test agent_runtime_v1 model_request_limits
cargo test --locked -p semaprax --test agent_runtime_v1 durable_policy_dispatch_binds
cargo test --locked -p semaprax --lib model_budget_policy::request_limits
```

## Tests

The original 38 tests are across `classification.rs`, `provider_policy.rs`, `limits.rs`,
and `ledger.rs` (`cargo test --locked -p semaprax --lib model_budget_policy`),
including:

- an exact zero/exact-limit/limit-plus-one boundary case for every
  dimension: `max_calls`, `max_retries`, `max_providers`,
  `max_context_tokens`, `max_output_tokens`, `max_aggregate_tokens`,
  `max_cost_micros`, and the absolute deadline instant;
- `a_failed_attempt_then_its_retry_both_spend_and_neither_is_ever_refunded`:
  the nonrefundability proof — a provider-retryable failure followed by its
  permitted retry shows committed cost and committed tokens increase
  *twice*, never restored in between;
- `a_self_reported_zero_cost_outcome_never_reopens_spent_capacity`: a
  recorded outcome claiming zero usage cannot reopen an already-exhausted
  ceiling;
- `an_uncertain_prior_outcome_never_permits_a_retry` and
  `a_completed_response_never_permits_a_retry_either`: the two unsafe
  classes are refused, each paired with a permitted-class success case
  exercising the identical code path;
- `failover_out_of_the_deployments_exact_order_is_refused` and
  `failover_to_an_unauthorized_provider_is_refused_even_if_it_is_next_in_order`:
  the ordered-policy and confidentiality checks, each with the exact
  expected/requested identifiers asserted;
- `resuming_from_a_committed_prefix_reproduces_the_same_totals_a_fresh_run_would_have_reached`:
  crash-safe resume parity.

## No live network, no real provider, no key

Every type in this module is pure, offline data. `ModelPolicyLedger`
contacts no provider and holds no credential. Tests reuse
`live_invocation::fixture::StepClock` (already public) for deterministic
time instead of a real wall clock.

## Out of scope here

Wiring `ModelPolicyLedger` into the actual `live_invocation` kernel loop,
into `AgentDeployment`, or into a real compiled proposal/HIR integration is
downstream work against the same seams `live_invocation`'s own module
documentation names (#178–#181): this module ships the policy/ledger types
and their tests, not a kernel change. `src/model_call_receipt/**` billing
reconciliation (provider invoice vs. local accounting) is a separate,
already-shipped concern this module does not touch or duplicate.

## Live generic-kernel composition

`model_budget_policy::live_hook::LiveModelPolicyHook` implements the existing
`InvocationBudgetHook`. The host supplies intersected limits, one explicitly
authorized provider, the original start instant and clock, an inner work-budget
hook, a `ModelAttemptQuoter`, and the same cancellation signal used by the run.
The duration ceiling is converted once to an absolute deadline with checked
addition; `i64::MAX` explicitly leaves latency unbounded. Deadline and cancellation
are checked both before quoting and again before reservation, and at the
kernel's existing settlement/authorization/effect boundaries.

A quote binds the exact `ModelInvocationRequest::digest()` and supplies context
and maximum-output token estimates plus estimated micro-unit cost. The host
must account for the selected tokenizer, prompt projection and maximum response;
byte counts are not silently treated as tokens. Stale, negative-cost and
overflowing quotes fail with `model_policy_invalid_quote` before reservation.
Policy ceiling refusal is `model_policy_exhausted`; deadline and cancellation
keep their existing distinct tags. Provider selection remains host-owned: the
handler and quoter must name the same deployed provider as the hook.

The policy reservation commits first, then the inner work hook reserves. If the
second gate refuses, the first conservative reservation remains spent. If it
changes the request's effective budget, `reservation_mismatch` refuses dispatch
rather than sending a request differing from its quote commitment. The hook
retains bounded read-only request/reservation pairs (at most 4096), forwards
settlement byte observations to the inner hook, and never invents actual token
usage or actual cost from those bytes.

The generic kernel makes one fresh attempt per turn, so this wrapper cannot
perform retries or provider failover. Existing standalone retry/failover policy
remains separate. The same hook must remain alive to retain model-policy
charges across subsequent in-process calls. Constructing a new hook resets its
state; generic v1 journals lack token/cost reservation fields and cannot
reconstruct it after a crash. No durable recovery or real billing claim follows
from its reservation list. Source V4/V5 priced recovery remains unchanged.

Focused `model_budget_policy::live_hook` tests execute the actual kernel until
the second dispatch is refused, verify cumulative call/token/cost charges and
journal receipt projection, reject stale quotes and cancellation before charge,
and preserve a charge after inner refusal through the original deadline.

## Adapter retry and failover scheduler

`model_budget_policy::retry::RetryFailoverScheduler::run_compiled` is the
bounded in-process route that derives the adapter envelope from the exact
`ModelInvocationRequest` and `CompiledInteractionSchema`, then drives the
SDK's actual `ProviderAdapter::start` and `poll` interface. It is constructed
only with an explicitly injected provider-id factory, adapter invocation
capability, cancellation signal, clock, effective limits and immutable
`ProviderPolicy`. It rejects grammar drift before factory creation, uses the
SDK's canonical provider-schema projection, validates the selected adapter's
declared provider profile, and bounds each attempt to 10,000 polls (or a
smaller host-supplied limit) and its declared response-byte capacity.
`AdapterAttemptPlan::for_compiled` derives the matching streaming/RawText
capability requirement and exact prompt bound from the same schema/request;
the host supplies only conservative token/cost estimates and a poll ceiling.

It reserves an ordinal before factory creation and before adapter start. Each
safe retry and each failover receives a distinct reservation and remains
charged even when a later local factory/start/backoff failure prevents a
provider dispatch. Start refusal is `RejectedBeforeProcessing`; factory and
capability refusal are `NotDispatched`. Any failure after `start` is
`Uncertain` by default. A trusted injected `FailureClassifier` may produce
`ProviderReportedRetryable` only from out-of-band provider evidence; response
bytes cannot select that class. Uncertain, deadline, cancellation, poll-bound,
and adapter-protocol failures cancel best-effort and terminate without a
retry/failover claim.

For a safe failure the scheduler first attempts the same provider as a retry.
Only an admitted retry ceiling refusal advances it to the exact next
deployment slot as `AttemptKind::Failover`; that transition is still checked
by `ModelPolicyLedger`'s ordered/confidentiality policy. Each terminal
settlement requires one `Completed` event, exactly the accumulated deltas,
non-regressing usage, and final compiled-schema decode before it is returned.
The injected
`RetryBackoff` seam is called only after that next attempt is admitted. It
allows a host to implement deterministic declared backoff while this policy
module neither sleeps nor gains ambient timing/runtime authority.

The returned `RetryFailoverRun` carries the ordered in-process reservation
trail, one terminal evidence record per charged attempt, and terminal
settlement/refusal. It is not a durable journal and cannot
recover an interrupted adapter attempt after a crash. Focused offline tests
use real SDK scripted adapters to prove a safe failure has a separately
charged retry ordinal, retry exhaustion selects the exact fallback adapter,
and an uncertain post-start timeout never constructs a fallback adapter.

## Additive generic durable policy profile v2

The generic durable retry profile is a separate `v2` policy journal. It does
not decode, reinterpret, or rewrite the frozen generic V1 journal or its
priced envelopes. A `DurablePolicyBinding` is derived only from retained
`ExecutionRevision` deployment, instance, and revision roots plus the
pre-dispatch `LiveInvocationSeed`. It rederives the interaction schema from
retained Project source and the bound definition's Proposal type. It rejects
a provider list whose length or ordered ids differs from the seed, and rejects
call, retry, failover, input-token, output-token, cost, or latency limits
above either retained source ceiling or deployment limit. Aggregate tokens are
not compared to retained provider-byte limits because they are distinct units.
Each constructed adapter must declare the exact bound provider, model, and
capability row before `start`; this is a host identity declaration, never
network, dispatch, usage, or billing proof. Checkpoint bytes carry its digest, exact
invocation identity, and the full canonical `ModelInvocationRequest`, so
recovery rejects binding, request-field, provider-order, ordinal, or bound
changes before a factory is called.

Each charged `AttemptReservation` is checkpointed as an intent before adapter
construction. Its terminal adapter result is checkpointed separately. A
crash or checkpoint failure after an intent and before its outcome leaves an
unresolved intent and recovers as `Uncertain`; it is never retried. A completed
response is replayed from bounded retained bytes without factory creation.
Only the closed safe failure classes may continue the existing scheduler, and
recovery validates chronological reservations, ordered fallback position,
limits, and nonrefundable aggregate exposure before calling the scheduler's
ledger resume path.

This local host-side profile has no provider credential, network, storage,
real-price, reconciliation, or hosted-support claim. Checkpoint integrity and
atomic replacement remain the caller-owned `CheckpointStore` contract. The
profile deliberately has no migration or cross-deployment continuation route:
a changed deployment root, instance root, provider order, policy limit, or
absolute deadline requires a separately authorized new invocation rather than
reusing an existing retry chain.

## Additive durable byte accounting v3

`run_durable_byte_policy_invocation` uses the same retry scheduler with a V3
checkpoint envelope. The envelope quotes the frozen canonical V2 journal
byte-for-byte and binds four integer byte ceilings: per-request, per-response,
cumulative input, and cumulative reserved output. The binding derives the
minimum retained source and deployment ceilings; invocation limits may only
narrow them. Byte limits are never interpreted as model-token counts.

Before constructing a journal or replaying it, the route uses the scheduler's
own bounded request projector to prove that the plan names the exact serialized
SDK envelope length and response capacity. Every attempt reserves that input
length and the entire bounded response capacity before its intent is committed
and before adapter construction. Safe retries and fallbacks are separately
charged. No successful, failed, cancelled, or unknown result refunds capacity.

The outer document is bounded to 1,048,576 bytes. Recovery validates the frozen
inner journal, reconstructs every byte reservation and observation, and compares
the complete canonical outer bytes. Changed limits, noncanonical bytes, stale
plans, and impossible observations fail before adapter construction. Terminal
responses are schema-checked and replayed without model calls. An unacknowledged
outcome leaves its durable intent uncertain; it cannot authorize redispatch.

This is host-side admission and observed-result checking. It cannot prove a
remote provider stopped sending or billing, and it grants no endpoint, model,
storage, or publication authority. V2 entry points and wire bytes remain frozen.
