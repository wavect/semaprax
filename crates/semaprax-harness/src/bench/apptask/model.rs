//! Model access. Real trials go to a loopback endpoint that speaks the Ollama
//! `/api/generate` shape: Ollama itself (small model) or a loopback shim in
//! front of the Claude Code CLI (larger model). The [spend ledger](super::ledger)
//! refuses a call that could cross the cap and counts the provider's own
//! reported cost; it is the authority the campaign obeys, and the shim keeps a
//! second, independent ledger.

pub use super::ledger::{Metered, MeteredRun, Reservation, SpendLedger};
use crate::bench::pilot::http_with;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Generation {
    pub text: String,
    /// Provider-reported usage; `None` is unavailable, never zero.
    pub provider_in: Option<u64>,
    pub provider_out: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    /// Provider-reported cost in USD; `None` for a local model (no billing).
    pub cost_usd: Option<f64>,
    pub latency_ms: u64,
}

#[derive(Clone, Debug)]
pub enum ModelError {
    /// The ledger refused the call: nothing was sent.
    Budget(String),
    /// The ledger could not be saved. The call may have been sent and billed,
    /// so the campaign must stop without recording the trial.
    Ledger(String),
    /// Transport or provider failure (a failed attempt, still recorded).
    Failed(String),
    /// No gradable reply, but the provider reported usage or cost for the call
    /// (`usage.text` is empty). `truncated`: the model ran into its output
    /// limit, which is an unsuccessful answer and not a provider failure.
    Reported {
        reason: String,
        truncated: bool,
        usage: Box<Generation>,
    },
}

pub trait ModelClient: Send + Sync {
    fn generate(&self, prompt: &str, seed: u64) -> Result<Generation, ModelError>;
}

#[derive(Clone, Debug)]
pub struct HttpModel {
    pub addr: String,
    pub name: String,
    pub temperature: f64,
    pub num_ctx: u32,
    pub num_predict: u32,
    pub timeout: Duration,
}

impl ModelClient for HttpModel {
    fn generate(&self, prompt: &str, seed: u64) -> Result<Generation, ModelError> {
        if !(self.addr.starts_with("127.0.0.1:") || self.addr.starts_with("localhost:")) {
            return Err(ModelError::Failed("model endpoint must be loopback".into()));
        }
        let body = json!({"model": self.name, "prompt": prompt, "stream": false,
            "options": {"temperature": self.temperature, "seed": seed, "num_ctx": self.num_ctx, "num_predict": self.num_predict}});
        let t0 = Instant::now();
        let raw = http_with(
            &self.addr,
            "POST",
            "/api/generate",
            &body.to_string(),
            self.timeout,
        )
        .map_err(ModelError::Failed)?;
        let v: Value = serde_json::from_str(&raw)
            .map_err(|e| ModelError::Failed(format!("bad response: {e}")))?;
        if v["refused"].as_bool() == Some(true) {
            return Err(ModelError::Budget(
                v["reason"]
                    .as_str()
                    .unwrap_or("shim ledger refused")
                    .to_string(),
            ));
        }
        let u = &v["usage"];
        let provider_in = u["input_tokens"]
            .as_u64()
            .or_else(|| v["prompt_eval_count"].as_u64());
        let mut g = Generation {
            text: String::new(),
            provider_in,
            provider_out: u["output_tokens"]
                .as_u64()
                .or_else(|| v["eval_count"].as_u64()),
            cache_read: u["cache_read_input_tokens"].as_u64(),
            cache_write: u["cache_creation_input_tokens"].as_u64(),
            cost_usd: v["cost_usd"].as_f64(),
            latency_ms: t0.elapsed().as_millis() as u64,
        };
        let reason = match (&v["error"], v["response"].as_str()) {
            (Value::Null, Some(text)) => {
                g.text = text.to_string();
                return Ok(g);
            }
            (Value::Null, None) => "provider reply carries no `response`".to_string(),
            (Value::String(e), _) => e.clone(),
            (e, _) => e.to_string(),
        };
        let reported = [g.provider_in, g.provider_out, g.cache_read, g.cache_write]
            .iter()
            .any(Option::is_some)
            || g.cost_usd.is_some();
        Err(if reported {
            ModelError::Reported {
                reason,
                truncated: false,
                usage: Box::new(g),
            }
        } else {
            ModelError::Failed(reason)
        })
    }
}

/// Deterministic model for tests: answers by calling a closure.
pub struct Scripted<F: Fn(&str, u64) -> Result<Generation, ModelError> + Send + Sync>(pub F);

impl<F: Fn(&str, u64) -> Result<Generation, ModelError> + Send + Sync> ModelClient for Scripted<F> {
    fn generate(&self, prompt: &str, seed: u64) -> Result<Generation, ModelError> {
        (self.0)(prompt, seed)
    }
}
