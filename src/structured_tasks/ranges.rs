//! Run pure SEMAPRAX functions on disjoint parts of one Rust-owned buffer.
//! Only the absolute index and the current byte cross into the interpreter.
//! Each worker owns exclusive Rust slices until its lexical scope ends.
mod engine;

use super::checked;
pub use super::pipeline::{Cancellation, Failure};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, OwnershipMode, ResolvedProgram, ResolvedType};
use crate::interpreter::retained_call::{
    prepare_retained_call, PreparedRetainedCall, RetainedValue, WorkerEvaluator,
};
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};

const BYTE_LIMIT: usize = crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES as usize;

#[derive(Clone, Debug)]
pub struct Region<'a> {
    /// Nonempty half-open interval of absolute byte offsets.
    pub bytes: Range<usize>,
    /// Persistent ID of a pure `fn(usize, u8) -> u8`.
    pub callback: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    /// One through four evaluator threads. A region stays on one thread.
    pub workers: usize,
    /// Interpreter instruction budget per byte, from 1 to 1,000,000.
    pub max_steps: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Configuration,
    InputTooLarge,
    OutOfBounds,
    Cancelled,
    Start,
    ThreadPanicked,
    Failed { index: usize, failure: Failure },
}

struct Job {
    bytes: Range<usize>,
    callback: usize,
}

/// An immutable plan bound to the exact program that supplied the callbacks.
pub struct ByteTransform<'a> {
    program: &'a ResolvedProgram,
    callbacks: Vec<PreparedRetainedCall>,
    jobs: Vec<Job>,
}

impl<'a> ByteTransform<'a> {
    /// Validate up to 64 disjoint regions before accepting any work.
    /// Adjacent regions and repeated function IDs are permitted.
    pub fn prepare(
        program: &'a ResolvedProgram,
        regions: &[Region<'_>],
    ) -> Result<Self, Vec<Diagnostic>> {
        if regions.len() > super::MAX_RUNTIME_TASKS {
            return Err(refuse("byte transform accepts at most 64 regions"));
        }
        let mut ordered: Vec<_> = regions.iter().collect();
        ordered.sort_by_key(|r| r.bytes.start);
        let mut end = 0;
        for region in &ordered {
            if region.bytes.is_empty() || region.bytes.end > BYTE_LIMIT || region.bytes.start < end
            {
                return Err(refuse(
                    "byte ranges must be nonempty, disjoint and within 0..65536",
                ));
            }
            end = region.bytes.end;
        }
        if ordered.is_empty() {
            hir::validate(program).map_err(|error| vec![error])?;
            hir::analyze_byte_data_capacity(program).map_err(|error| vec![error])?;
        }
        let mut ids = Vec::new();
        let mut callbacks = Vec::new();
        let mut jobs = Vec::with_capacity(ordered.len());
        for region in ordered {
            let callback = match ids.iter().position(|id| *id == region.callback) {
                Some(index) => index,
                None => {
                    let prepared = prepare_retained_call(program, region.callback)?;
                    let admitted = program
                        .functions
                        .iter()
                        .find(|f| f.id.as_str() == region.callback)
                        .is_some_and(|f| {
                            matches!(&f.params[..], [index, byte]
                                if index.ty == ResolvedType::Usize && byte.ty == ResolvedType::U8
                                    && index.ownership == OwnershipMode::Value
                                    && byte.ownership == OwnershipMode::Value)
                                && f.return_type == ResolvedType::U8
                        });
                    if !admitted || !checked::closure_is_pure(program, &prepared) {
                        return Err(refuse(format!(
                            "byte callback `{}` must be a pure fn(usize, u8) -> u8",
                            region.callback
                        )));
                    }
                    ids.push(region.callback);
                    callbacks.push(prepared);
                    callbacks.len() - 1
                }
            };
            jobs.push(Job {
                bytes: region.bytes.clone(),
                callback,
            });
        }
        Ok(Self {
            program,
            callbacks,
            jobs,
        })
    }

    /// Consume up to 65,536 bytes and return the same allocation on success.
    /// No error returns partial output. Cancellation is cooperative at byte
    /// boundaries. Of competing language failures the lowest offset wins.
    pub fn apply(
        &self,
        config: Config,
        input: Vec<u8>,
        cancel: &Cancellation,
    ) -> Result<Vec<u8>, Error> {
        if !(1..=4).contains(&config.workers) || !(1..=1_000_000).contains(&config.max_steps) {
            return Err(Error::Configuration);
        }
        if input.len() > BYTE_LIMIT {
            return Err(Error::InputTooLarge);
        }
        if self
            .jobs
            .last()
            .is_some_and(|job| job.bytes.end > input.len())
        {
            return Err(Error::OutOfBounds);
        }
        engine::run(
            config,
            input,
            &self.jobs,
            cancel,
            |worker, id, index, byte| {
                let args = [RetainedValue::Usize(index as u64), RetainedValue::U8(byte)];
                let result = catch_unwind(AssertUnwindSafe(|| {
                    worker.evaluate(self.program, &self.callbacks[id], &args, config.max_steps)
                }))
                .map_err(|_| Failure::Panicked)?;
                match checked::normalize(result)? {
                    RetainedValue::U8(value) => Ok(value),
                    _ => Err(Failure::Rejected),
                }
            },
        )
    }
}

fn refuse(message: impl Into<String>) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-H010", message.into())]
}
