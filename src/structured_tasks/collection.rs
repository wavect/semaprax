//! Ordered parallel map and exact left fold over typed, bounded vectors.
//!
//! The host supplies data and the two stable identities. Neither operation
//! takes an ambient Rust callback or passes live interpreter values to peers.
mod callbacks;
mod engine;

pub use super::pipeline::{Cancellation, Failure};
use crate::{diagnostic::Diagnostic, hir::ResolvedProgram};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    /// Includes the caller.
    pub workers: usize,
    /// Number of consecutive elements to claim at once.
    pub chunk: usize,
    /// Per invocation of the checked map function.
    pub max_steps: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Configuration,
    InputTooLarge,
    Cancelled,
    Failed { index: usize, failure: Failure },
}

const MAX_ITEMS: usize = 256;

pub struct Collection<'a>(callbacks::Callbacks<'a>);

impl<'a> Collection<'a> {
    /// Bind both callbacks to the same checked revision before admitting work.
    pub fn prepare(
        program: &'a ResolvedProgram,
        map_id: &str,
        fold_id: &str,
    ) -> Result<Self, Vec<Diagnostic>> {
        callbacks::Callbacks::prepare(program, map_id, fold_id).map(Self)
    }

    /// Move owned inputs once, publishing only a complete result in input order.
    pub fn map(
        &self,
        config: Config,
        inputs: Vec<Vec<u8>>,
        cancel: &Cancellation,
    ) -> Result<Vec<i64>, Error> {
        if !(1..=4).contains(&config.workers)
            || !(1..=64).contains(&config.chunk)
            || !(1..=1_000_000).contains(&config.max_steps)
            || inputs.len() > MAX_ITEMS
        {
            return Err(Error::Configuration);
        }
        if inputs
            .iter()
            .any(|item| item.len() > crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES as usize)
        {
            return Err(Error::InputTooLarge);
        }
        engine::ordered(config, inputs, cancel, |item| {
            self.0.map(item, config.max_steps)
        })
    }

    /// Apply fold(accumulator, item) in ascending index order. No tree merge or
    /// identity shortcut is sound for an arbitrary checked function.
    pub fn fold(
        &self,
        initial: i64,
        inputs: Vec<i64>,
        max_steps: usize,
        cancel: &Cancellation,
    ) -> Result<i64, Error> {
        if !(1..=1_000_000).contains(&max_steps) || inputs.len() > MAX_ITEMS {
            return Err(Error::Configuration);
        }
        let mut acc = initial;
        for (index, item) in inputs.into_iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let next = self.0.fold(acc, item, max_steps);
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            acc = next.map_err(|failure| Error::Failed { index, failure })?;
        }
        if cancel.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(acc)
        }
    }
}
