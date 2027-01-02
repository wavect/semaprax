//! Host for counter.spx. Each worker receives only its own scoped session.
use semaprax::hir::ResolvedProgram;
use semaprax::interpreter::ArgumentValue;
use semaprax::shared_state::{Publication, Refusal, Session, Settlement};

pub const KEY: &[u8] = b"counter";

/// Use a snapshot from this worker's previous read. A stale snapshot is safe.
/// The host and the checked application must both agree to retry a conflict.
pub fn increment_from(
    session: &mut Session,
    program: &ResolvedProgram,
    mut snapshot: Option<Vec<u8>>,
    retries: u8,
) -> Result<(Settlement, u16), Refusal> {
    let mut attempts = 0;
    loop {
        let observed = match snapshot.as_deref() {
            None => 0,
            Some([byte]) if *byte < u8::MAX => i64::from(*byte),
            _ => return Err(Refusal::Counter),
        };
        let args = [
            ArgumentValue::Bool(snapshot.is_some()),
            ArgumentValue::Int(observed),
        ];
        attempts += 1;
        let result = session.run_checked(program, "counter.increment", &args, 10_000)?;
        if result.publication != Publication::Conflict
            || result.source_result != Ok(1)
            || attempts > u16::from(retries)
        {
            return Ok((result, attempts));
        }
        snapshot = session.read(KEY)?;
    }
}
