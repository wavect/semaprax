//! Standalone probe for the host-attributed prompt flow gate.
use semaprax::hosted_interpreter::flow::{prompt_digest, Policy, PromptAdapter, Source};
use semaprax::provider_adapter_sdk::{
    AdapterCapabilities, AdapterInvocationCapability, AdapterPoll, AdapterRefusal, AdapterRequest,
    CancellationSemantics, EndpointPolicy, ProviderAdapter, StructuredOutputMode,
    TokenAccountingSource,
};
use std::collections::BTreeSet;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Default)]
struct Counts {
    starts: AtomicUsize,
    polls: AtomicUsize,
    cancels: AtomicUsize,
}
struct Mock {
    counts: Arc<Counts>,
    caps: AdapterCapabilities,
    refuse: bool,
}
impl Mock {
    fn new(counts: Arc<Counts>, refuse: bool) -> Self {
        Self {
            counts,
            refuse,
            caps: AdapterCapabilities {
                adapter_identity: "probe".into(),
                adapter_version: "1".into(),
                provider_profile: "fixture".into(),
                structured_output_modes: vec![StructuredOutputMode::RawText],
                supports_streaming: true,
                token_accounting_source: TokenAccountingSource::Unavailable,
                cancellation_semantics: CancellationSemantics::BestEffortRequestStop,
                retryable_failure_classes: vec![],
                endpoint_policy: EndpointPolicy::HostInjected,
                max_request_bytes: 4096,
                max_response_bytes: 4096,
                max_context_tokens: 10,
                max_output_tokens: 10,
            },
        }
    }
}
impl ProviderAdapter for Mock {
    fn capabilities(&self) -> &AdapterCapabilities {
        &self.caps
    }
    fn start(
        &mut self,
        _: &AdapterInvocationCapability,
        _: &AdapterRequest,
    ) -> Result<(), AdapterRefusal> {
        self.counts.starts.fetch_add(1, Ordering::SeqCst);
        if self.refuse {
            Err(AdapterRefusal("ordinary refusal".into()))
        } else {
            Ok(())
        }
    }
    fn poll(&mut self) -> AdapterPoll {
        self.counts.polls.fetch_add(1, Ordering::SeqCst);
        AdapterPoll::Pending
    }
    fn cancel(&mut self, _: &str) {
        self.counts.cancels.fetch_add(1, Ordering::SeqCst);
    }
}
fn policy(json: &[u8]) -> Policy {
    Policy::from_json(json).ok().expect("policy")
}
fn request(bytes: &[u8]) -> AdapterRequest {
    AdapterRequest {
        request_bytes: bytes.to_vec(),
        max_response_bytes: 128,
    }
}
fn labels() -> BTreeSet<Source> {
    [Source::File].into_iter().collect()
}
fn counts(c: &Counts) -> (usize, usize, usize) {
    (
        c.starts.load(Ordering::SeqCst),
        c.polls.load(Ordering::SeqCst),
        c.cancels.load(Ordering::SeqCst),
    )
}
fn reviewed(destination: &str, bytes: &[u8]) -> Policy {
    let digest = prompt_digest(destination, bytes);
    let json = format!(
        r#"{{"protect":["fs.read"],"release":[{{"source":"fs.read","sink":"ai.prompt","entry":"{destination}","revision":"{digest}","review":"ticket-1"}}]}}"#
    );
    policy(json.as_bytes())
}

#[test]
fn denied_is_private_and_never_dispatches_or_retries() {
    let c = Arc::new(Counts::default());
    let p = policy(br#"{"protect":["fs.read"],"release":[]}"#);
    let mut gate = PromptAdapter::new(Mock::new(c.clone(), false), &p, "model-a", labels())
        .ok()
        .unwrap();
    let cap = AdapterInvocationCapability::grant("test");
    let secret = b"private-test-sentinel";
    let refusal = gate.start(&cap, &request(secret)).unwrap_err();
    assert!(!refusal.0.contains("private-test-sentinel"));
    assert!(matches!(gate.poll(), AdapterPoll::Failed { .. }));
    gate.cancel("cancel");
    assert!(gate.start(&cap, &request(secret)).is_err());
    assert_eq!(counts(&c), (0, 0, 0));
}

#[test]
fn exact_review_dispatches_and_drift_refuses() {
    let c = Arc::new(Counts::default());
    let p = reviewed("model-a", b"message");
    let cap = AdapterInvocationCapability::grant("test");
    let mut gate = PromptAdapter::new(Mock::new(c.clone(), false), &p, "model-a", labels())
        .ok()
        .unwrap();
    assert!(gate.start(&cap, &request(b"message")).is_ok());
    assert!(matches!(gate.poll(), AdapterPoll::Pending));
    gate.cancel("stop");
    assert_eq!(counts(&c), (1, 1, 1));
    assert!(gate.start(&cap, &request(b"message")).is_err());
    for (destination, bytes) in [("model-a", &b"changed"[..]), ("model-b", &b"message"[..])] {
        let c = Arc::new(Counts::default());
        let mut gate = PromptAdapter::new(Mock::new(c.clone(), false), &p, destination, labels())
            .ok()
            .unwrap();
        assert!(gate.start(&cap, &request(bytes)).is_err());
        assert!(gate.start(&cap, &request(b"message")).is_err());
        gate.cancel("stop");
        let _ = gate.poll();
        assert_eq!(counts(&c), (0, 0, 0));
    }
}

#[test]
fn missing_attribution_and_underlying_refusal_stay_closed() {
    let c = Arc::new(Counts::default());
    let p = reviewed("model-a", b"message");
    assert!(
        PromptAdapter::new(Mock::new(c.clone(), false), &p, "model-a", BTreeSet::new()).is_err()
    );
    assert_eq!(counts(&c), (0, 0, 0));
    let mut gate = PromptAdapter::new(Mock::new(c.clone(), true), &p, "model-a", labels())
        .ok()
        .unwrap();
    let cap = AdapterInvocationCapability::grant("test");
    assert_eq!(
        gate.start(&cap, &request(b"message")).unwrap_err().0,
        "ordinary refusal"
    );
    assert!(gate.start(&cap, &request(b"message")).is_err());
    let _ = gate.poll();
    gate.cancel("stop");
    assert_eq!(counts(&c), (1, 0, 0));
}
