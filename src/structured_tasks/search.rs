//! Cooperative checkpoints for a bounded, pure binary search.
//!
//! The Rust host owns the tree and cancellation. The program supplies the
//! checked leaf and combine callbacks. A portable source projection emits
//! the same tree with an explicit logical cutoff for independent replay.
mod budget;
mod engine;
mod projection;
use super::checked;
pub use super::pipeline::{Cancellation, Failure};
use crate::{
    diagnostic::Diagnostic,
    hir::{self, OwnershipMode, ResolvedType},
    interpreter::retained_call::{prepare_retained_call, PreparedRetainedCall, RetainedValue},
};
pub use budget::{Budget, Reason};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub workers: usize,
    pub max_steps: usize,
    pub budget: Budget,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Complete(i64),
    Cancelled { point: usize, reason: Reason },
    Failed { point: usize, failure: Failure },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    source: [u8; 32],
    config: Config,
    outcome: Outcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Configuration,
    Drift,
    Diverged,
}

impl Receipt {
    pub fn outcome(&self) -> &Outcome {
        &self.outcome
    }
    pub fn config(&self) -> Config {
        self.config
    }
    /// An additive decision for a task schedule. Never a dispatch grant.
    pub fn decision(&self) -> serde_json::Value {
        let config = self.config;
        let (point, reason, detail) = match &self.outcome {
            Outcome::Complete(value) => (None, "complete", serde_json::json!(value)),
            Outcome::Cancelled {
                point,
                reason: Reason::Parent,
            } => (Some(*point), "parent", serde_json::Value::Null),
            Outcome::Cancelled {
                point,
                reason: Reason::Child(seed),
            } => (Some(*point), "child", serde_json::json!(seed)),
            Outcome::Cancelled {
                point,
                reason: Reason::External,
            } => (Some(*point), "external", serde_json::Value::Null),
            Outcome::Failed {
                point,
                failure: Failure::Language(status),
            } => (
                Some(*point),
                "language",
                serde_json::json!([status.domain_id(), status.code()]),
            ),
            Outcome::Failed { point, failure } => (
                Some(*point),
                "guard",
                serde_json::json!(format!("{failure:?}")),
            ),
        };
        let location = point.and_then(|p| config.budget.locate(p));
        serde_json::json!({
            "schema":"semaprax.task-checkpoint.v1",
            "source":self.source.iter().map(|b|format!("{b:02x}")).collect::<String>(),
            "workers":config.workers,"max_steps":config.max_steps,
            "depth":config.budget.depth,"points":config.budget.points,"child":config.budget.child,
            "ordinal":point,"seed":location.map(|p|p.0),
            "phase":location.map(|p|if p.1 {"join"}else{"enter"}),
            "reason":reason,"detail":detail,
        })
    }
}

pub struct Search {
    source: String,
    digest: [u8; 32],
    program: hir::ResolvedProgram,
    leaf: PreparedRetainedCall,
    combine: PreparedRetainedCall,
}

impl Search {
    /// Supply a module with two explicit callbacks and no entry point.
    pub fn prepare(source: &str) -> Result<Self, Vec<Diagnostic>> {
        let text = format!("{source}\n{}", projection::project(0, 2));
        let ast = crate::parse(&text, "search.spx").map_err(|e| vec![e])?;
        let program = hir::resolve(&ast)?;
        let prepare = |id: &str, name: &str, count: usize| {
            let call = prepare_retained_call(&program, id)?;
            let valid = program
                .functions
                .iter()
                .find(|f| f.id.as_str() == id)
                .is_some_and(|f| {
                    f.name == name
                        && f.return_type == ResolvedType::I64
                        && f.params.len() == count
                        && f.params.iter().all(|p| {
                            p.ty == ResolvedType::I64 && p.ownership == OwnershipMode::Value
                        })
                });
            if !valid
                || !checked::closure_is_pure(&program, &call)
                || call
                    .function_ids()
                    .any(|id| id.starts_with("search.projection."))
            {
                return Err(vec![Diagnostic::io("SPX-H012",format!("search callback `{id}` requires a closed pure i64 signature with {count} scalar inputs"))]);
            }
            Ok(call)
        };
        let leaf = prepare("search.leaf", "leaf", 1)?;
        let combine = prepare("search.combine", "combine", 2)?;
        Ok(Self {
            source: source.to_owned(),
            digest: Sha256::digest(source.as_bytes()).into(),
            program,
            leaf,
            combine,
        })
    }

    pub fn run(&self, config: Config, cancel: &Cancellation) -> Result<Receipt, Error> {
        let (cutoff, reason) = config.budget.effective().ok_or(Error::Configuration)?;
        if !(1..=4).contains(&config.workers) || !(1..=1_000_000).contains(&config.max_steps) {
            return Err(Error::Configuration);
        }
        let outcome = self.execute(config, cancel, cutoff, reason);
        Ok(Receipt {
            source: self.digest,
            config,
            outcome,
        })
    }

    fn execute(
        &self,
        config: Config,
        cancel: &Cancellation,
        cutoff: usize,
        reason: Reason,
    ) -> Outcome {
        let call = |callback: &PreparedRetainedCall, args: &[RetainedValue]| match checked::call(
            &self.program,
            callback,
            args,
            config.max_steps,
        )? {
            RetainedValue::I64(v) => Ok(v),
            _ => Err(Failure::Rejected),
        };
        match engine::run(
            config.budget.depth,
            cutoff,
            config.workers,
            cancel,
            |seed| call(&self.leaf, &[RetainedValue::I64(seed)]),
            |a, b| {
                call(
                    &self.combine,
                    &[RetainedValue::I64(a), RetainedValue::I64(b)],
                )
            },
        ) {
            Ok(value) => Outcome::Complete(value),
            Err(engine::Stop::Cut(point)) => Outcome::Cancelled { point, reason },
            Err(engine::Stop::External(point)) => Outcome::Cancelled {
                point,
                reason: Reason::External,
            },
            Err(engine::Stop::Failed(point, failure)) => Outcome::Failed { point, failure },
        }
    }

    /// Check the exact source, then force logical decisions in one worker.
    /// No clock or external signal is sampled during replay.
    pub fn replay(&self, receipt: &Receipt) -> Result<String, Error> {
        if receipt.source != self.digest {
            return Err(Error::Drift);
        }
        let config = Config {
            workers: 1,
            ..receipt.config
        };
        let (limit, reason) = config.budget.effective().ok_or(Error::Configuration)?;
        let (cutoff, reason) = match receipt.outcome {
            Outcome::Cancelled {
                point,
                reason: Reason::External,
            } if point < limit => (point, Reason::External),
            _ => (limit, reason),
        };
        if self.execute(config, &Cancellation::new(), cutoff, reason) != receipt.outcome {
            return Err(Error::Diverged);
        }
        Ok(format!(
            "{}\n{}",
            self.source,
            projection::project(config.budget.depth, cutoff)
        ))
    }
}
