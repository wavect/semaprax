//! Opt-in confidentiality checks before a bounded command touches its providers.
//! The trusted host supplies the policy. Approval never grants an operation.

mod prompt;
mod walk;

pub use prompt::{prompt_digest, PromptAdapter};

use crate::{ast::Program, graph, hir};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
pub enum Source {
    #[serde(rename = "process.args.read")]
    Args,
    #[serde(rename = "process.stdin.read")]
    Stdin,
    #[serde(rename = "fs.read")]
    File,
    #[serde(rename = "network.read")]
    Network,
    #[serde(rename = "process.environment.read")]
    Environment,
    #[serde(rename = "ai.prompt")]
    Prompt,
}

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
enum Sink {
    #[serde(rename = "process.stdout.write")]
    Stdout,
    #[serde(rename = "process.stderr.write")]
    Stderr,
    #[serde(rename = "fs.write")]
    File,
    #[serde(rename = "network.write")]
    Network,
    #[serde(rename = "ai.prompt")]
    Prompt,
}

/// Deliberately carries no program value, request, provider error or path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Denial {
    InvalidPolicy,
    Incomplete,
    Denied,
    Execution,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    source: Source,
    sink: Sink,
    entry: String,
    revision: String,
    review: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    protect: Vec<Source>,
    release: Vec<Release>,
}

/// A release applies to one reviewed entry and revision, per source and sink.
/// The host controls the review process and ensures the policy is trusted.
#[derive(Deserialize)]
#[serde(try_from = "Wire")]
pub struct Policy {
    protect: BTreeSet<Source>,
    release: Vec<Release>,
}

fn valid_name(s: &str) -> bool {
    (1..=256).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
}

impl TryFrom<Wire> for Policy {
    type Error = &'static str;
    fn try_from(wire: Wire) -> Result<Self, Self::Error> {
        let protect: BTreeSet<_> = wire.protect.iter().copied().collect();
        if protect.is_empty() || protect.len() != wire.protect.len() || wire.release.len() > 128 {
            return Err("invalid flow policy");
        }
        let mut keys = BTreeSet::new();
        for r in &wire.release {
            if !protect.contains(&r.source)
                || !valid_name(&r.entry)
                || !valid_name(&r.review)
                || !r.revision.strip_prefix("sha256:").is_some_and(|s| {
                    s.len() == 64
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
                || !keys.insert((r.source, r.sink, &r.entry, &r.revision))
            {
                return Err("invalid flow release");
            }
        }
        Ok(Self {
            protect,
            release: wire.release,
        })
    }
}

impl Policy {
    /// Require named JSON objects, then parse original bytes to catch duplicate fields.
    pub fn from_json(bytes: &[u8]) -> Result<Self, Denial> {
        if bytes.len() > 65_536
            || !serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|v| {
                v.is_object()
                    && v["release"]
                        .as_array()
                        .is_some_and(|a| a.iter().all(serde_json::Value::is_object))
            })
        {
            return Err(Denial::InvalidPolicy);
        }
        serde_json::from_slice(bytes).map_err(|_| Denial::InvalidPolicy)
    }

    fn check_sink(
        &self,
        labels: &BTreeSet<Source>,
        sink: Sink,
        entry: &str,
        revision: &str,
    ) -> Result<(), Denial> {
        for &source in labels.intersection(&self.protect) {
            if !self.release.iter().any(|r| {
                r.source == source && r.sink == sink && r.entry == entry && r.revision == revision
            }) {
                return Err(Denial::Denied);
            }
        }
        Ok(())
    }

    /// Check the exact resolved program returned to the trusted caller.
    /// The caller must execute this value at this entry, with ordinary grants.
    pub fn resolve(&self, source: &Program, entry: &str) -> Result<hir::ResolvedProgram, Denial> {
        let program = hir::resolve(source).map_err(|_| Denial::Incomplete)?;
        walk::check(&program, entry, self, &graph::revision(source))?;
        Ok(program)
    }

    /// Apply the flow policy before the first file provider callback.
    pub fn execute_filesystem(
        &self,
        source: &Program,
        entry: &str,
        provider: &mut dyn crate::filesystem_provider::FileProvider,
        max_steps: usize,
    ) -> Result<crate::interpreter::CommandEvaluation, Denial> {
        let program = self.resolve(source, entry)?;
        super::execute_filesystem_command(&program, entry, provider, max_steps)
            .map_err(|_| Denial::Execution)
    }

    /// Apply the flow policy before connection, transfer or output.
    pub fn execute_network(
        &self,
        source: &Program,
        entry: &str,
        input: &super::HostedCommandInput,
        provider: &mut dyn crate::network_provider::NetworkProvider,
        max_steps: usize,
    ) -> Result<super::HostedCommandResult, Denial> {
        let program = self.resolve(source, entry)?;
        super::execute_network_command(&program, entry, input, provider, max_steps)
            .map_err(|_| Denial::Execution)
    }
}
