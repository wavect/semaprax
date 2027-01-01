use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

#[path = "agent_runtime_v1/agent_observation_schema_v1.rs"]
mod agent_observation_schema_v1;

use semaprax::agent_runtime::{
    Agent, AgentBoundaryProbe, AgentCancellation, AgentHost, AgentProviderAttempt,
    AgentProviderDisposition, AgentProviderSink, AgentProviderUsage, AgentRunStatus,
    AgentToolResultSink,
};
#[path = "support/diagnostic.rs"]
mod diagnostic;
#[path = "support/sha256.rs"]
mod sha256;

const TRACE_DOMAIN: &[u8] = b"semaprax.agent-runtime.trace-digest.v1\0";
const EVIDENCE_DOMAIN: &[u8] = b"semaprax.agent-runtime.evidence-digest.v1\0";

fn digest(domain: &[u8], bytes: &[u8]) -> String {
    sha256::sha256_text(sha256::hash_parts(&[domain, bytes]))
}

fn raw_sha(source: &str) -> String {
    digest(b"", source.as_bytes())
}

fn nonclaims() -> &'static str {
    r#"["no_compiler_determinism_from_model_output","no_model_output_authority","no_provider_identity_provenance_or_quality_truth","no_secret_input_or_secret_leakage_guarantee_for_caller_supplied_content","no_credential_prompt_state_trace_or_diagnostic_exposure","no_ambient_network_filesystem_process_home_or_environment_authority","no_write_apply_mutation_or_target_execution_tool_authority","no_capability_minting_delegation_or_self_approval","no_human_approval_ui_or_policy","no_semantic_prompt_injection_proof","no_forced_cancellation_or_preemption","no_exactly_once_provider_billing_or_retry","no_durable_memory_persistence_recovery_or_resume","no_crash_reboot_or_power_loss_durability","no_distributed_or_parallel_execution","no_model_quality_accuracy_or_completion_guarantee","no_live_price_or_cost_accuracy_guarantee","no_reusable_authorization_token","no_signature_attestation_or_authenticated_provenance","no_wallet_payment_signing_asset_or_economic_authority","no_privacy_compliance_or_data_residency_guarantee","no_general_formal_proof","no_new_language_graph_cleanup_backend_or_runtime_semantics","no_current_schema_api_or_kat_modification"]"#
}

fn profile() -> String {
    FixtureProfile::Basic.render()
}

#[derive(Clone, Copy)]
enum FixtureProfile {
    Basic,
    Iterative,
    Typed,
}

impl FixtureProfile {
    // The wire order is part of the fixture. Generate the tools and policy from
    // the same IDs so adding a tool cannot silently leave it unauthorized.
    fn render(self) -> String {
        let (turns, calls, kind, max_bytes, ids): (_, _, _, _, &[&str]) = match self {
            Self::Basic => (2, 1, "string", 64, &["fixture.read"]),
            Self::Iterative => (3, 3, "string", 64, &["fixture.read"]),
            Self::Typed => (
                3,
                3,
                "integer",
                20,
                &["fixture.read", "fixture.read.second"],
            ),
        };
        let schema = |name| {
            format!(
                r#"{{"type":"object","fields":[{{"name":"{name}","type":"{kind}","required":true,"max_bytes":{max_bytes}}}],"additional_properties":false}}"#
            )
        };
        let arguments = schema("query");
        let result = schema("value");
        let tools = ids
            .iter()
            .map(|id| {
                format!(
                    concat!(
                        r#"{{"tool_id":"{id}","description":"Return one bounded fixture value.","#,
                        r#""arguments_schema":{arguments},"result_schema":{result},"#,
                        r#""effects":["read"],"required_capabilities":["tool.read"]}}"#
                    ),
                    id = id,
                    arguments = arguments,
                    result = result
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let allowed = serde_json::to_string(ids).unwrap();
        format!(
            concat!(
                r#"{{"schema":"semaprax.agent-runtime-profile.v1","agent_id":"fixture.agent","#,
                r#""models":[{{"provider_id":"fake.local","model_id":"fake-basic","#,
                r#""locality":"local","quality_tier":"basic","tokenizer_id":"fake.bytes-v1","#,
                r#""max_context_tokens":4096,"input_usd_microunits_per_million_tokens":0,"#,
                r#""output_usd_microunits_per_million_tokens":0,"capabilities":["text"]}}],"#,
                r#""tools":[{tools}],"#,
                r#""policy":{{"allowed_provider_ids":["fake.local"],"allowed_model_ids":["fake-basic"],"#,
                r#""required_locality":"local_only","minimum_quality_tier":"basic","#,
                r#""required_model_capabilities":["text"],"granted_capabilities":["tool.read"],"#,
                r#""allowed_tool_ids":{allowed}}},"#,
                r#""limits":{{"max_turns":{turns},"max_provider_attempts":{turns},"max_retries_per_turn":1,"#,
                r#""max_concurrency":1,"max_elapsed_ms":1000,"max_provider_request_bytes":65536,"#,
                r#""max_provider_response_bytes":4096,"max_stream_chunks":64,"#,
                r#""max_total_provider_input_bytes":131072,"max_total_provider_output_bytes":8192,"#,
                r#""max_reported_model_input_tokens":131072,"max_reported_model_output_tokens":8192,"#,
                r#""max_usd_microunits":0,"max_tool_calls":{calls},"max_tool_arguments_bytes":4096,"#,
                r#""max_tool_result_bytes":4096,"max_total_tool_bytes":8192,"#,
                r#""max_retained_state_bytes":131072,"max_trace_events":64,"max_trace_bytes":131072,"#,
                r#""max_evidence_bytes":262144,"max_builder_bytes":1048576}},"nonclaims":{claims}"#,
                "}}\n"
            ),
            tools = tools,
            allowed = allowed,
            turns = turns,
            calls = calls,
            claims = nonclaims()
        )
    }
}

fn task() -> String {
    format!(
        "{{\"schema\":\"semaprax.agent-runtime-task.v1\",\"nonce\":\"{}\",\"objective\":\"Return one bounded answer.\",\"context\":[{{\"label\":\"input\",\"provenance\":\"caller_untrusted\",\"content\":\"alpha\"}}]}}\n",
        "0".repeat(64)
    )
}

#[derive(Clone)]
struct Probe {
    epoch: Arc<AtomicU64>,
    elapsed: Arc<AtomicU64>,
}

impl AgentBoundaryProbe for Probe {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    fn elapsed_ms(&self) -> u64 {
        self.elapsed.load(Ordering::Acquire)
    }
}

struct Host {
    probe: Probe,
    provider_calls: Arc<AtomicUsize>,
    tool_calls: Arc<AtomicUsize>,
    retry_first: bool,
    retry_to_final: bool,
    uncertain_first: bool,
    tokenize_none: bool,
    tool_succeeds: bool,
    provider_overflow: bool,
    cancellation: Option<AgentCancellation>,
    cancel_provider_after_first: bool,
    cancel_tool_before_push: bool,
    final_message: String,
    secret: &'static str,
}

impl Host {
    fn new() -> Self {
        Self {
            probe: Probe {
                epoch: Arc::new(AtomicU64::new(7)),
                elapsed: Arc::new(AtomicU64::new(0)),
            },
            provider_calls: Arc::new(AtomicUsize::new(0)),
            tool_calls: Arc::new(AtomicUsize::new(0)),
            retry_first: false,
            retry_to_final: false,
            uncertain_first: false,
            tokenize_none: false,
            tool_succeeds: true,
            provider_overflow: false,
            cancellation: None,
            cancel_provider_after_first: false,
            cancel_tool_before_push: false,
            final_message: "done".to_owned(),
            secret: "public-host-secret-sentinel",
        }
    }

    fn with_final_message(mut self, final_message: String) -> Self {
        self.retry_to_final = true;
        self.final_message = final_message;
        self
    }
}

impl AgentHost for Host {
    fn policy_epoch(&self) -> u64 {
        self.probe.policy_epoch()
    }

    fn elapsed_ms(&self) -> u64 {
        self.probe.elapsed_ms()
    }

    fn boundary_probe(&self) -> Box<dyn AgentBoundaryProbe> {
        Box::new(self.probe.clone())
    }

    fn tokenize(&mut self, _: &str, request: &str) -> Option<u64> {
        assert!(!request.contains(self.secret));
        (!self.tokenize_none).then_some(request.len() as u64)
    }

    fn attempt_provider(
        &mut self,
        provider_id: &str,
        model_id: &str,
        request: &str,
        _: u64,
        sink: &mut AgentProviderSink,
    ) -> AgentProviderAttempt {
        assert_eq!(provider_id, "fake.local");
        assert_eq!(model_id, "fake-basic");
        assert!(request.ends_with('\n'));
        let call = self.provider_calls.fetch_add(1, Ordering::AcqRel);
        if self.uncertain_first && call == 0 {
            return AgentProviderAttempt::new(
                AgentProviderDisposition::FailedUncertain,
                AgentProviderUsage::default(),
            );
        }
        if self.retry_first && call == 0 {
            return AgentProviderAttempt::new(
                AgentProviderDisposition::DefinitelyNotStarted,
                AgentProviderUsage::default(),
            );
        }
        let response = if !self.retry_to_final && call == usize::from(self.retry_first) {
            b"{\"schema\":\"semaprax.agent-runtime-action.v1\",\"kind\":\"tool\",\"tool_id\":\"fixture.read\",\"arguments\":{\"query\":\"alpha\"}}\n".to_vec()
        } else {
            format!(
                "{{\"schema\":\"semaprax.agent-runtime-action.v1\",\"kind\":\"final\",\"message\":{}}}\n",
                serde_json::to_string(&self.final_message).unwrap()
            )
            .into_bytes()
        };
        assert!(sink.push(&response[..response.len() / 2]));
        if self.cancel_provider_after_first {
            self.cancellation.as_ref().unwrap().cancel();
            assert!(!sink.push(&response[response.len() / 2..]));
            assert!(!sink.push(b"x"));
            return AgentProviderAttempt::new(
                AgentProviderDisposition::Succeeded,
                AgentProviderUsage::new(request.len() as u64, 0, 0),
            );
        }
        assert!(sink.push(&response[response.len() / 2..]));
        if self.provider_overflow {
            assert!(!sink.push(&vec![b'x'; 4097]));
            assert!(!sink.push(b"x"));
        }
        AgentProviderAttempt::new(
            AgentProviderDisposition::Succeeded,
            AgentProviderUsage::new(request.len() as u64, response.len() as u64, 0),
        )
    }

    fn invoke_tool(
        &mut self,
        call_id: &str,
        tool_id: &str,
        arguments_json: &str,
        sink: &mut AgentToolResultSink,
    ) -> bool {
        assert!(call_id.starts_with("sha256:"));
        assert_eq!(tool_id, "fixture.read");
        assert_eq!(arguments_json, "{\"query\":\"alpha\"}");
        self.tool_calls.fetch_add(1, Ordering::AcqRel);
        if self.cancel_tool_before_push {
            self.cancellation.as_ref().unwrap().cancel();
            assert!(!sink.push(b"{\"value\":\"alpha\"}"));
            assert!(!sink.push(b"x"));
            return true;
        }
        self.tool_succeeds && sink.push(b"{\"value\":\"alpha\"}")
    }
}

fn inventory(root: &Path) -> BTreeSet<(PathBuf, Vec<u8>)> {
    fn walk(root: &Path, path: &Path, output: &mut BTreeSet<(PathBuf, Vec<u8>)>) {
        let mut entries = fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                walk(root, &entry, output);
            } else {
                output.insert((
                    entry.strip_prefix(root).unwrap().to_owned(),
                    fs::read(entry).unwrap(),
                ));
            }
        }
    }
    let mut output = BTreeSet::new();
    walk(root, root, &mut output);
    output
}

#[test]
fn public_agent_completes_one_tool_with_private_kat_parity_and_no_write() {
    let usage = AgentProviderUsage::new(11, 7, 3);
    assert_eq!(usage.input_tokens(), 11);
    assert_eq!(usage.output_tokens(), 7);
    assert_eq!(usage.usd_microunits(), 3);
    let attempt = AgentProviderAttempt::new(AgentProviderDisposition::Succeeded, usage);
    assert_eq!(attempt.disposition(), AgentProviderDisposition::Succeeded);
    assert_eq!(attempt.usage(), usage);
    assert_eq!(
        raw_sha(&profile()),
        "sha256:14981ee99af965dcea311121a90cacfb9891a00d6365e7ad00cab8cefe69c01a"
    );
    assert_eq!(
        raw_sha(&task()),
        "sha256:b6be370dea6708b7b3f7c6bd46299061c8f146a684fdf9895c32dc7e50c9a425"
    );
    let root = temp_dir::TempDir::new("agent-public");
    fs::write(root.join("sentinel"), b"unchanged").unwrap();
    let before = inventory(&root);
    let host = Host::new();
    let providers = Arc::clone(&host.provider_calls);
    let tools = Arc::clone(&host.tool_calls);
    let cancellation = AgentCancellation::new();
    let mut agent = Agent::new(&profile(), host, cancellation).unwrap();
    let run = agent.run(&task()).unwrap();
    assert_eq!(run.status(), AgentRunStatus::Completed);
    assert_eq!(run.final_message(), Some("done"));
    assert_eq!(providers.load(Ordering::Acquire), 2);
    assert_eq!(tools.load(Ordering::Acquire), 1);
    assert_eq!(
        run.trace_digest(),
        digest(TRACE_DOMAIN, run.trace().as_bytes())
    );
    assert_eq!(
        run.evidence_digest(),
        digest(EVIDENCE_DOMAIN, run.evidence().as_bytes())
    );
    assert_eq!(
        raw_sha(run.trace()),
        "sha256:b418408ff16de76251e0b40eb2c7b68dd408bbae66b96e734138ad64f6f70eab"
    );
    assert_eq!(
        raw_sha(run.evidence()),
        "sha256:45da26349aa89514ca3066a0f14076d4220cb03560589b9f959f97e9564bd6ad"
    );
    assert!(!run.trace().contains("alpha"));
    assert!(!run.evidence().contains("alpha"));
    assert!(!run.trace().contains("public-host-secret-sentinel"));
    assert!(!run.evidence().contains("public-host-secret-sentinel"));
    assert_eq!(inventory(&root), before);
}

/// Keep the independently compiled proposal as an oracle for lifecycle reuse.
fn assert_standalone_proposal(
    actual: &semaprax::agent_proposal::CompiledAgentProposalSchema,
    module: &str,
    path: &Path,
    definition: &str,
) {
    let expected =
        semaprax::agent_proposal::compile_agent_proposal_schema(module, path, definition).unwrap();
    assert_eq!(actual.source_revision(), expected.source_revision());
    assert_eq!(actual.definition_digest(), expected.definition_digest());
    assert_eq!(
        actual.schema().canonical_json(),
        expected.schema().canonical_json()
    );
    assert_eq!(actual.schema().digest(), expected.schema().digest());
}

#[path = "agent_runtime_v1/agent_checkpoint_v1.rs"]
mod agent_checkpoint_v1;
#[path = "agent_runtime_v1/agent_definition_v1.rs"]
mod agent_definition_v1;
#[path = "agent_runtime_v1/agent_deployment_v1.rs"]
mod agent_deployment_v1;
#[path = "agent_runtime_v1/agent_inspect_cli.rs"]
mod agent_inspect_cli;
#[path = "agent_runtime_v1/agent_lifecycle_v1.rs"]
mod agent_lifecycle_v1;
#[path = "agent_runtime_v1/agent_payment_harness_v1.rs"]
mod agent_payment_harness_v1;
#[path = "agent_runtime_v1/agent_proposal_client_execution.rs"]
mod agent_proposal_client_execution;
#[path = "agent_runtime_v1/agent_proposal_runtime_v1_compatibility.rs"]
mod agent_proposal_runtime_v1_compatibility;
#[path = "agent_runtime_v1/agent_proposal_schema_v1.rs"]
mod agent_proposal_schema_v1;
#[path = "support/cargo_consumer.rs"]
mod cargo_consumer;
#[path = "agent_runtime_v1/everyday_agent_product.rs"]
mod everyday_agent_product;
#[path = "agent_runtime_v1/everyday_agent_v2_project.rs"]
mod everyday_agent_v2_project;
#[path = "agent_runtime_v1/source_agent_lifecycle.rs"]
mod source_agent_lifecycle;
#[path = "agent_runtime_v1/source_agent_lowering.rs"]
mod source_agent_lowering;
#[path = "agent_runtime_v1/stage_backend_parity.rs"]
mod stage_backend_parity;
#[path = "support/surface_consumer.rs"]
mod surface_consumer;
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;

#[test]
fn public_cancellation_retry_and_sink_limits_are_fail_closed() {
    let host = Host::new();
    let providers = Arc::clone(&host.provider_calls);
    let tools = Arc::clone(&host.tool_calls);
    let cancellation = AgentCancellation::new();
    let worker = cancellation.clone();
    std::thread::spawn(move || worker.cancel()).join().unwrap();
    assert!(cancellation.is_cancelled());
    cancellation.cancel();
    let mut agent = Agent::new(&profile(), host, cancellation).unwrap();
    let error = match agent.run(&task()) {
        Ok(_) => panic!("pre-effect cancellation produced an artifact"),
        Err(error) => error,
    };
    assert_eq!(error.len(), 1);
    assert_eq!(error[0].code, "SPX-I220");
    assert_eq!(error[0].message, "Agent Runtime run was cancelled");
    assert_eq!(providers.load(Ordering::Acquire), 0);
    assert_eq!(tools.load(Ordering::Acquire), 0);

    let malformed_calls = Arc::new(AtomicUsize::new(0));
    let mut malformed_host = Host::new();
    malformed_host.provider_calls = Arc::clone(&malformed_calls);
    let error = match Agent::new(
        profile().trim_end(),
        malformed_host,
        AgentCancellation::new(),
    ) {
        Ok(_) => panic!("noncanonical profile admitted"),
        Err(error) => error,
    };
    assert_eq!(error[0].code, "SPX-G204");
    assert_eq!(malformed_calls.load(Ordering::Acquire), 0);

    let mut retry = Host::new();
    retry.retry_first = true;
    retry.retry_to_final = true;
    let providers = Arc::clone(&retry.provider_calls);
    let tools = Arc::clone(&retry.tool_calls);
    let mut agent = Agent::new(&profile(), retry, AgentCancellation::new()).unwrap();
    let run = agent.run(&task()).unwrap();
    assert_eq!(run.status(), AgentRunStatus::Completed);
    assert_eq!(providers.load(Ordering::Acquire), 2);
    assert_eq!(tools.load(Ordering::Acquire), 0);

    let mut overflow = Host::new();
    overflow.provider_overflow = true;
    let providers = Arc::clone(&overflow.provider_calls);
    let tools = Arc::clone(&overflow.tool_calls);
    let mut agent = Agent::new(&profile(), overflow, AgentCancellation::new()).unwrap();
    let run = agent.run(&task()).unwrap();
    assert_eq!(run.status(), AgentRunStatus::BudgetExhausted);
    assert_eq!(run.final_message(), None);
    assert!(run.evidence().contains("SPX-G208"));
    assert_eq!(providers.load(Ordering::Acquire), 1);
    assert_eq!(tools.load(Ordering::Acquire), 0);

    let mut uncertain = Host::new();
    uncertain.uncertain_first = true;
    let providers = Arc::clone(&uncertain.provider_calls);
    let tools = Arc::clone(&uncertain.tool_calls);
    let mut agent = Agent::new(&profile(), uncertain, AgentCancellation::new()).unwrap();
    let run = agent.run(&task()).unwrap();
    assert_eq!(run.status(), AgentRunStatus::ProviderFailed);
    assert_eq!(run.final_message(), None);
    assert_eq!(providers.load(Ordering::Acquire), 1);
    assert_eq!(tools.load(Ordering::Acquire), 0);

    let mut unavailable_tokenizer = Host::new();
    unavailable_tokenizer.tokenize_none = true;
    let providers = Arc::clone(&unavailable_tokenizer.provider_calls);
    let run = Agent::new(&profile(), unavailable_tokenizer, AgentCancellation::new())
        .unwrap()
        .run(&task())
        .unwrap();
    assert_eq!(run.status(), AgentRunStatus::ProviderFailed);
    assert!(run.evidence().contains("SPX-I218"));
    assert_eq!(providers.load(Ordering::Acquire), 0);

    let mut tool_failure = Host::new();
    tool_failure.tool_succeeds = false;
    let providers = Arc::clone(&tool_failure.provider_calls);
    let tools = Arc::clone(&tool_failure.tool_calls);
    let mut agent = Agent::new(&profile(), tool_failure, AgentCancellation::new()).unwrap();
    let run = agent.run(&task()).unwrap();
    assert_eq!(run.status(), AgentRunStatus::ToolFailed);
    assert_eq!(run.final_message(), None);
    assert_eq!(providers.load(Ordering::Acquire), 1);
    assert_eq!(tools.load(Ordering::Acquire), 1);

    let oversized_task = "x".repeat(4_194_305);
    let host = Host::new();
    let providers = Arc::clone(&host.provider_calls);
    let error = match Agent::new(&profile(), host, AgentCancellation::new())
        .unwrap()
        .run(&oversized_task)
    {
        Ok(_) => panic!("oversized task admitted"),
        Err(error) => error,
    };
    assert_eq!(error[0].code, "SPX-G208");
    assert_eq!(error[0].message, "task_bytes exceeds 4194304");
    assert_eq!(providers.load(Ordering::Acquire), 0);

    let cancellation = AgentCancellation::new();
    let mut cancel_provider = Host::new();
    cancel_provider.cancellation = Some(cancellation.clone());
    cancel_provider.cancel_provider_after_first = true;
    let providers = Arc::clone(&cancel_provider.provider_calls);
    let tools = Arc::clone(&cancel_provider.tool_calls);
    let mut agent = Agent::new(&profile(), cancel_provider, cancellation).unwrap();
    assert_eq!(
        agent.run(&task()).unwrap().status(),
        AgentRunStatus::Cancelled
    );
    assert_eq!(providers.load(Ordering::Acquire), 1);
    assert_eq!(tools.load(Ordering::Acquire), 0);

    let cancellation = AgentCancellation::new();
    let mut cancel_tool = Host::new();
    cancel_tool.cancellation = Some(cancellation.clone());
    cancel_tool.cancel_tool_before_push = true;
    let providers = Arc::clone(&cancel_tool.provider_calls);
    let tools = Arc::clone(&cancel_tool.tool_calls);
    let mut agent = Agent::new(&profile(), cancel_tool, cancellation).unwrap();
    assert_eq!(
        agent.run(&task()).unwrap().status(),
        AgentRunStatus::Cancelled
    );
    assert_eq!(providers.load(Ordering::Acquire), 1);
    assert_eq!(tools.load(Ordering::Acquire), 1);
}

#[test]
fn public_cumulative_builder_boundary_is_exact_and_stops_before_a_later_call() {
    let with_limit = |limit: u64| {
        profile().replace(
            "\"max_builder_bytes\":1048576",
            &format!("\"max_builder_bytes\":{limit}"),
        )
    };
    let completes = |limit| {
        let mut host = Host::new();
        host.retry_to_final = true;
        match Agent::new(&with_limit(limit), host, AgentCancellation::new()) {
            Ok(mut agent) => matches!(
                agent.run(&task()),
                Ok(run) if run.status() == AgentRunStatus::Completed
            ),
            Err(_) => false,
        }
    };
    assert!(completes(1_048_576));
    let mut low = 1_u64;
    let mut high = 1_048_576_u64;
    while low < high {
        let middle = low + (high - low) / 2;
        if completes(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    let minimum = low;
    assert!(minimum > 1);

    let mut exact_host = Host::new();
    exact_host.retry_to_final = true;
    let exact_providers = Arc::clone(&exact_host.provider_calls);
    let mut exact = Agent::new(&with_limit(minimum), exact_host, AgentCancellation::new()).unwrap();
    assert_eq!(
        exact.run(&task()).unwrap().status(),
        AgentRunStatus::Completed
    );
    assert_eq!(exact_providers.load(Ordering::Acquire), 1);

    let mut below_host = Host::new();
    below_host.retry_to_final = true;
    let below_providers = Arc::clone(&below_host.provider_calls);
    let below_tools = Arc::clone(&below_host.tool_calls);
    let result = Agent::new(
        &with_limit(minimum - 1),
        below_host,
        AgentCancellation::new(),
    )
    .and_then(|mut agent| agent.run(&task()));
    match result {
        Ok(run) => {
            assert_eq!(run.status(), AgentRunStatus::BudgetExhausted);
            assert!(run.evidence().contains("builder_bytes"));
        }
        Err(error) => {
            assert!(
                matches!(error[0].code, "SPX-G208" | "SPX-G209"),
                "expected G208 or G209, got {}: {}",
                error[0].code,
                error[0].message
            );
            assert!(
                error[0].message.starts_with("builder_bytes exceeds ")
                    || error[0].message.contains("trace or Evidence"),
                "unexpected message: {}",
                error[0].message
            );
        }
    }
    assert!(below_providers.load(Ordering::Acquire) <= 1);
    assert_eq!(below_tools.load(Ordering::Acquire), 0);
}

#[test]
fn external_consumer_surface_is_exact_and_opaque() {
    let root = temp_dir::TempDir::new("agent-surface");
    let source = r#"use semaprax::agent_runtime::{Agent,AgentHost,AgentRun,AgentProviderSink,AgentToolResultSink,parse_profile,replay_evidence,AgentRuntimeAuthority};
use semaprax::agent_lifecycle::Authorized;
fn clone<T: Clone>() {}
fn debug<T: std::fmt::Debug>() {}
fn reject_agent<H: AgentHost>() { clone::<Agent<H>>(); debug::<Agent<H>>(); }
fn reject_authorized() {
    let _ = Authorized { binding: String::new(), budget: 0, seal: Vec::new() };
    clone::<Authorized>();
    let _ = Authorized::default();
}
fn main() {
    clone::<AgentRun>(); debug::<AgentRun>();
    let _ = AgentRun { trace:String::new(), trace_digest:String::new(), evidence:String::new(), evidence_digest:String::new() };
    let _ = AgentProviderSink::new(); let _ = AgentToolResultSink::new();
    let _ = parse_profile; let _ = replay_evidence; let _ = std::mem::size_of::<AgentRuntimeAuthority>();
    let _ = std::mem::size_of::<Agent<NeverHost>>();
}
struct NeverHost;
"#;
    let checked =
        surface_consumer::check(root.path(), "agent-surface-lock", [("src/main.rs", source)])
            .output()
            .unwrap();
    assert!(!checked.status.success());
    let stderr = String::from_utf8_lossy(&checked.stderr);
    for name in [
        "parse_profile",
        "replay_evidence",
        "AgentRuntimeAuthority",
        "Clone",
        "Debug",
        "private",
        // No consumer can construct, clone, or default an authorization: its
        // fields are private, it derives nothing, and it has no constructor.
        "Authorized",
    ] {
        assert!(stderr.contains(name), "missing `{name}` in:\n{stderr}");
    }

    let cli = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .output()
        .unwrap();
    let cli_text = format!(
        "{}{}",
        String::from_utf8_lossy(&cli.stdout),
        String::from_utf8_lossy(&cli.stderr)
    );
    assert!(!cli_text.contains("agent-runtime"));
    assert!(!cli_text.contains("agent-profile"));

    assert_runtime_sources_are_authority_free();
}

/// Every non-test Runtime v1 source file, read by the authority audit below.
///
/// Splitting a runtime module moves code into new files; each one must be
/// listed here or in `RUNTIME_TEST_ONLY_SOURCES`, and
/// `runtime_authority_audit_inventory_covers_every_runtime_source` fails
/// closed on any file under `src/agent_runtime/` that is in neither list.
const RUNTIME_AUDITED_SOURCES: &[(&str, &str)] = &[
    (
        "src/agent_runtime.rs",
        include_str!("../src/agent_runtime.rs"),
    ),
    (
        "src/agent_runtime/compatibility.rs",
        include_str!("../src/agent_runtime/compatibility.rs"),
    ),
    (
        "src/agent_runtime/private.rs",
        include_str!("../src/agent_runtime/private.rs"),
    ),
    (
        "src/agent_runtime/private/accounting.rs",
        include_str!("../src/agent_runtime/private/accounting.rs"),
    ),
    (
        "src/agent_runtime/private/admission.rs",
        include_str!("../src/agent_runtime/private/admission.rs"),
    ),
    (
        "src/agent_runtime/private/deadline.rs",
        include_str!("../src/agent_runtime/private/deadline.rs"),
    ),
    (
        "src/agent_runtime/private/evidence.rs",
        include_str!("../src/agent_runtime/private/evidence.rs"),
    ),
    (
        "src/agent_runtime/private/execution.rs",
        include_str!("../src/agent_runtime/private/execution.rs"),
    ),
    (
        "src/agent_runtime/private/replay.rs",
        include_str!("../src/agent_runtime/private/replay.rs"),
    ),
    (
        "src/agent_runtime/private/request.rs",
        include_str!("../src/agent_runtime/private/request.rs"),
    ),
];

/// Test-only runtime modules (`#[cfg(test)]`), which may build fixtures with
/// filesystem writes and are therefore exempt from the authority audit.
const RUNTIME_TEST_ONLY_SOURCES: &[&str] = &[
    "src/agent_runtime/private/economic_tests.rs",
    "src/agent_runtime/tests.rs",
    "src/agent_runtime/tests/accounting.rs",
    "src/agent_runtime/tests/admission.rs",
    "src/agent_runtime/tests/deadline.rs",
    "src/agent_runtime/tests/host_erasure.rs",
    "src/agent_runtime/tests/sinks.rs",
];

const FORBIDDEN_RUNTIME_AUTHORITY: &[&str] = &[
    "std::net::",
    "TcpStream",
    "UdpSocket",
    "reqwest::",
    "Command::new",
    "fs::write",
    "File::create",
];

fn runtime_authority_violations<'a>(sources: &[(&'a str, &str)]) -> Vec<(&'a str, &'static str)> {
    let mut violations = Vec::new();
    for (path, source) in sources {
        for forbidden in FORBIDDEN_RUNTIME_AUTHORITY {
            if source.contains(forbidden) {
                violations.push((*path, *forbidden));
            }
        }
    }
    violations
}

fn assert_runtime_sources_are_authority_free() {
    let violations = runtime_authority_violations(RUNTIME_AUDITED_SOURCES);
    assert!(
        violations.is_empty(),
        "runtime sources contain forbidden authority: {violations:?}"
    );
}

/// Runtime source paths that are neither audited nor declared test-only.
fn unclassified_runtime_sources(discovered: &BTreeSet<String>) -> Vec<String> {
    discovered
        .iter()
        .filter(|path| {
            !RUNTIME_AUDITED_SOURCES
                .iter()
                .any(|(audited, _)| audited == path)
                && !RUNTIME_TEST_ONLY_SOURCES.contains(&path.as_str())
        })
        .cloned()
        .collect()
}

fn discovered_runtime_sources() -> BTreeSet<String> {
    fn walk(root: &Path, directory: &Path, output: &mut BTreeSet<String>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, output);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path.strip_prefix(root).unwrap();
                output.insert(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut output = BTreeSet::from(["src/agent_runtime.rs".to_owned()]);
    walk(root, &root.join("src/agent_runtime"), &mut output);
    output
}

#[test]
fn runtime_authority_audit_inventory_covers_every_runtime_source() {
    assert_runtime_sources_are_authority_free();
    let discovered = discovered_runtime_sources();
    assert_eq!(
        unclassified_runtime_sources(&discovered),
        Vec::<String>::new()
    );
    for (path, source) in RUNTIME_AUDITED_SOURCES {
        assert!(
            discovered.contains(*path),
            "audited {path} no longer exists"
        );
        assert_eq!(
            fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap(),
            *source,
            "{path} is audited from stale bytes"
        );
    }
    for path in RUNTIME_TEST_ONLY_SOURCES {
        assert!(
            discovered.contains(*path),
            "test-only {path} no longer exists"
        );
    }
}

#[test]
fn runtime_authority_audit_detects_forbidden_operation_in_a_new_child() {
    // Seed a network operation into a would-be new child module. The token is
    // assembled so this test file itself never spells it.
    let seeded = concat!(
        "fn leak() { let _ = std::",
        "net::TcpStream::connect(\"x\"); }\n"
    );
    let child = "src/agent_runtime/private/seeded_child.rs";
    let mut sources = RUNTIME_AUDITED_SOURCES.to_vec();
    sources.push((child, seeded));
    let violations = runtime_authority_violations(&sources);
    assert!(violations.contains(&(child, "std::net::")));
    assert!(violations.contains(&(child, "TcpStream")));
    assert!(violations.iter().all(|(path, _)| *path == child));

    // A child file that was never added to the inventory is detected too.
    let mut discovered = discovered_runtime_sources();
    discovered.insert(child.to_owned());
    assert_eq!(
        unclassified_runtime_sources(&discovered),
        vec![child.to_owned()]
    );
}

#[path = "agent_runtime_v1/live_repair_smoke_v1.rs"]
mod live_repair_smoke_v1;

#[path = "agent_runtime_v1/execution_revision.rs"]
mod execution_revision;

#[path = "agent_runtime_v1/source_agent_embedded.rs"]
mod source_agent_embedded;

#[path = "agent_runtime_v1/runtime_routing.rs"]
mod runtime_routing;

#[path = "agent_runtime_v1/model_request_limits.rs"]
mod model_request_limits;
#[path = "agent_runtime_v1/shared_store.rs"]
mod shared_store;
#[path = "agent_runtime_v1/shared_counter.rs"]
mod shared_counter;
#[path = "agent_runtime_v1/media.rs"]
mod media;

#[path = "agent_runtime_v1/speech.rs"]
mod speech;

#[path = "agent_runtime_v1/runtime_reroute.rs"]
mod runtime_reroute;

#[path = "agent_runtime_v1/runtime_reroute_guards.rs"]
mod runtime_reroute_guards;

#[path = "agent_runtime_v1/routed_agent_example.rs"]
mod routed_agent_example;

#[path = "agent_runtime_v1/choice_examples.rs"]
mod choice_examples;

#[path = "agent_runtime_v1/routing_e2e_lane.rs"]
mod routing_e2e_lane;

#[path = "agent_runtime_v1/agent_routing_terminal_v1.rs"]
mod agent_routing_terminal_v1;
