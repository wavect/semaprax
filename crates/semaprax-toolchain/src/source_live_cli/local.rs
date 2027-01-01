//! Explicitly adopted, credential-free local chat for the private source driver.
//! The operator trusts the direct server to honor its digest and local execution
//! declaration. No adapter here can switch endpoints or initiate a second try.

mod catalog;

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use semaprax::digest_hex::LowerHex;
use semaprax::live_invocation::{ModelFailure, ModelInvocationOutcome};
use semaprax::provider_adapter_sdk::vendor::{
    HostHttpStreamTransport, ProviderHttpRequest, TransportPoll,
};
use semaprax_harness::endpoint::Target;
use semaprax_harness::json::{parse_strict, JsonLimits};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{checkpoint::bounded_read, CliError};
use crate::harness_bridge::transport::LoopbackTransport;
use crate::opencode_host::source::LocalProposalHandler;

const MAX_CATALOG: usize = 8 * 1024 * 1024;
const MAX_WIRE: usize = 1024 * 1024;
const ADAPTER: &[u8] = b"semaprax.source-live.local.ollama.chat-completions.v1\0";

pub(super) struct LocalModel {
    target: Target,
    upstream: String,
    digest: String,
    deadline_millis: i64,
    uncertain: bool,
    answer_bytes: usize,
}

impl LocalModel {
    pub(super) fn load(
        path: &Path,
        logical: &str,
        read: &[u8],
        deadline_millis: i64,
    ) -> Result<(Self, String), CliError> {
        let bytes = bounded_read(path, MAX_CATALOG)?;
        let (target, upstream, digest) = catalog::select(&bytes, logical)
            .ok_or(CliError::refused("local model adoption refused"))?;
        // The entire operator snapshot, including the selected protocol, policy
        // and endpoint, must still match before even terminal replay is allowed.
        let mut hash = Sha256::new();
        hash.update(ADAPTER);
        for input in [&bytes[..], logical.as_bytes(), read] {
            hash.update((input.len() as u64).to_be_bytes());
            hash.update(input);
        }
        let binding = format!("sha256:{:x}", LowerHex(hash.finalize()));
        Ok((
            Self {
                target,
                upstream,
                digest,
                deadline_millis,
                uncertain: false,
                answer_bytes: 0,
            },
            binding,
        ))
    }

    fn remaining(&self) -> Result<Duration, ModelFailure> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ModelFailure::Timeout)?
            .as_millis();
        let limit = u128::try_from(self.deadline_millis).map_err(|_| ModelFailure::Timeout)?;
        if now >= limit {
            return Err(ModelFailure::Timeout);
        }
        Ok(Duration::from_millis((limit - now).min(30_000) as u64))
    }

    fn exchange(
        &mut self,
        path: &'static str,
        body: Option<Value>,
        limit: usize,
    ) -> Result<Value, ModelFailure> {
        let mut transport = LoopbackTransport::for_json(self.target.clone(), self.remaining()?);
        // From here until the complete response, a transport error cannot
        // prove that the local server did no work. Discovery sends no prompt.
        self.uncertain = path == "/v1/chat/completions";
        let mut stream = transport
            .start(ProviderHttpRequest {
                method: if body.is_some() { "POST" } else { "GET" },
                path,
                headers: vec![
                    ("Content-Type", "application/json"),
                    ("Accept", "application/json"),
                ],
                body: body.map(|v| v.to_string().into_bytes()).unwrap_or_default(),
                max_response_bytes: limit,
            })
            .map_err(|_| ModelFailure::ProviderError)?;
        let mut bytes = Vec::new();
        loop {
            self.remaining()?;
            match stream.poll() {
                TransportPoll::Pending => {}
                TransportPoll::Chunk(chunk) => bytes.extend_from_slice(&chunk),
                TransportPoll::End => break,
                TransportPoll::Failed(_) => return Err(ModelFailure::ProviderError),
            }
        }
        self.uncertain = false;
        parse_strict(&bytes, &JsonLimits::frame(limit)).map_err(|_| ModelFailure::MalformedResponse)
    }

    fn revalidate(&mut self) -> Result<(), ModelFailure> {
        let tags = self.exchange("/api/tags", None, MAX_WIRE)?;
        let models = tags
            .get("models")
            .and_then(Value::as_array)
            .ok_or(ModelFailure::Refused)?;
        let mut entries = models.iter().filter(|row| row["name"] == self.upstream);
        let row = entries.next().ok_or(ModelFailure::Refused)?;
        if entries.next().is_some()
            || row["digest"] != self.digest
            || remote(row)
            || row.get("model").is_some_and(|v| v != &self.upstream)
        {
            return Err(ModelFailure::Refused);
        }
        let show = self.exchange("/api/show", Some(json!({"model": self.upstream})), MAX_WIRE)?;
        if remote(&show)
            || !show["capabilities"]
                .as_array()
                .is_some_and(|caps| caps.iter().any(|cap| cap == "completion"))
        {
            return Err(ModelFailure::Refused);
        }
        Ok(())
    }

    fn propose(&mut self, prompt: &str, limit: usize) -> Result<Vec<u8>, ModelFailure> {
        self.revalidate()?;
        let body = json!({
            "model":self.upstream, "stream":false, "n":1, "temperature":0,
            "max_tokens":limit.min(4096),
            "messages":[{"role":"user","content":prompt}]
        });
        let reply = self.exchange("/v1/chat/completions", Some(body), MAX_WIRE)?;
        let malformed = ModelFailure::MalformedResponse;
        if reply["model"] != self.upstream || reply.get("error").is_some() {
            return Err(malformed);
        }
        let Some([choice]) = reply
            .get("choices")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        else {
            return Err(malformed);
        };
        let message = &choice["message"];
        if choice["finish_reason"] != "stop"
            || message["role"] != "assistant"
            || ["tool_calls", "function_call", "refusal"]
                .iter()
                .any(|key| !message[*key].is_null())
        {
            return Err(malformed);
        }
        let text = message["content"]
            .as_str()
            .ok_or(ModelFailure::MalformedResponse)?;
        self.answer_bytes = text.len().min(limit);
        if text.is_empty() || text.len() > limit {
            return Err(ModelFailure::MalformedResponse);
        }
        self.remaining()?;
        // No trimming, fence removal or synthetic LF. The ordinary checked
        // proposal decoder owns canonical bytes, schema and effect admission.
        Ok(text.as_bytes().to_vec())
    }
}

fn remote(value: &Value) -> bool {
    ["remote_host", "remote_model"]
        .iter()
        .any(|key| value.get(*key).is_some_and(|v| !v.is_null() && v != ""))
}

impl LocalProposalHandler for LocalModel {
    fn uncertain(&self) -> bool {
        self.uncertain
    }

    fn invoke_local(&mut self, prompt: &str, max_response_bytes: usize) -> ModelInvocationOutcome {
        self.answer_bytes = 0;
        match self.propose(prompt, max_response_bytes) {
            Ok(bytes) => ModelInvocationOutcome::Settled(bytes),
            Err(failure) => ModelInvocationOutcome::Failed {
                failure,
                attempted_bytes: self.answer_bytes,
            },
        }
    }
}
