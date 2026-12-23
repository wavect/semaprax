//! Names the authored operations behind an owned-byte allocation refusal.

use std::collections::{BTreeMap, BTreeSet};

use super::{CapacityFlow, FunctionCapacityInput};

/// The allocating builtins `flow` reaches, through calls, in byte order.
/// Runs only while a refusal is rendered; each function is visited once.
pub(super) fn named(
    flow: &CapacityFlow,
    functions: &BTreeMap<&str, &FunctionCapacityInput>,
) -> String {
    let mut names = BTreeSet::new();
    let mut reads_stdin = false;
    let mut called = BTreeSet::new();
    let mut pending = vec![flow];
    while let Some(flow) = pending.pop() {
        match flow {
            CapacityFlow::BytesCopy { operation, .. } => {
                names.insert(*operation);
            }
            CapacityFlow::StdinRead { .. } => reads_stdin = true,
            CapacityFlow::Call { callee, .. } => {
                if called.insert(callee.as_str()) {
                    pending.extend(functions.get(callee.as_str()).map(|input| &input.execution));
                }
            }
            CapacityFlow::Sequence(children) | CapacityFlow::Alternative(children) => {
                pending.extend(children);
            }
            CapacityFlow::Loop { condition, body }
            | CapacityFlow::FiniteOwnedLoop {
                condition, body, ..
            }
            | CapacityFlow::FusedConstruction {
                condition, body, ..
            } => pending.extend([condition.as_ref(), body.as_ref()]),
            CapacityFlow::Empty
            | CapacityFlow::StdoutWrite { .. }
            | CapacityFlow::StderrWrite { .. }
            | CapacityFlow::StdoutAppend { .. }
            | CapacityFlow::StderrAppend { .. } => {}
        }
    }
    if names.is_empty() && reads_stdin {
        names.insert("stdin_read");
    }
    names.into_iter().collect::<Vec<_>>().join(", ")
}

/// Builds one copy node for the controls that run against both this receiver
/// and the retained earlier one, whose node has no operation name. A standard
/// conversion needs no import, so the shared controls compile wherever a
/// harness mounts them.
#[cfg(test)]
impl From<(&str, u64)> for CapacityFlow {
    fn from((site, conservative_payload_bytes): (&str, u64)) -> Self {
        Self::BytesCopy {
            site: site.to_owned(),
            operation: "bytes_copy",
            conservative_payload_bytes,
        }
    }
}

#[cfg(test)]
impl From<(&str, u64)> for super::before::CapacityFlow {
    fn from((site, conservative_payload_bytes): (&str, u64)) -> Self {
        Self::BytesCopy {
            site: site.to_owned(),
            conservative_payload_bytes,
        }
    }
}
