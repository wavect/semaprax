//! Bounded host execution of a checked linear byte pipeline.
//!
//! The single-input SEMAPRAX function remains the source of truth. This
//! adapter admits just a closed chain and overlaps independent invocations.
//! Each stage uses a fresh retained interpreter call. No language value,
//! loan, host handle or evaluator crosses a thread boundary.

mod queue;
mod stages;

use crate::conformance::NormalizedStatus;
use crate::diagnostic::Diagnostic;
use crate::hir;
use queue::Hub;
pub use queue::{Cancellation, Stats};
use stages::Stages;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::thread;

const MAX_ITEMS: usize = 256;
const ITEM_BYTES: usize = crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES as usize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub workers: usize,
    /// Message and byte bounds apply independently to each unidirectional lane.
    pub capacity: usize,
    pub byte_limit: usize,
    /// Interpreter instruction budget per stage, per message.
    pub max_steps: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Produce,
    Transform,
    Consume,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Language(NormalizedStatus),
    Steps,
    Depth,
    Rejected,
    Panicked,
    TooLarge,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum End {
    Complete,
    Cancelled,
    ConsumerClosed,
    ConsumerPanicked,
    Failed {
        index: usize,
        stage: Stage,
        failure: Failure,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Report {
    /// Only the contiguous prefix offered to the consumer.
    pub values: Vec<i64>,
    pub end: End,
    pub inbound: Stats,
    pub outbound: Stats,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Configuration,
    InputTooLarge,
    Start,
    ThreadPanicked,
    MissingResult,
}

pub struct Pipeline<'a>(Stages<'a>);

type Payload = Result<Box<[u8]>, (Stage, Failure)>;

struct Message {
    index: usize,
    payload: Payload,
}

impl Message {
    fn apply(
        self,
        stage: Stage,
        limit: usize,
        action: impl FnOnce(Vec<u8>) -> Result<Vec<u8>, Failure>,
    ) -> Self {
        let payload = self.payload.and_then(|data| {
            let result = action(data.into_vec()).map_err(|error| (stage, error))?;
            if result.len() > limit.min(ITEM_BYTES) {
                return Err((stage, Failure::TooLarge));
            }
            Ok(result.into_boxed_slice())
        });
        Self {
            index: self.index,
            payload,
        }
    }

    fn send(self, hub: &Hub<Self>, lane: usize) -> bool {
        let charge = self.payload.as_ref().map_or(0, |bytes| bytes.len());
        hub.send(lane, self, charge).is_ok()
    }
}

// Any unwinding worker must wake blocked peers before the scope can join.
fn guarded<T>(cancel: &Cancellation, run: impl FnOnce() -> T) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|_| {
        cancel.cancel();
        Error::ThreadPanicked
    })
}

impl<'a> Pipeline<'a> {
    pub fn prepare(program: &'a hir::ResolvedProgram, id: &str) -> Result<Self, Vec<Diagnostic>> {
        Stages::prepare(program, id).map(Self)
    }

    /// The caller owns the observer. Returning false ends delivery after this
    /// value. Cancellation wakes blocked endpoints and drains active calls.
    /// Use a fresh cancellation token for each independent invocation.
    pub fn run(
        &self,
        config: Config,
        inputs: Vec<Vec<u8>>,
        cancel: &Cancellation,
        mut consumer: impl FnMut(usize, i64) -> bool,
    ) -> Result<Report, Error> {
        let Config {
            workers,
            capacity,
            byte_limit,
            max_steps,
        } = config;
        let count = inputs.len();
        if !(1..=4).contains(&workers)
            || !(1..=64).contains(&capacity)
            || !(1..=1_048_576).contains(&byte_limit)
            || !(1..=1_000_000).contains(&max_steps)
            || count > MAX_ITEMS
        {
            return Err(Error::Configuration);
        }
        if inputs
            .iter()
            .any(|item| item.len() > byte_limit.min(ITEM_BYTES))
        {
            return Err(Error::InputTooLarge);
        }
        let inbound = Hub::<Message>::new(workers, capacity, byte_limit, cancel);
        let outbound = Hub::<Message>::new(workers, capacity, byte_limit, cancel);
        let mut values = Vec::with_capacity(count);
        let end = if cancel.is_cancelled() {
            End::Cancelled
        } else if count == 0 {
            End::Complete
        } else {
            thread::scope(|scope| {
                let start_failed = |_| {
                    cancel.cancel();
                    Error::Start
                };
                let mut handles = Vec::with_capacity(workers + 1);
                for lane in 0..workers {
                    let (rx, tx) = (&inbound, &outbound);
                    handles.push(
                        thread::Builder::new()
                            .spawn_scoped(scope, move || {
                                guarded(cancel, || {
                                    'items: while let Some(mut item) = rx.receive(lane) {
                                        if cancel.is_cancelled() {
                                            break;
                                        }
                                        for index in 0..self.0.transform_count() {
                                            if cancel.is_cancelled() {
                                                break 'items;
                                            }
                                            item = item.apply(Stage::Transform, byte_limit, |v| {
                                                self.0.transform(index, v, max_steps)
                                            });
                                            if item.payload.is_err() {
                                                break;
                                            }
                                        }
                                        if !item.send(tx, lane) {
                                            break;
                                        }
                                    }
                                    tx.close(lane);
                                })
                            })
                            .map_err(start_failed)?,
                    );
                }
                let tx = &inbound;
                handles.push(
                    thread::Builder::new()
                        .spawn_scoped(scope, move || {
                            guarded(cancel, || {
                                for (index, data) in inputs.into_iter().enumerate() {
                                    if cancel.is_cancelled() {
                                        break;
                                    }
                                    let item = Message {
                                        index,
                                        payload: Ok(data.into_boxed_slice()),
                                    }
                                    .apply(
                                        Stage::Produce,
                                        byte_limit,
                                        |v| self.0.produce(v, max_steps),
                                    );
                                    if !item.send(tx, index % workers) {
                                        break;
                                    }
                                }
                                for lane in 0..workers {
                                    tx.close(lane)
                                }
                            })
                        })
                        .map_err(start_failed)?,
                );
                let end = guarded(cancel, || {
                    self.drain(
                        &outbound,
                        count,
                        max_steps,
                        cancel,
                        &mut values,
                        &mut consumer,
                    )
                })?;
                if !matches!(end, Ok(End::Complete)) {
                    cancel.cancel()
                }
                for handle in handles {
                    handle.join().map_err(|_| Error::ThreadPanicked)??;
                }
                end
            })?
        };
        Ok(Report {
            end,
            values,
            inbound: inbound.stats(),
            outbound: outbound.stats(),
        })
    }

    fn drain(
        &self,
        rx: &Hub<Message>,
        count: usize,
        steps: usize,
        cancel: &Cancellation,
        values: &mut Vec<i64>,
        consumer: &mut impl FnMut(usize, i64) -> bool,
    ) -> Result<End, Error> {
        // Bound reordering independently of the queues. Always free a ready
        // lane, even when the head item is still in a different worker.
        let mut pending: Vec<Option<Payload>> = (0..count).map(|_| None).collect();
        while values.len() < count {
            let Some((_, item)) = rx.select() else {
                return if cancel.is_cancelled() {
                    Ok(End::Cancelled)
                } else {
                    Err(Error::MissingResult)
                };
            };
            if item.index < values.len() || item.index >= count || pending[item.index].is_some() {
                return Err(Error::MissingResult);
            }
            pending[item.index] = Some(item.payload);
            while values.len() < count {
                let index = values.len();
                let Some(payload) = pending[index].take() else {
                    break;
                };
                if cancel.is_cancelled() {
                    return Ok(End::Cancelled);
                }
                let result = payload.and_then(|bytes| {
                    self.0
                        .consume(bytes.into_vec(), steps)
                        .map_err(|failure| (Stage::Consume, failure))
                });
                let value = match result {
                    Ok(value) => value,
                    Err((stage, failure)) => {
                        return Ok(End::Failed {
                            index,
                            stage,
                            failure,
                        })
                    }
                };
                if cancel.is_cancelled() {
                    return Ok(End::Cancelled);
                }
                values.push(value);
                match catch_unwind(AssertUnwindSafe(|| consumer(index, value))) {
                    Ok(true) => {}
                    Ok(false) => return Ok(End::ConsumerClosed),
                    Err(_) => return Ok(End::ConsumerPanicked),
                }
            }
        }
        Ok(End::Complete)
    }
}
