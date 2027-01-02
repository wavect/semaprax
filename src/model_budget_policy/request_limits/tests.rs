use super::*;
use crate::agent_interaction_schema::compile_agent_interaction_schema;
use crate::live_invocation::fixture::StepClock;
use crate::live_invocation::model_invoke::ModelInvocationRequest;
use crate::model_budget_policy::retry::ConservativeFailureClassifier;
use crate::model_budget_policy::{
    intersect, AdapterAttemptPlan, AdapterAttemptResult, AdapterFactoryRefusal,
    EffectiveModelBudget, ModelBudgetLimits, NoDelayBackoff, ProviderSlot, RetryFailoverScheduler,
    SchedulerRefusal,
};
use crate::provider_adapter_sdk::fixture_adapters::{base_capabilities, PanicsOnStartAdapter};
use crate::provider_adapter_sdk::{AdapterInvocationCapability, ProviderAdapter};

fn budget(calls: u32, context: u64, output: u64, aggregate: u64) -> EffectiveModelBudget {
    let limits = ModelBudgetLimits {
        max_calls: calls,
        max_context_tokens: context,
        max_output_tokens: output,
        max_aggregate_tokens: aggregate,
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

fn grant(context: Option<u64>, output: Option<u64>) -> ModelLimitGrant {
    ModelLimitGrant::new(vec![
        model("local", context, output),
        model("fallback", None, None),
    ])
    .unwrap()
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
fn unknown_provider_ceiling_and_tighter_policy_stay_distinct() {
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let query = ModelLimitQuery::fresh("local-alias", 20);
    let ledger = |context, output| {
        ModelPolicyLedger::new(budget(3, 100, 40, 90), policy(), None, &clock)
            .with_model_limits(grant(context, output))
            .unwrap()
    };
    let unknown = ledger(None, None).request_limits(&cancel, &query).unwrap();
    assert_eq!(unknown.provider_id, "local");
    assert_eq!(unknown.model_id, "local-v1");
    assert_eq!(unknown.provider_context_tokens, ProviderCeiling::Unknown);
    assert_eq!(unknown.policy_context_tokens, 100);
    assert_eq!(unknown.remaining_aggregate_tokens, 90);
    assert_eq!(unknown.output_reservation, 20);
    assert_eq!(unknown.max_context_tokens, 70);
    assert_eq!(unknown.max_output_tokens, 40);

    let known = ledger(Some(50), Some(200));
    let report = known.request_limits(&cancel, &query).unwrap();
    assert_eq!(report.provider_output_tokens, ProviderCeiling::Known(200));
    assert_eq!(
        (report.max_context_tokens, report.max_output_tokens),
        (50, 40)
    );
    assert_eq!(known.calls_committed(), 0);
}

#[test]
fn names_resolve_exactly_and_ungranted_names_are_indistinguishable() {
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let new = || ModelPolicyLedger::new(budget(3, 100, 40, 90), policy(), None, &clock);
    let ask = |ledger: &ModelPolicyLedger<'_>, name: &str| {
        ledger.request_limits(&cancel, &ModelLimitQuery::fresh(name, 0))
    };
    assert_eq!(ask(&new(), "local"), Err(ModelLimitRefusal::NotGranted));
    let ledger = new().with_model_limits(grant(None, None)).unwrap();
    assert_eq!(ask(&ledger, "local"), ask(&ledger, "local-v1"));
    assert_eq!(ask(&ledger, "local"), ask(&ledger, "local-alias"));
    assert_eq!(ask(&ledger, "secret"), Err(ModelLimitRefusal::NotGranted));
    assert_eq!(ask(&ledger, "absent"), Err(ModelLimitRefusal::NotGranted));
    assert_eq!(
        ask(&ledger, "fallback"),
        Err(ModelLimitRefusal::NotSelectable)
    );

    let secret = ModelLimitGrant::new(vec![model("secret", None, None)]).unwrap();
    assert_eq!(
        new().with_model_limits(secret).err(),
        Some(ModelLimitRefusal::NotGranted)
    );
    let mut shared = model("fallback", None, None);
    shared.aliases = vec!["local-alias".into()];
    let shared = ModelLimitGrant::new(vec![model("local", None, None), shared]).unwrap();
    let ledger = new().with_model_limits(shared).unwrap();
    assert_eq!(
        ask(&ledger, "local-alias"),
        Err(ModelLimitRefusal::AmbiguousName)
    );
}

#[test]
fn dispatch_rechecks_and_replayed_reservations_reproduce_the_report() {
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let limits = budget(2, 100, 40, 90);
    let query = ModelLimitQuery::fresh("local", 10);
    let mut ledger = ModelPolicyLedger::new(limits, policy(), None, &clock)
        .with_model_limits(grant(Some(50), None))
        .unwrap();
    assert!(matches!(
        ledger.reserve_attempt(&cancel, &attempt(51, 10)),
        Err(AttemptRefusal::ProviderTokensExceeded {
            dimension: "context_tokens",
            requested: 51,
            max: 50
        })
    ));
    let stale = ledger.request_limits(&cancel, &query).unwrap();
    assert_eq!(stale.max_context_tokens, 50);
    let first = ledger.reserve_attempt(&cancel, &attempt(50, 10)).unwrap();
    // The earlier report carries no authority after the budget has moved.
    assert!(matches!(
        ledger.reserve_attempt(&cancel, &attempt(stale.max_context_tokens, 10)),
        Err(AttemptRefusal::AggregateTokensExhausted { .. })
    ));
    let live = ledger.request_limits(&cancel, &query).unwrap();
    assert_eq!((live.remaining_calls, live.max_context_tokens), (1, 20));
    let replayed =
        ModelPolicyLedger::resume(limits, policy(), None, &clock, std::slice::from_ref(&first))
            .with_model_limits(grant(Some(50), None))
            .unwrap();
    assert_eq!(replayed.request_limits(&cancel, &query), Ok(live));

    ledger.reserve_attempt(&cancel, &attempt(20, 10)).unwrap();
    let spent = ledger.request_limits(&cancel, &query).unwrap();
    assert_eq!(
        spent.blocked,
        Some(AttemptRefusal::CallsExhausted { max_calls: 2 })
    );
    assert_eq!((spent.max_context_tokens, spent.max_output_tokens), (0, 0));
    cancel.cancel();
    let cancelled = ledger.request_limits(&cancel, &query).unwrap();
    assert_eq!(cancelled.blocked, Some(AttemptRefusal::Cancelled));
}

#[test]
fn a_tighter_local_provider_is_refused_before_start() {
    let path = std::env::temp_dir().join(format!(
        "semaprax-request-limits-{}.spx",
        std::process::id()
    ));
    std::fs::write(
        &path,
        "module test.limits;\n\n@id(\"answer.type\")\nrecord Answer {\n    @id(\"answer.note\")\n    note: string,\n}\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    )
    .unwrap();
    let schema = compile_agent_interaction_schema(&path, "answer.type");
    std::fs::remove_file(path).unwrap();
    let schema = schema.unwrap();
    let request = ModelInvocationRequest {
        turn: 0,
        task: vec![],
        observation: vec![],
        proposal_grammar_digest: schema.schema().digest().to_owned(),
        deployment_binding: "policy".into(),
        max_response_bytes: 4_096,
        effective_budget: 1,
    };
    let created = std::cell::Cell::new(0);
    let mut factory = |provider: &str| {
        created.set(created.get() + 1);
        let mut capabilities = base_capabilities(provider, true);
        capabilities.provider_profile = provider.to_owned();
        capabilities.max_context_tokens = 8;
        let adapter: Box<dyn ProviderAdapter> = Box::new(PanicsOnStartAdapter::new(capabilities));
        Ok::<_, AdapterFactoryRefusal>(adapter)
    };
    let clock = StepClock::new(0);
    let cancel = AgentCancellation::new();
    let mut scheduler = RetryFailoverScheduler::new(
        budget(1, 100, 40, 90),
        policy(),
        None,
        &clock,
        &cancel,
        AdapterInvocationCapability::grant("test"),
        &mut factory,
    )
    .unwrap()
    .with_model_limits(grant(None, None))
    .unwrap();
    let report = scheduler
        .ledger()
        .request_limits(&cancel, &ModelLimitQuery::fresh("local", 2))
        .unwrap();
    assert_eq!(report.provider_context_tokens, ProviderCeiling::Unknown);
    assert_eq!(created.get(), 0, "a query constructs no adapter");
    let plan = AdapterAttemptPlan::for_compiled(&schema, &request, 9, 2, 0, 4).unwrap();
    let run = scheduler.run_compiled(
        &schema,
        &request,
        &plan,
        &mut ConservativeFailureClassifier,
        &mut NoDelayBackoff,
    );
    assert_eq!(created.get(), 1);
    assert!(matches!(
        &run.evidence[0].result,
        AdapterAttemptResult::Failed {
            classification: AttemptOutcomeClass::NotDispatched,
            refusal: Some(SchedulerRefusal::ProviderTokenCeiling {
                dimension: "context_tokens",
                requested: 9,
                max: 8
            }),
            ..
        }
    ));
}
