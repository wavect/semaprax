//! Direct Runtime v2 consumption of the ordinary streaming source adapter.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use semaprax::agent_deployment::migrate_agent_definition_v1;
use semaprax::agent_lifecycle::iterative::effects::EffectBudget;
use semaprax::agent_lifecycle::iterative::{
    compile_source_agent_lifecycle_v2, IterativeBudget, IterativeStatus,
};
use semaprax::agent_lifecycle::LifecycleTask;
use semaprax::agent_runtime::AgentCancellation;
use semaprax::agent_runtime_v2::{bind_agent_runtime_v2_live, SourceModelAdapterIdentity};
use semaprax::execution_revision::ProgramRootRef;
use semaprax::live_invocation::fixture::StepClock;
use semaprax::model_budget_policy::{ModelAttemptQuote, ModelBudgetLimits};
use semaprax::project::with_authenticated_project;
use semaprax::provider_adapter_sdk::fixture_adapters::{
    usage, ScriptedAdapter, ScriptedStreamingAdapter,
};
use semaprax::provider_adapter_sdk::{
    AdapterCapabilities, AdapterEvent, AdapterInvocationCapability, AdapterPoll, AdapterRefusal,
    AdapterSettlement, CancellationSemantics, EndpointPolicy, ProviderAdapter,
    SourceAdapterFactory, SourceModelAttemptQuoter, StreamingSourceProposalAdapter,
    StructuredOutputMode, TokenAccountingSource,
};

use super::{operations, typed_fixture, Handler};

fn bind(
    project: std::sync::Arc<semaprax::project::ProjectRevision>,
    root: &semaprax::project::ProgramRoot,
) -> Result<semaprax::agent_runtime_v2::AgentRuntimeV2, Vec<semaprax::diagnostic::Diagnostic>> {
    let (_, deployment) = migrate_agent_definition_v1(
        project.agent_definitions()[0]
            .definition()
            .canonical_source(),
        "fixture.streaming.runtime",
    )?;
    bind_agent_runtime_v2_live(
        project,
        ProgramRootRef::V1(root),
        root.program_root_digest(),
        "src/app.spx",
        "fixture.agent",
        "fixture.agent.type.step",
        "fixture.agent.type.proposal.sequence",
        operations(),
        &deployment,
        LifecycleTask {
            objective: b"streamed typed task".to_vec(),
            budget: 12,
        },
        IterativeBudget::default(),
        EffectBudget {
            max_calls: 3,
            max_argument_bytes: 4096,
            max_result_bytes: 4096,
            max_total_bytes: 8192,
        },
    )
}

fn make_factory(documents: Vec<String>) -> impl SourceAdapterFactory {
    let documents = RefCell::new(VecDeque::from(documents));
    move || {
        let document = documents
            .borrow_mut()
            .pop_front()
            .expect("one fresh adapter per attempted source proposal");
        Box::new(ScriptedStreamingAdapter::new(
            document
                .as_bytes()
                .chunks(5)
                .map(ToOwned::to_owned)
                .collect(),
            document.into_bytes(),
            usage(1, 1, 1),
            true,
        )) as Box<dyn ProviderAdapter>
    }
}

fn streaming_capabilities() -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_identity: "direct-runtime-hostile".to_owned(),
        adapter_version: "1".to_owned(),
        provider_profile: "fixture".to_owned(),
        structured_output_modes: vec![StructuredOutputMode::RawText],
        supports_streaming: true,
        token_accounting_source: TokenAccountingSource::LocalEstimate,
        cancellation_semantics: CancellationSemantics::BestEffortRequestStop,
        retryable_failure_classes: vec![],
        endpoint_policy: EndpointPolicy::HostInjected,
        max_request_bytes: 65_536,
        max_response_bytes: 65_536,
        max_context_tokens: 8192,
        max_output_tokens: 2048,
    }
}

struct ExactPolicyQuoter;

impl SourceModelAttemptQuoter for ExactPolicyQuoter {
    fn quote(
        &mut self,
        request: &semaprax::provider_adapter_sdk::AdapterRequest,
        binding: &semaprax::agent_runtime_v2::SourceModelBinding,
    ) -> Result<ModelAttemptQuote, semaprax::live_invocation::model_invoke::BudgetRefusal> {
        Ok(ModelAttemptQuote {
            request_digest: binding.request_digest(&request.request_bytes),
            context_tokens: 1,
            output_tokens: 1,
            estimated_cost_micros: 0,
        })
    }
}

struct BadDigestQuoter;

impl SourceModelAttemptQuoter for BadDigestQuoter {
    fn quote(
        &mut self,
        _request: &semaprax::provider_adapter_sdk::AdapterRequest,
        _binding: &semaprax::agent_runtime_v2::SourceModelBinding,
    ) -> Result<ModelAttemptQuote, semaprax::live_invocation::model_invoke::BudgetRefusal> {
        Ok(ModelAttemptQuote {
            request_digest: "sha256:wrong-request".to_owned(),
            context_tokens: 1,
            output_tokens: 1,
            estimated_cost_micros: 0,
        })
    }
}

struct CountingStreamingAdapter {
    inner: ScriptedStreamingAdapter,
    starts: Rc<Cell<usize>>,
}

impl ProviderAdapter for CountingStreamingAdapter {
    fn capabilities(&self) -> &AdapterCapabilities {
        self.inner.capabilities()
    }

    fn start(
        &mut self,
        capability: &AdapterInvocationCapability,
        request: &semaprax::provider_adapter_sdk::AdapterRequest,
    ) -> Result<(), AdapterRefusal> {
        self.starts.set(self.starts.get() + 1);
        self.inner.start(capability, request)
    }

    fn poll(&mut self) -> AdapterPoll {
        self.inner.poll()
    }

    fn cancel(&mut self, reason: &str) {
        self.inner.cancel(reason);
    }
}

fn counted_factory(
    documents: Vec<String>,
    constructions: Rc<Cell<usize>>,
    starts: Rc<Cell<usize>>,
) -> impl SourceAdapterFactory {
    let documents = RefCell::new(VecDeque::from(documents));
    move || {
        constructions.set(constructions.get() + 1);
        let document = documents
            .borrow_mut()
            .pop_front()
            .expect("one fresh adapter per attempted source proposal");
        Box::new(CountingStreamingAdapter {
            inner: ScriptedStreamingAdapter::new(
                document
                    .as_bytes()
                    .chunks(5)
                    .map(ToOwned::to_owned)
                    .collect(),
                document.into_bytes(),
                usage(1, 1, 1),
                true,
            ),
            starts: Rc::clone(&starts),
        }) as Box<dyn ProviderAdapter>
    }
}

fn mismatch_factory(document: String) -> impl SourceAdapterFactory {
    move || {
        Box::new(ScriptedAdapter::new(
            streaming_capabilities(),
            vec![
                AdapterPoll::Event(AdapterEvent::Delta(document.as_bytes().to_vec())),
                AdapterPoll::Event(AdapterEvent::Completed),
                AdapterPoll::Settled(AdapterSettlement {
                    response_bytes: b"different-settlement".to_vec(),
                    usage: usage(1, 1, 1),
                }),
            ],
            true,
        )) as Box<dyn ProviderAdapter>
    }
}

#[test]
fn direct_runtime_v2_streams_checked_source_proposals_before_effect_authorization() {
    let fixture = typed_fixture();
    // The policy-enabled success run reports cost 1 per call; give its
    // source policy explicit room for all three nonrefundable observations.
    let path = fixture.0.join("src/app.spx");
    let source = std::fs::read_to_string(&path).unwrap();
    let priced = source.replace(
        r#"\"max_usd_microunits\":0"#,
        r#"\"max_usd_microunits\":10"#,
    );
    assert_ne!(priced, source);
    std::fs::write(&path, priced).unwrap();
    with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        let project = snapshot.retain_revision();
        let root = project.program_root()?;
        let runtime = bind(project.clone(), &root)?;
        let retained_source = &project.sources()[0];
        let compiled = compile_source_agent_lifecycle_v2(
            retained_source.source(),
            retained_source.path(),
            "fixture.agent",
            "fixture.agent.type.step",
        )?;
        let schema = compiled.proposal_schema();
        assert_eq!(
            schema.schema().digest(),
            runtime.proposal_schema().schema().digest()
        );
        assert_eq!(
            schema.source_revision(),
            runtime.proposal_schema().source_revision()
        );
        let documents = ["0", "1", "0"]
            .into_iter()
            .map(|sequence| {
                crate::agent_lifecycle_v1::proposal(schema.schema().digest(), "5", false, sequence)
            })
            .collect();
        let mut adapter_factory = make_factory(documents);
        let binding = runtime.source_model_binding(SourceModelAdapterIdentity {
            provider_id: "fake.local".to_owned(),
            model_id: "fake-basic".to_owned(),
            adapter_identity: "scripted-streaming-adapter".to_owned(),
            adapter_version: "1.0.0".to_owned(),
            provider_profile: "fixture".to_owned(),
        })?;
        let cancellation = AgentCancellation::new();
        let clock = StepClock::new(0);
        let policy =
            runtime.source_model_policy_binding(&binding, ModelBudgetLimits::unbounded())?;
        let mut quoter = ExactPolicyQuoter;
        let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
            &mut adapter_factory,
            AdapterInvocationCapability::grant("offline direct-runtime fixture"),
            schema,
            binding.clone(),
            binding.invocation_capability(),
            policy,
            &mut quoter,
            &cancellation,
            &clock,
            0,
        )?;
        let mut handler = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        let evidence = runtime
            .run_live_bound_model(&mut source, &mut handler, &cancellation)
            .map_err(|failure| failure.diagnostics().to_vec())?;
        assert_eq!(
            evidence.run().lifecycle().status(),
            IterativeStatus::Complete
        );
        assert_eq!(
            handler.calls,
            ["fixture.read", "fixture.read.second", "fixture.read"]
        );
        assert_eq!(evidence.model_evidence().attempts().len(), 3);
        assert_eq!(
            evidence.model_evidence().attempts()[0].terminal(),
            "admitted"
        );
        assert_eq!(
            evidence.model_evidence().attempts()[0]
                .reservation()
                .expect("policy reservation")
                .ordinal(),
            0
        );
        let admitted_root = evidence.evidence_root().digest().to_owned();

        // The same scripted response bytes cannot be joined to a substituted
        // host adapter label: the retained binding digest changes the v4 root
        // and the adapter never starts under the wrong label.
        let substituted = bind(snapshot.retain_revision(), &root)?;
        let substituted_binding = substituted.source_model_binding(SourceModelAdapterIdentity {
            provider_id: "fake.local".to_owned(),
            model_id: "fake-basic".to_owned(),
            adapter_identity: "substituted-streaming-adapter".to_owned(),
            adapter_version: "1.0.0".to_owned(),
            provider_profile: "fixture".to_owned(),
        })?;
        let document =
            crate::agent_lifecycle_v1::proposal(schema.schema().digest(), "5", false, "0");
        let mut adapter_factory = make_factory(vec![document]);
        let mut source = StreamingSourceProposalAdapter::new_bound(
            &mut adapter_factory,
            AdapterInvocationCapability::grant("offline substituted fixture"),
            schema,
            substituted_binding.clone(),
            substituted_binding.invocation_capability(),
        )?;
        let mut never = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        let substitution =
            substituted.run_live_bound_model(&mut source, &mut never, &AgentCancellation::new());
        assert!(substitution.is_err());
        let substitution = substitution.err().expect("substitution is refused");
        assert_eq!(substitution.model_evidence().attempts().len(), 1);
        assert_ne!(substitution.evidence_root().digest(), admitted_root);
        assert!(never.calls.is_empty());

        // A source with an earlier attempt cannot carry that evidence into a
        // new invocation, and the refusal does not add another observation.
        let reused = bind(snapshot.retain_revision(), &root)?;
        let reuse = reused.run_live_bound_model(&mut source, &mut never, &AgentCancellation::new());
        assert!(reuse.is_err());
        let reuse = reuse.err().expect("reused source is refused");
        assert!(reuse.model_evidence().attempts().is_empty());
        assert_eq!(source.model_evidence().attempts().len(), 1);

        let hostile = bind(snapshot.retain_revision(), &root)?;
        let mut adapter_factory = make_factory(vec!["!".to_owned()]);
        let mut source = StreamingSourceProposalAdapter::new(
            &mut adapter_factory,
            AdapterInvocationCapability::grant("offline hostile fixture"),
            schema,
        );
        let mut never = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        assert!(hostile
            .run_live(&mut source, &mut never, &AgentCancellation::new())
            .is_err());
        assert!(never.calls.is_empty());

        let cancelled = bind(snapshot.retain_revision(), &root)?;
        let constructed = std::rc::Rc::new(Cell::new(false));
        let observed = std::rc::Rc::clone(&constructed);
        let mut adapter_factory = move || -> Box<dyn ProviderAdapter> {
            observed.set(true);
            panic!("a pre-cancelled runtime must not construct an adapter")
        };
        let cancellation = AgentCancellation::new();
        cancellation.cancel();
        let mut source = StreamingSourceProposalAdapter::new(
            &mut adapter_factory,
            AdapterInvocationCapability::grant("offline cancellation fixture"),
            schema,
        )
        .with_cancellation(&cancellation);
        let mut never = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        let cancelled = cancelled.run_live(&mut source, &mut never, &cancellation)?;
        assert_eq!(
            cancelled.run().lifecycle().status(),
            IterativeStatus::Cancelled
        );
        drop(source);
        assert!(!constructed.get());
        assert!(never.calls.is_empty());

        let mismatch = bind(snapshot.retain_revision(), &root)?;
        let document =
            crate::agent_lifecycle_v1::proposal(schema.schema().digest(), "5", false, "0");
        let mut adapter_factory = mismatch_factory(document);
        let mut source = StreamingSourceProposalAdapter::new(
            &mut adapter_factory,
            AdapterInvocationCapability::grant("offline mismatch fixture"),
            schema,
        );
        let mut never = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        assert!(mismatch
            .run_live(&mut source, &mut never, &AgentCancellation::new())
            .is_err());
        assert!(never.calls.is_empty());
        Ok(())
    })
    .unwrap();
}

#[test]
fn bound_model_policy_refuses_before_factory_and_keeps_prior_reservations() {
    let fixture = typed_fixture();
    with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        let project = snapshot.retain_revision();
        let root = project.program_root()?;
        let compiled = compile_source_agent_lifecycle_v2(
            project.sources()[0].source(),
            project.sources()[0].path(),
            "fixture.agent",
            "fixture.agent.type.step",
        )?;
        let schema = compiled.proposal_schema();
        let identity = || SourceModelAdapterIdentity {
            provider_id: "fake.local".to_owned(),
            model_id: "fake-basic".to_owned(),
            adapter_identity: "scripted-streaming-adapter".to_owned(),
            adapter_version: "1.0.0".to_owned(),
            provider_profile: "fixture".to_owned(),
        };
        let document = |sequence| {
            crate::agent_lifecycle_v1::proposal(schema.schema().digest(), "5", false, sequence)
        };

        // A quote for different request bytes must never construct or start
        // a provider adapter.
        let runtime = bind(project.clone(), &root)?;
        let binding = runtime.source_model_binding(identity())?;
        let policy =
            runtime.source_model_policy_binding(&binding, ModelBudgetLimits::unbounded())?;
        let constructions = Rc::new(Cell::new(0));
        let starts = Rc::new(Cell::new(0));
        let mut factory = counted_factory(
            vec![document("0")],
            Rc::clone(&constructions),
            Rc::clone(&starts),
        );
        let cancellation = AgentCancellation::new();
        let clock = StepClock::new(0);
        let mut quoter = BadDigestQuoter;
        let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
            &mut factory,
            AdapterInvocationCapability::grant("bad quote fixture"),
            schema,
            binding.clone(),
            binding.invocation_capability(),
            policy,
            &mut quoter,
            &cancellation,
            &clock,
            0,
        )?;
        let mut handler = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        let result = runtime.run_live_bound_model(&mut source, &mut handler, &cancellation);
        assert!(result.is_err());
        let failure = result.err().expect("mismatched quote is refused");
        assert_eq!(constructions.get(), 0);
        assert_eq!(starts.get(), 0);
        assert_eq!(failure.model_evidence().attempts().len(), 1);
        assert_eq!(
            failure.model_evidence().attempts()[0].terminal(),
            "policy_quote_refused"
        );

        // Invocation policy can narrow an otherwise admitted selected model
        // to no context tokens; reserve then refuses before construction.
        let runtime = bind(project.clone(), &root)?;
        let binding = runtime.source_model_binding(identity())?;
        let mut narrowed = ModelBudgetLimits::unbounded();
        narrowed.max_context_tokens = 0;
        narrowed.max_aggregate_tokens = 0;
        let policy = runtime.source_model_policy_binding(&binding, narrowed)?;
        let constructions = Rc::new(Cell::new(0));
        let starts = Rc::new(Cell::new(0));
        let mut factory = counted_factory(
            vec![document("0")],
            Rc::clone(&constructions),
            Rc::clone(&starts),
        );
        let cancellation = AgentCancellation::new();
        let clock = StepClock::new(0);
        let mut quoter = ExactPolicyQuoter;
        let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
            &mut factory,
            AdapterInvocationCapability::grant("narrowed quote fixture"),
            schema,
            binding.clone(),
            binding.invocation_capability(),
            policy,
            &mut quoter,
            &cancellation,
            &clock,
            0,
        )?;
        let mut handler = Handler {
            calls: Vec::new(),
            wrong: false,
        };
        let result = runtime.run_live_bound_model(&mut source, &mut handler, &cancellation);
        assert!(result.is_err());
        let failure = result.err().expect("narrowed token ceiling is refused");
        assert_eq!(constructions.get(), 0);
        assert_eq!(starts.get(), 0);
        assert_eq!(
            failure.model_evidence().attempts()[0].terminal(),
            "policy_reservation_refused"
        );

        // The first attempt's reservation remains spent. The second source
        // attempt is refused before adapter construction rather than refunded.
        for observed_overage in [false, true] {
            let runtime = bind(project.clone(), &root)?;
            let binding = runtime.source_model_binding(identity())?;
            let mut one_call = ModelBudgetLimits::unbounded();
            if observed_overage {
                // A zero quote is followed by one observed micro-unit. The
                // resulting overage must prevent the second model dispatch.
                one_call.max_cost_micros = 0;
            } else {
                one_call.max_calls = 1;
            }
            let policy = runtime.source_model_policy_binding(&binding, one_call)?;
            let constructions = Rc::new(Cell::new(0));
            let starts = Rc::new(Cell::new(0));
            let mut factory = counted_factory(
                vec![document("0"), document("1")],
                Rc::clone(&constructions),
                Rc::clone(&starts),
            );
            let cancellation = AgentCancellation::new();
            let clock = StepClock::new(0);
            let mut quoter = ExactPolicyQuoter;
            let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
                &mut factory,
                AdapterInvocationCapability::grant("one attempt fixture"),
                schema,
                binding.clone(),
                binding.invocation_capability(),
                policy,
                &mut quoter,
                &cancellation,
                &clock,
                0,
            )?;
            let mut handler = Handler {
                calls: Vec::new(),
                wrong: false,
            };
            let result = runtime.run_live_bound_model(&mut source, &mut handler, &cancellation);
            assert!(result.is_err());
            let failure = result.err().expect("second attempt must remain charged");
            assert_eq!(constructions.get(), 1);
            assert_eq!(starts.get(), 1);
            assert_eq!(failure.model_evidence().attempts().len(), 2);
            assert_eq!(
                failure.model_evidence().attempts()[0]
                    .reservation()
                    .unwrap()
                    .ordinal(),
                0
            );
            assert_eq!(
                failure.model_evidence().attempts()[1].terminal(),
                "policy_reservation_refused"
            );
            assert!(failure.model_evidence().attempts()[1]
                .reservation()
                .is_none());
        }
        Ok(())
    })
    .unwrap();
}

/// The capability set an adapter must announce to satisfy the deployment
/// binding built from `identity()` below. Each refusal case below copies this
/// and varies exactly one pinned field.
fn bound_capabilities() -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_identity: "scripted-streaming-adapter".to_owned(),
        adapter_version: "1.0.0".to_owned(),
        provider_profile: "fixture".to_owned(),
        structured_output_modes: vec![StructuredOutputMode::RawText],
        supports_streaming: true,
        token_accounting_source: TokenAccountingSource::LocalEstimate,
        cancellation_semantics: CancellationSemantics::BestEffortRequestStop,
        retryable_failure_classes: vec![],
        endpoint_policy: EndpointPolicy::HostInjected,
        max_request_bytes: 65_536,
        max_response_bytes: 65_536,
        max_context_tokens: 8192,
        max_output_tokens: 2048,
    }
}

/// An adapter that streams the admitted document correctly but announces a
/// different label than the one the deployment pinned.
struct RelabelledStreamingAdapter {
    capabilities: AdapterCapabilities,
    inner: ScriptedStreamingAdapter,
    starts: Rc<Cell<usize>>,
}

impl ProviderAdapter for RelabelledStreamingAdapter {
    fn capabilities(&self) -> &AdapterCapabilities {
        &self.capabilities
    }

    fn start(
        &mut self,
        capability: &AdapterInvocationCapability,
        request: &semaprax::provider_adapter_sdk::AdapterRequest,
    ) -> Result<(), AdapterRefusal> {
        self.starts.set(self.starts.get() + 1);
        self.inner.start(capability, request)
    }

    fn poll(&mut self) -> AdapterPoll {
        self.inner.poll()
    }

    fn cancel(&mut self, reason: &str) {
        self.inner.cancel(reason);
    }
}

fn relabelled_factory(
    document: String,
    capabilities: AdapterCapabilities,
    constructions: Rc<Cell<usize>>,
    starts: Rc<Cell<usize>>,
) -> impl SourceAdapterFactory {
    let document = RefCell::new(Some(document));
    move || {
        constructions.set(constructions.get() + 1);
        let document = document
            .borrow_mut()
            .take()
            .expect("one fresh adapter per attempted source proposal");
        Box::new(RelabelledStreamingAdapter {
            capabilities: capabilities.clone(),
            inner: ScriptedStreamingAdapter::new(
                document
                    .as_bytes()
                    .chunks(5)
                    .map(ToOwned::to_owned)
                    .collect(),
                document.into_bytes(),
                usage(1, 1, 1),
                true,
            ),
            starts: Rc::clone(&starts),
        }) as Box<dyn ProviderAdapter>
    }
}

/// A deployment pins an exact `(adapter_identity, adapter_version,
/// provider_profile)` triple. A host that substitutes a differently labelled
/// adapter must be refused after construction and strictly before `start`,
/// even when that adapter would negotiate every required capability and return
/// the correct document: otherwise provider work could be performed, and
/// billed, under a label the deployment never authorized.
///
/// Each pinned field is varied on its own so that dropping any one of them
/// from the comparison fails here rather than silently admitting an
/// unauthorized provider.
#[test]
fn a_relabelled_adapter_is_refused_before_start_on_every_pinned_field() {
    let fixture = typed_fixture();
    with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        let project = snapshot.retain_revision();
        let root = project.program_root()?;
        let compiled = compile_source_agent_lifecycle_v2(
            project.sources()[0].source(),
            project.sources()[0].path(),
            "fixture.agent",
            "fixture.agent.type.step",
        )?;
        let schema = compiled.proposal_schema();
        let identity = || SourceModelAdapterIdentity {
            provider_id: "fake.local".to_owned(),
            model_id: "fake-basic".to_owned(),
            adapter_identity: "scripted-streaming-adapter".to_owned(),
            adapter_version: "1.0.0".to_owned(),
            provider_profile: "fixture".to_owned(),
        };
        let document =
            crate::agent_lifecycle_v1::proposal(schema.schema().digest(), "5", false, "0");

        let mut wrong_identity = bound_capabilities();
        wrong_identity.adapter_identity = "substituted-streaming-adapter".to_owned();
        let mut wrong_version = bound_capabilities();
        wrong_version.adapter_version = "2.0.0".to_owned();
        let mut wrong_profile = bound_capabilities();
        wrong_profile.provider_profile = "production".to_owned();

        for (field, capabilities) in [
            ("adapter_identity", wrong_identity),
            ("adapter_version", wrong_version),
            ("provider_profile", wrong_profile),
        ] {
            let runtime = bind(project.clone(), &root)?;
            let binding = runtime.source_model_binding(identity())?;
            let policy =
                runtime.source_model_policy_binding(&binding, ModelBudgetLimits::unbounded())?;
            let constructions = Rc::new(Cell::new(0));
            let starts = Rc::new(Cell::new(0));
            let mut factory = relabelled_factory(
                document.clone(),
                capabilities,
                Rc::clone(&constructions),
                Rc::clone(&starts),
            );
            let cancellation = AgentCancellation::new();
            let clock = StepClock::new(0);
            let mut quoter = ExactPolicyQuoter;
            let mut source = StreamingSourceProposalAdapter::new_bound_with_policy(
                &mut factory,
                AdapterInvocationCapability::grant("relabelled adapter fixture"),
                schema,
                binding.clone(),
                binding.invocation_capability(),
                policy,
                &mut quoter,
                &cancellation,
                &clock,
                0,
            )?;
            let mut handler = Handler {
                calls: Vec::new(),
                wrong: false,
            };
            let result = runtime.run_live_bound_model(&mut source, &mut handler, &cancellation);
            assert!(
                result.is_err(),
                "a mismatched {field} must refuse the source proposal"
            );
            let failure = result.err().expect("a relabelled adapter is refused");
            assert_eq!(
                constructions.get(),
                1,
                "the adapter is constructed before its label is compared ({field})"
            );
            assert_eq!(
                starts.get(),
                0,
                "a relabelled adapter must never be started ({field})"
            );
            assert_eq!(failure.model_evidence().attempts().len(), 1);
            assert_eq!(
                failure.model_evidence().attempts()[0].terminal(),
                "adapter_identity_refused",
                "the recorded terminal names the label refusal ({field})"
            );
            assert!(
                failure
                    .diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code == "source.model_adapter_identity"),
                "the refusal carries its stable diagnostic code ({field})"
            );
        }
        Ok(())
    })
    .unwrap();
}

#[path = "live_streaming/durable.rs"]
mod durable;
#[path = "live_streaming/progress.rs"]
mod progress;

#[path = "live_streaming/checked_display.rs"]
mod checked_display;
