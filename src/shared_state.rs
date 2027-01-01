//! Conditional updates for cooperating workers on an explicitly shared host.
//!
//! A session grants one exact byte key. The checked sequential channel carries
//! the expected and replacement bytes to the host. Only a publication outcome
//! returns to the program. The holder of the store is the trusted operator.
//! See `examples/shared-counter` for a complete read, increment and retry loop.

mod store;

pub use store::{Publication, PublicationFault, Refusal, Session, SharedStore};

use crate::hir::{DeclarationId, ResolvedProgram, ResolvedType};
use crate::interpreter::resumable::channel::{
    resume_sequential_channel_resumable_effect, run_sequential_channel_resumable_effect,
    valid_copy_channel_response, SequentialChannelResumableStep as Step,
};
use crate::interpreter::resumable::{ChannelField, ResumableChannelValue as Value};
use crate::interpreter::ArgumentValue;

/// The publication decision survives even if the program fails after the
/// operation. In particular a failed suffix cannot make an update retryable.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub struct Settlement {
    pub publication: Publication,
    pub source_result: Result<i64, Refusal>,
}

impl Session {
    /// Run one checked request. An outer refusal guarantees no publication.
    /// Inspect `Settlement::publication` before considering another attempt.
    /// The SDK never automatically retries, even when resumption fails.
    pub fn run_checked(
        &mut self,
        program: &ResolvedProgram,
        entry: &str,
        args: &[ArgumentValue],
        max_steps: usize,
    ) -> Result<Settlement, Refusal> {
        let start = run_sequential_channel_resumable_effect(program, entry, args, max_steps)
            .map_err(|_| Refusal::Channel)?;
        let Step::Suspended { continuation } = start.step else {
            return Err(Refusal::Channel);
        };
        let request = Request::decode(program, continuation.request())?;
        // Validate every alternative *before* a write can take effect.
        validate_answers(program, entry)?;
        let publication = self.replace(request.key, request.expected, request.replacement)?;
        let resumed = resume_sequential_channel_resumable_effect(
            program,
            entry,
            args,
            &continuation,
            &answer(publication),
            max_steps,
        );
        let source_result = match resumed.map(|evaluation| evaluation.step) {
            Ok(Step::Completed {
                result: ArgumentValue::Int(value),
                ..
            }) => Ok(value),
            _ => Err(Refusal::Channel),
        };
        Ok(Settlement {
            publication,
            source_result,
        })
    }
}

struct Request<'a> {
    key: &'a [u8],
    expected: Option<&'a [u8]>,
    replacement: &'a [u8],
}

impl<'a> Request<'a> {
    fn decode(program: &ResolvedProgram, value: &'a Value) -> Result<Self, Refusal> {
        let Value::RecordBytes {
            declaration,
            fields,
        } = value
        else {
            return Err(Refusal::Channel);
        };
        let schema = program
            .declarations
            .record_fields(declaration)
            .ok_or(Refusal::Channel)?;
        if declaration.as_str() != "shared.replace" || fields.len() != 4 || schema.len() != 4 {
            return Err(Refusal::Channel);
        }
        let (mut key, mut present, mut expected, mut replacement) = (None, None, None, None);
        for (field, value) in schema.iter().zip(fields) {
            match (field.id.as_str(), value) {
                ("shared.replace.key", ChannelField::Bytes(data)) => key = Some(data.as_slice()),
                ("shared.replace.present", ChannelField::Scalar(ArgumentValue::Bool(flag))) => {
                    present = Some(*flag)
                }
                ("shared.replace.expected", ChannelField::Bytes(data)) => {
                    expected = Some(data.as_slice())
                }
                ("shared.replace.replacement", ChannelField::Bytes(data)) => {
                    replacement = Some(data.as_slice())
                }
                _ => return Err(Refusal::Channel),
            }
        }
        let expected = expected.ok_or(Refusal::Channel)?;
        let present = present.ok_or(Refusal::Channel)?;
        if !present && !expected.is_empty() {
            return Err(Refusal::Invalid);
        }
        Ok(Self {
            key: key.ok_or(Refusal::Channel)?,
            expected: present.then_some(expected),
            replacement: replacement.ok_or(Refusal::Channel)?,
        })
    }
}

fn answer(publication: Publication) -> Value {
    let case = match publication {
        Publication::Applied => "shared.applied",
        Publication::Conflict => "shared.conflict",
        Publication::NotPublished => "shared.not-published",
        Publication::Uncertain => "shared.uncertain",
    };
    Value::Variant {
        declaration: DeclarationId::new("shared.publication"),
        case: DeclarationId::new(case),
        fields: Vec::new(),
    }
}

fn validate_answers(program: &ResolvedProgram, entry: &str) -> Result<(), Refusal> {
    let cases = program
        .declarations
        .variant_cases(&DeclarationId::new("shared.publication"))
        .ok_or(Refusal::Channel)?;
    let outcomes = [
        Publication::Applied,
        Publication::Conflict,
        Publication::NotPublished,
        Publication::Uncertain,
    ];
    if cases.len() != outcomes.len()
        || !program
            .functions
            .iter()
            .any(|f| f.id.as_str() == entry && f.return_type == ResolvedType::I64)
        || !outcomes
            .into_iter()
            .all(|outcome| valid_copy_channel_response(program, entry, &answer(outcome)))
    {
        return Err(Refusal::Channel);
    }
    Ok(())
}
