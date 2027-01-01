//! The two draws of host randomness (`random_ops`). Only the requested size is
//! noted in an effect trace; the bytes go to the program and nowhere else.
use super::{effect_trace, Environment, Evaluator, Flow, OwnedBytesValue, Value};
use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Op};
use std::sync::Arc;

fn failure(code: u32) -> Flow {
    Flow::Failure(
        NormalizedStatus::try_new(
            crate::random_ops::STATUS_DOMAIN,
            code,
            StatusClass::Adapter,
            Retryability::Known(false),
        )
        .expect("closed host randomness status"),
    )
}

impl Evaluator<'_> {
    pub(super) fn evaluate_host_random(
        &mut self,
        call: &ResolvedHostCommandCall,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let count = match (call.operation, call.args.as_slice()) {
            (Op::HostRandomBytes, [count]) => match self.evaluate(count, environment, depth)? {
                Value::Usize(count) => Some(count),
                _ => return Err(Flow::Guard("ill-typed host_random_bytes count")),
            },
            (Op::HostUuidV4, []) => None,
            _ => return Err(Flow::Guard("invalid host randomness arity")),
        };
        // Room for the result is settled before anything is drawn.
        let allocation = self
            .next_byte_allocation
            .checked_add(1)
            .filter(|next| *next <= crate::byte_data_capacity::MAX_BYTES_COPY_SITES)
            .ok_or(Flow::Guard("host randomness exceeds the owned byte sites"))?;
        self.allocated_byte_payload
            .checked_add(crate::random_ops::result_capacity(call.operation))
            .filter(|total| *total <= crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES)
            .ok_or(Flow::Guard(
                "host randomness exceeds the owned byte payload",
            ))?;
        let random = self
            .command_input
            .as_mut()
            .and_then(|input| input.random.as_deref_mut())
            .ok_or(Flow::Guard(
                "host randomness reached an evaluator without a grant",
            ))?;
        effect_trace::note(crate::command_io_ops::name(call.operation), || {
            count
                .map(effect_trace::EffectOperand::Number)
                .into_iter()
                .collect()
        });
        let bytes = match count {
            Some(count) => random.bytes(count),
            None => random.uuid(),
        }
        .map_err(failure)?;
        self.next_byte_allocation = allocation;
        self.allocated_byte_payload += bytes.len() as u64;
        Ok(Value::Bytes(OwnedBytesValue {
            allocation,
            bytes: Arc::<[u8]>::from(bytes).into(),
        }))
    }
}
