//! Issue #3885: a checked program yields a typed limit query, plans from the
//! typed answer and dispatches through a local deterministic provider.

use std::cell::Cell;

use super::execution_revision::probe_capabilities;
use semaprax::agent_interaction_schema::compile_agent_interaction_schema;
use semaprax::agent_runtime::AgentCancellation;
use semaprax::hir::{self, ResolvedProgram};
use semaprax::interpreter::resumable::channel::{
    resume_sequential_channel_resumable_effect, run_sequential_channel_resumable_effect,
    SequentialChannelResumableStep,
};
use semaprax::interpreter::resumable::{ResumableChannelContinuation, ResumableChannelValue};
use semaprax::interpreter::ArgumentValue;
use semaprax::live_invocation::fixture::StepClock;
use semaprax::live_invocation::model_invoke::ModelInvocationRequest;
use semaprax::model_budget_policy::retry::ConservativeFailureClassifier;
use semaprax::model_budget_policy::{
    answer_source_query, intersect, AdapterAttemptPlan, AdapterFactoryRefusal, AttemptKind,
    AttemptRefusal, AttemptRequest, EffectiveModelBudget, ModelBudgetLimits, ModelLimitGrant,
    ModelLimitMetadata, ModelPolicyLedger, NoDelayBackoff, ProviderPolicy, ProviderSlot,
    RetryFailoverOutcome, RetryFailoverScheduler, SchedulerRefusal, REQUEST_LIMITS_DECLARATIONS,
};
use semaprax::provider_adapter_sdk::fixture_adapters::{usage, ScriptedAdapter};
use semaprax::provider_adapter_sdk::{
    AdapterEvent, AdapterInvocationCapability, AdapterPoll, AdapterSettlement, ProviderAdapter,
};

const PLAN: &str = "app.plan-context";
const MAX_STEPS: usize = 10_000;

/// Plans cautiously when the provider's context ceiling is unknown, and
/// returns a negative reason when no request may be sent.
const PLANNER: &str = r#"@id("app.fit")
fn fit(wanted: i64, limit: i64) -> i64 { if wanted > limit { limit } else { wanted } }
@id("app.plan-context")
fn plan_context(wanted: i64, reply: i64) -> i64
    yields ModelLimitRequest -> RequestLimits
{
    let limits = yield ModelLimitRequest { name: model_name(), output_reservation: reply };
    match limits {
        RequestLimits::Known { provider_context: provider_context, provider_output: provider_output, policy_context: policy_context, policy_output: policy_output, remaining_calls: remaining_calls, remaining_tokens: remaining_tokens, remaining_cost: remaining_cost, max_context: max_context } => fit(wanted, max_context),
        RequestLimits::OutputUnknown { provider_context: provider_context, policy_context: policy_context, policy_output: policy_output, remaining_calls: remaining_calls, remaining_tokens: remaining_tokens, remaining_cost: remaining_cost, max_context: max_context } => fit(wanted, max_context),
        RequestLimits::ContextUnknown { provider_output: provider_output, policy_context: policy_context, policy_output: policy_output, remaining_calls: remaining_calls, remaining_tokens: remaining_tokens, remaining_cost: remaining_cost, max_context: max_context } => fit(wanted, max_context / 2),
        RequestLimits::ProviderUnknown { policy_context: policy_context, policy_output: policy_output, remaining_calls: remaining_calls, remaining_tokens: remaining_tokens, remaining_cost: remaining_cost, max_context: max_context } => fit(wanted, max_context / 2),
        RequestLimits::Blocked { reason: reason, remaining_calls: remaining_calls, remaining_tokens: remaining_tokens, remaining_cost: remaining_cost } => 0 - reason,
        RequestLimits::Refused { reason: reason } => 0 - 100 - reason,
    }
}
@id("app.main")
fn main() -> i64 { 0 }
"#;

/// The checked planner, asking for `name`.
fn planner(name: &str) -> ResolvedProgram {
    let bytes = name
        .bytes()
        .map(|byte| format!("{byte}u8"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!(
        "module app.planning;\n{REQUEST_LIMITS_DECLARATIONS}@id(\"app.model-name\")\nfn model_name() -> Bytes {{ let name = [{bytes}]; bytes_copy(array_as_slice(name)) }}\n{PLANNER}"
    );
    let checked = semaprax::check(&source, "model-request-limits.spx").unwrap();
    hir::resolve(&checked).unwrap()
}

fn arguments(wanted: i64, reply: i64) -> [ArgumentValue; 2] {
    [ArgumentValue::Int(wanted), ArgumentValue::Int(reply)]
}

fn suspend(program: &ResolvedProgram, wanted: i64, reply: i64) -> ResumableChannelContinuation {
    let arguments = arguments(wanted, reply);
    match run_sequential_channel_resumable_effect(program, PLAN, &arguments, MAX_STEPS)
        .unwrap()
        .step
    {
        SequentialChannelResumableStep::Suspended { continuation } => continuation,
        other => panic!("the planner did not ask for limits: {other:?}"),
    }
}

fn resume(
    program: &ResolvedProgram,
    (wanted, reply): (i64, i64),
    continuation: &ResumableChannelContinuation,
    answer: &ResumableChannelValue,
) -> i64 {
    match resume_sequential_channel_resumable_effect(
        program,
        PLAN,
        &arguments(wanted, reply),
        continuation,
        answer,
        MAX_STEPS,
    )
    .unwrap()
    .step
    {
        SequentialChannelResumableStep::Completed {
            result: ArgumentValue::Int(planned),
            ..
        } => planned,
        other => panic!("the planner did not complete: {other:?}"),
    }
}

/// Runs the planner against `ledger`, returning the answered case, its
/// payloads in declared order and the planned context size.
fn plan(
    program: &ResolvedProgram,
    ledger: &ModelPolicyLedger<'_>,
    cancel: &AgentCancellation,
    wanted: i64,
    reply: i64,
) -> (String, Vec<i64>, i64) {
    let continuation = suspend(program, wanted, reply);
    let answer = answer_source_query(&program.declarations, continuation.request(), |query| {
        ledger.request_limits(cancel, query)
    })
    .unwrap();
    let planned = resume(program, (wanted, reply), &continuation, &answer);
    let ResumableChannelValue::Variant { case, fields, .. } = answer else {
        panic!("the answer is a RequestLimits case")
    };
    let fields = fields
        .into_iter()
        .map(|field| match field {
            ArgumentValue::Int(value) => value,
            other => panic!("unexpected payload {other:?}"),
        })
        .collect();
    let case = case.as_str().rsplit('.').next().unwrap().to_owned();
    (case, fields, planned)
}

fn budget(calls: u32, context: u64, output: u64, aggregate: u64) -> EffectiveModelBudget {
    let limits = ModelBudgetLimits {
        max_calls: calls,
        max_context_tokens: context,
        max_output_tokens: output,
        max_aggregate_tokens: aggregate,
        max_cost_micros: 7,
        ..ModelBudgetLimits::unbounded()
    };
    intersect(limits, limits, limits).unwrap()
}

fn policy() -> ProviderPolicy {
    ProviderPolicy::new(vec![
        ProviderSlot::authorized("local"),
        ProviderSlot::authorized("fallback"),
        ProviderSlot::unauthorized("secret"),
    ])
}

fn model(provider: &str, context: Option<u64>, output: Option<u64>) -> ModelLimitMetadata {
    ModelLimitMetadata {
        provider_id: provider.into(),
        model_id: format!("{provider}-v1"),
        aliases: vec![format!("{provider}-alias")],
        max_context_tokens: context,
        output_shares_context: false,
        max_output_tokens: output,
    }
}

fn grant(models: Vec<ModelLimitMetadata>) -> ModelLimitGrant {
    ModelLimitGrant::new(models).unwrap()
}

fn attempt(context: u64, output: u64) -> AttemptRequest {
    AttemptRequest {
        kind: AttemptKind::Fresh,
        provider_id: "local".into(),
        context_tokens: context,
        requested_output_tokens: output,
        estimated_cost_micros: 1,
        prior_classification: None,
    }
}

#[test]
fn source_distinguishes_unknown_ceilings_from_tighter_policy() {
    let program = planner("local");
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let ask = |policy_context, context, output| {
        let ledger =
            ModelPolicyLedger::new(budget(3, policy_context, 40, 90), policy(), None, &clock)
                .with_model_limits(grant(vec![model("local", context, output)]))
                .unwrap();
        let answer = plan(&program, &ledger, &cancel, 500, 20);
        assert_eq!(ledger.calls_committed(), 0, "a query reserves nothing");
        answer
    };
    // Policy context and output, remaining calls, tokens and cost, then the
    // largest context. The planner halves it when the ceiling is unknown.
    assert_eq!(
        ask(100, None, None),
        ("provider-unknown".into(), vec![100, 40, 3, 90, 7, 70], 35)
    );
    assert_eq!(
        ask(100, None, Some(200)),
        (
            "context-unknown".into(),
            vec![200, 100, 40, 3, 90, 7, 70],
            35
        )
    );
    assert_eq!(
        ask(100, Some(50), None),
        ("output-unknown".into(), vec![50, 100, 40, 3, 90, 7, 50], 50)
    );
    // The policy, not the provider, is the tighter limit here.
    assert_eq!(
        ask(30, Some(50), Some(200)),
        ("known".into(), vec![50, 200, 30, 40, 3, 90, 7, 30], 30)
    );
}

#[test]
fn source_resolves_aliases_but_cannot_discover_ungranted_models() {
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let ledger = |models| {
        ModelPolicyLedger::new(budget(3, 100, 40, 90), policy(), None, &clock)
            .with_model_limits(grant(models))
            .unwrap()
    };
    let granted = ledger(vec![
        model("local", Some(50), None),
        model("fallback", None, None),
    ]);
    let ask = |name| plan(&planner(name), &granted, &cancel, 500, 20);
    assert_eq!(ask("local-alias").2, 50);
    assert_eq!(ask("local-alias"), ask("local"));
    assert_eq!(ask("local-alias"), ask("local-v1"));

    let not_granted = ("refused".to_owned(), vec![2], -102);
    assert_eq!(ask("secret"), not_granted, "unauthorized");
    assert_eq!(ask("absent"), not_granted, "absent");
    assert_eq!(ask("fallback").2, -104, "granted but not next");
    let no_grant = ModelPolicyLedger::new(budget(3, 100, 40, 90), policy(), None, &clock);
    assert_eq!(
        plan(&planner("local"), &no_grant, &cancel, 500, 20),
        not_granted
    );

    let mut clash = model("fallback", None, None);
    clash.aliases = vec!["local-alias".into()];
    let ambiguous = ledger(vec![model("local", None, None), clash]);
    assert_eq!(
        plan(&planner("local-alias"), &ambiguous, &cancel, 500, 20).2,
        -103
    );
    // A negative reservation is refused, never wrapped into a huge one.
    assert_eq!(plan(&planner("local"), &granted, &cancel, 500, -1).2, -101);
}

#[test]
fn source_sees_exhaustion_and_cancellation_as_blocked() {
    let program = planner("local");
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let mut ledger = ModelPolicyLedger::new(budget(1, 100, 40, 90), policy(), None, &clock)
        .with_model_limits(grant(vec![model("local", None, None)]))
        .unwrap();
    assert_eq!(
        plan(&program, &ledger, &cancel, 500, 41).2,
        -4,
        "the reservation alone exceeds the output policy"
    );
    ledger.reserve_attempt(&cancel, &attempt(30, 20)).unwrap();
    assert_eq!(
        plan(&program, &ledger, &cancel, 500, 20),
        ("blocked".into(), vec![3, 0, 40, 6], -3)
    );
    cancel.cancel();
    assert_eq!(plan(&program, &ledger, &cancel, 500, 20).2, -1);
}

#[test]
fn output_reservation_counts_against_a_shared_context_window() {
    let program = planner("local");
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let ledger = |shared| {
        let mut local = model("local", Some(60), Some(30));
        local.output_shares_context = shared;
        ModelPolicyLedger::new(budget(3, 100, 70, 500), policy(), None, &clock)
            .with_model_limits(grant(vec![local]))
            .unwrap()
    };
    assert_eq!(plan(&program, &ledger(false), &cancel, 500, 20).2, 60);
    let mut shared = ledger(true);
    assert_eq!(plan(&program, &shared, &cancel, 500, 20).2, 40);
    // Dispatch enforces the same sum, so 41 + 20 does not fit in 60.
    assert_eq!(
        shared.reserve_attempt(&cancel, &attempt(41, 20)),
        Err(AttemptRefusal::ProviderTokensExceeded {
            dimension: "context_window_tokens",
            requested: 61,
            max: 60,
        })
    );
    shared.reserve_attempt(&cancel, &attempt(40, 20)).unwrap();
}

#[test]
fn replay_reuses_the_recorded_answer_and_resumed_ledgers_agree() {
    let program = planner("local-alias");
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let limits = budget(3, 100, 40, 90);
    let models = || grant(vec![model("local", Some(50), None)]);
    let mut live = ModelPolicyLedger::new(limits, policy(), None, &clock)
        .with_model_limits(models())
        .unwrap();

    let queries = Cell::new(0);
    let continuation = suspend(&program, 500, 20);
    let answer = answer_source_query(&program.declarations, continuation.request(), |query| {
        queries.set(queries.get() + 1);
        live.request_limits(&cancel, query)
    })
    .unwrap();
    assert_eq!(resume(&program, (500, 20), &continuation, &answer), 50);

    let first = live.reserve_attempt(&cancel, &attempt(50, 10)).unwrap();
    // Replay uses the recorded answer although the budget has since moved.
    assert_eq!(resume(&program, (500, 20), &continuation, &answer), 50);
    assert_eq!(queries.get(), 1);
    // The answer is bound to the arguments that asked for it.
    let changed = resume_sequential_channel_resumable_effect(
        &program,
        PLAN,
        &arguments(500, 21),
        &continuation,
        &answer,
        MAX_STEPS,
    )
    .unwrap_err();
    assert_eq!(changed[0].code, "SPX-F115");

    let recovered = ModelPolicyLedger::resume(limits, policy(), None, &clock, &[first])
        .with_model_limits(models())
        .unwrap();
    let after = plan(&program, &live, &cancel, 500, 20);
    assert_eq!(after.2, 10);
    assert_eq!(plan(&program, &recovered, &cancel, 500, 20), after);
}

#[test]
fn a_checked_plan_dispatches_locally_and_a_stale_plan_is_refused() {
    let file = crate::temp_source::write_temp(
        "module test.limits;\n\n@id(\"answer.type\")\nrecord Answer {\n    @id(\"answer.note\")\n    note: string,\n}\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    );
    let schema = compile_agent_interaction_schema(&file, "answer.type").unwrap();
    let reply = format!(
        "{{\"schema\":\"semaprax.agent-interaction-value.v1\",\"root_type_id\":\"answer.type\",\"schema_digest\":\"{}\",\"value\":{{\"fields\":{{\"answer.note\":\"ok\"}}}}}}\n",
        schema.schema().digest()
    )
    .into_bytes();
    let request = ModelInvocationRequest {
        turn: 0,
        task: vec![],
        observation: vec![],
        proposal_grammar_digest: schema.schema().digest().to_owned(),
        deployment_binding: "policy".into(),
        max_response_bytes: 4_096,
        effective_budget: 1,
    };
    let created = Cell::new(0);
    let mut factory = |provider: &str| {
        created.set(created.get() + 1);
        let adapter: Box<dyn ProviderAdapter> = Box::new(ScriptedAdapter::new(
            probe_capabilities(provider, 4_096),
            vec![
                AdapterPoll::Event(AdapterEvent::Delta(reply.clone())),
                AdapterPoll::Event(AdapterEvent::Completed),
                AdapterPoll::Settled(AdapterSettlement {
                    response_bytes: reply.clone(),
                    usage: usage(1, 1, 0),
                }),
            ],
            true,
        ));
        Ok::<_, AdapterFactoryRefusal>(adapter)
    };
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let mut scheduler = RetryFailoverScheduler::new(
        budget(3, 100, 40, 90),
        policy(),
        None,
        &clock,
        &cancel,
        AdapterInvocationCapability::grant("test"),
        &mut factory,
    )
    .unwrap()
    .with_model_limits(grant(vec![model("local", Some(50), None)]))
    .unwrap();

    let program = planner("local-alias");
    let context = plan(&program, scheduler.ledger(), &cancel, 500, 20).2;
    assert_eq!(context, 50);
    assert_eq!(created.get(), 0, "a source query constructs no adapter");

    let context = u64::try_from(context).unwrap();
    let planned = AdapterAttemptPlan::for_compiled(&schema, &request, context, 20, 1, 4).unwrap();
    let (mut classifier, mut backoff) = (ConservativeFailureClassifier, NoDelayBackoff);
    let sent = scheduler.run_compiled(&schema, &request, &planned, &mut classifier, &mut backoff);
    assert!(
        matches!(&sent.outcome, RetryFailoverOutcome::Settled { reservation, .. }
            if reservation.reserved_context_tokens == 50 && reservation.reserved_output_tokens == 20),
        "{:?}",
        sent.outcome
    );
    assert_eq!(created.get(), 1);

    // The first report carries no authority after the budget has moved.
    let stale = scheduler.run_compiled(&schema, &request, &planned, &mut classifier, &mut backoff);
    assert_eq!(
        stale.outcome,
        RetryFailoverOutcome::Refused {
            reservation: None,
            refusal: SchedulerRefusal::Policy(AttemptRefusal::AggregateTokensExhausted {
                requested: 70,
                remaining: 20,
            }),
        }
    );
    assert_eq!(created.get(), 1, "a refused plan constructs no adapter");

    // Asking again lets the same program replan inside what is left.
    assert_eq!(plan(&program, scheduler.ledger(), &cancel, 500, 5).2, 15);
    assert_eq!(plan(&program, scheduler.ledger(), &cancel, 500, 21).2, -6);
}
