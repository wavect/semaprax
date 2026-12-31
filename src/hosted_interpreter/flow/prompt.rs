//! Host-attributed, fail-closed prompt dispatch for the provider adapter seam.

use std::collections::BTreeSet;

use crate::live_invocation::model_invoke::ModelFailure;
use crate::provider_adapter_sdk::{
    AdapterCapabilities, AdapterInvocationCapability, AdapterModelIdentity, AdapterPoll,
    AdapterRefusal, AdapterRequest, ProviderAdapter,
};

use super::{Policy, Sink, Source};

/// Bind review to both the exact destination and outbound request bytes.
/// Length framing keeps different destination/request pairs distinct.
#[must_use]
pub fn prompt_digest(destination: &str, request: &[u8]) -> String {
    let mut framed = Vec::new();
    framed.extend_from_slice(b"semaprax.flow.prompt.v1\0");
    framed.extend_from_slice(&(destination.len() as u64).to_be_bytes());
    framed.extend_from_slice(destination.as_bytes());
    framed.extend_from_slice(&(request.len() as u64).to_be_bytes());
    framed.extend_from_slice(request);
    crate::audit_capsule::sha256_digest(&framed)
}

/// One host-attributed request. Attribution must include every source of data
/// and control influencing the request; this wrapper does not infer labels.
pub struct PromptAdapter<'a, A> {
    inner: A,
    policy: &'a Policy,
    destination: String,
    sources: BTreeSet<Source>,
    started: bool,
    closed: bool,
    terminal: Option<AdapterPoll>,
}

impl<'a, A> PromptAdapter<'a, A> {
    /// Reject missing destination or provenance before the adapter is used.
    pub fn new(
        inner: A,
        policy: &'a Policy,
        destination: &str,
        sources: BTreeSet<Source>,
    ) -> Result<Self, &'static str> {
        if !super::valid_name(destination) || sources.is_empty() {
            return Err("prompt destination and source attribution are required");
        }
        Ok(Self {
            inner,
            policy,
            destination: destination.to_owned(),
            sources,
            started: false,
            closed: false,
            terminal: None,
        })
    }
}

impl<A: ProviderAdapter> ProviderAdapter for PromptAdapter<'_, A> {
    fn capabilities(&self) -> &AdapterCapabilities {
        self.inner.capabilities()
    }

    fn model_identity(&self) -> Option<&AdapterModelIdentity> {
        self.inner.model_identity()
    }

    fn start(
        &mut self,
        capability: &AdapterInvocationCapability,
        request: &AdapterRequest,
    ) -> Result<(), AdapterRefusal> {
        if self.started || self.closed {
            return Err(AdapterRefusal("prompt adapter already used".into()));
        }
        // A refusal is terminal even when the underlying adapter was never called.
        self.closed = true;
        let digest = prompt_digest(&self.destination, &request.request_bytes);
        self.policy
            .check_sink(&self.sources, Sink::Prompt, &self.destination, &digest)
            .map_err(|_| AdapterRefusal("prompt flow policy refused".into()))?;
        self.inner.start(capability, request)?;
        self.started = true;
        self.closed = false;
        Ok(())
    }

    fn poll(&mut self) -> AdapterPoll {
        if let Some(result) = &self.terminal {
            return result.clone();
        }
        if !self.started || self.closed {
            self.closed = true;
            let result = AdapterPoll::Failed {
                failure: ModelFailure::Refused,
                attempted_bytes: 0,
            };
            self.terminal = Some(result.clone());
            return result;
        }
        let result = self.inner.poll();
        if matches!(result, AdapterPoll::Settled(_) | AdapterPoll::Failed { .. }) {
            self.closed = true;
            self.terminal = Some(result.clone());
        }
        result
    }

    fn cancel(&mut self, reason: &str) {
        if self.started && !self.closed {
            self.inner.cancel(reason);
        } else {
            self.closed = true;
        }
    }
}
