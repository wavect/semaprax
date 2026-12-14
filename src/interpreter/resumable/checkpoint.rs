//! Closed recovery bytes for the admitted sequential source-resumable lane.
//!
//! This is intentionally narrower than the reference `resumable_effects`
//! journal codec. It preserves only the pure Copy-scalar continuation the
//! interpreter already admits; it is neither an external-await ABI nor a
//! durable-runtime promise. Decoding receives the checked program, selected
//! function and original arguments anew, lowers that program again, and
//! derives the state/binding rather than trusting either from the bytes. The
//! self-digest detects accidental corruption; exact request values are
//! independently replay-checked by the existing resume path.
//!
//! This driver excludes the control-dependent lane (issue #296: a `yield`
//! inside an `if`/`else` branch or `while` body). [`decode`]'s
//! [`checked_plan`] calls [`lowering::lower_sequential`], which itself
//! refuses any function whose yields are not *all* direct top-level slots
//! (`"resumable yield is nested instead of occupying a direct top-level
//! slot"`); that refusal is folded into the generic
//! [`CheckpointError::ProgramMismatch`] like every other lowering failure,
//! rather than reported as its own class. A control-dependent function's
//! non-durable checkpoint is
//! `resumable_effects::source_checkpoint::control`'s separate v3 envelope;
//! its durable one is `resumable_effects::continuation`'s journal, which
//! drives both lanes.

use super::{
    bind_scalar_arguments, channel_to_resumable_scalar, resumable_scalars,
    typed_resume_channel_value, typed_resume_value, ArgumentValue, ResumableChannelValue,
    ResumableContinuation, ResumableYieldRecord,
};
use crate::hir::{self, IdentityOrigin};
use crate::resumable_effects::lowering::{
    self, ResumableScalar, SequentialResumablePlan, MAX_RESUMABLE_YIELDS,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// A breaking change to this wire shape always gets a new schema name.
pub(crate) const SEQUENTIAL_CHECKPOINT_SCHEMA: &str =
    "semaprax.source-resumable-sequential-checkpoint.v1";

/// Eight sites mean at most seven settled request/answer records. The byte
/// bound is deliberately much smaller than a general journal: this carrier
/// contains no source, HIR, effects, or owned state.
const MAX_CHECKPOINT_BYTES: usize = 16 * 1024;
// A v6 request may contain eight 1 KiB Bytes leaves. JSON's decimal byte
// arrays need up to four bytes per element; one-site admission bounds the
// complete carrier well below this separate cap.
const MAX_BYTES_CHANNEL_CHECKPOINT_BYTES: usize = 64 * 1024;
const MAX_CHECKPOINT_FIELD_BYTES: usize = 1024;
const MAX_HISTORY: usize = MAX_RESUMABLE_YIELDS - 1;

/// Why a source-resumable continuation was not recovered. The bytes remain
/// proof data throughout: none of these paths dispatches an effect or runs a
/// source function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CheckpointError {
    TooLarge,
    Malformed(String),
    SchemaMismatch,
    DigestMismatch,
    NonCanonical,
    FunctionMismatch,
    ProgramMismatch,
    SuspensionMismatch,
}

/// Encode an already-created continuation into closed canonical JSON bytes.
/// The caller must supply the selected function ID independently again to
/// recover it; original invocation arguments deliberately stay out of this
/// portable proof carrier and are re-bound at decode time.
pub(crate) fn encode(
    function_id: &str,
    continuation: &ResumableContinuation,
) -> Result<Vec<u8>, CheckpointError> {
    // Bound variable text before JSON escaping or formatting allocates. JSON
    // can expand each input byte by at most six bytes; these field caps plus
    // the fixed scalar/history limits stay within the document byte ceiling.
    if function_id.len() > MAX_CHECKPOINT_FIELD_BYTES
        || continuation.state.as_str().len() > MAX_CHECKPOINT_FIELD_BYTES
    {
        return Err(CheckpointError::TooLarge);
    }
    if continuation.history.len() > MAX_HISTORY {
        return Err(CheckpointError::SuspensionMismatch);
    }
    let history = Value::Array(
        continuation
            .history
            .iter()
            .map(|record| history_entry(scalar_json(&record.request), scalar_json(&record.answer)))
            .collect(),
    );
    let payload = payload_json(
        SEQUENTIAL_CHECKPOINT_SCHEMA,
        function_id,
        continuation.state.as_str(),
        binding_hex(continuation.binding.as_bytes()),
        scalar_json(&continuation.request),
        history,
    );
    seal(payload, MAX_CHECKPOINT_BYTES)
}

/// Recover a sequential continuation from untrusted bytes. `program`,
/// `function_id`, and `arguments` are caller-supplied current facts; the
/// document cannot choose them. Recovery re-lowers the program and derives
/// the expected state/binding from those facts plus the decoded answer bits.
/// It performs no source evaluation and grants no ability to answer a yield.
/// Request values remain proof claims until the normal resume replay checks
/// them against actual execution.
pub(crate) fn decode(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ArgumentValue],
    bytes: &[u8],
) -> Result<ResumableContinuation, CheckpointError> {
    let CheckedPayload {
        state,
        binding: claimed_binding,
        request: request_value,
        history,
    } = read_payload(bytes, function_id, SEQUENTIAL_CHECKPOINT_SCHEMA)?;
    let (plan, scalar_arguments) = checked_plan(program, function_id, arguments)?;
    let index = plan
        .suspensions
        .iter()
        .position(|site| site.state.id.as_str() == state)
        .ok_or(CheckpointError::SuspensionMismatch)?;
    if history.len() != index {
        return Err(CheckpointError::SuspensionMismatch);
    }

    let mut records = Vec::with_capacity(history.len());
    let mut answer_scalars = Vec::with_capacity(history.len());
    let mut injected_allocations = 0_u32;
    for (index, raw) in history.iter().enumerate() {
        keys(raw, &["request", "answer"])?;
        let request = scalar_from_json(&raw["request"])?;
        let answer = scalar_from_json(&raw["answer"])?;
        let site = &plan.suspensions[index];
        typed_resume_value(&site.request_type, &request, "historical request")
            .map_err(|_| CheckpointError::SuspensionMismatch)?;
        typed_resume_value(&site.response_type, &answer, "historical answer")
            .map_err(|_| CheckpointError::SuspensionMismatch)?;
        answer_scalars.push(
            resumable_scalars(std::slice::from_ref(&answer))
                .expect("decoded scalar answer")
                .pop()
                .expect("one decoded scalar answer"),
        );
        records.push(ResumableYieldRecord { request, answer });
    }
    let request = scalar_from_json(&request_value)?;
    let current = &plan.suspensions[index];
    typed_resume_value(&current.request_type, &request, "request")
        .map_err(|_| CheckpointError::SuspensionMismatch)?;
    let binding = plan
        .suspension_binding_at(index, &scalar_arguments, &answer_scalars)
        .map_err(|_| CheckpointError::ProgramMismatch)?;
    if binding.as_bytes() != &claimed_binding {
        return Err(CheckpointError::SuspensionMismatch);
    }
    let continuation = ResumableContinuation {
        state: current.state.id.clone(),
        binding,
        request,
        history: records,
    };

    // Parsing JSON alone accepts duplicate keys and insignificant whitespace.
    // Exact re-encoding keeps this wire closed and deterministic, rejecting
    // both rather than letting two byte sequences mean one continuation.
    if encode(function_id, &continuation)?.as_slice() != bytes {
        return Err(CheckpointError::NonCanonical);
    }
    Ok(continuation)
}

/// Issue #296 R20: a breaking change to this wire shape always gets a new
/// schema name, exactly like [`SEQUENTIAL_CHECKPOINT_SCHEMA`]; the two never
/// share a schema tag even though [`encode_channel`]'s document shape is
/// otherwise identical to [`encode`]'s.
pub(crate) const SEQUENTIAL_CHANNEL_CHECKPOINT_SCHEMA: &str =
    "semaprax.source-resumable-sequential-channel-checkpoint.v1";
pub(crate) const SEQUENTIAL_CHANNEL_BYTES_CHECKPOINT_SCHEMA: &str =
    "semaprax.source-resumable-sequential-channel-checkpoint.v2";

pub(crate) const SEQUENTIAL_CHANNEL_ARGUMENTS_CHECKPOINT_SCHEMA: &str =
    "semaprax.source-resumable-sequential-channel-checkpoint.v3";

pub(crate) fn encode_channel_arguments(
    function_id: &str,
    continuation: &super::ResumableChannelContinuation,
) -> Result<Vec<u8>, CheckpointError> {
    encode_channel_schema(
        function_id,
        continuation,
        SEQUENTIAL_CHANNEL_ARGUMENTS_CHECKPOINT_SCHEMA,
    )
}

pub(crate) fn decode_channel_arguments(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ResumableChannelValue],
    bytes: &[u8],
) -> Result<super::ResumableChannelContinuation, CheckpointError> {
    decode_channel_schema(
        program,
        function_id,
        &[],
        bytes,
        SEQUENTIAL_CHANNEL_ARGUMENTS_CHECKPOINT_SCHEMA,
        Some(arguments),
    )
}

/// [`encode`] widened to a bounded record/variant request/response channel
/// ([`super::ResumableChannelContinuation`]). `channel_json` renders a
/// `Scalar` value byte-for-byte like [`scalar_json`], so this differs from
/// [`encode`]'s own bytes only in its schema tag and, for a genuinely
/// aggregate request/history entry, the `"record"`/`"variant"` tagged shape
/// [`channel_json`] adds.
pub(crate) fn encode_channel(
    function_id: &str,
    continuation: &super::ResumableChannelContinuation,
) -> Result<Vec<u8>, CheckpointError> {
    encode_channel_schema(
        function_id,
        continuation,
        SEQUENTIAL_CHANNEL_CHECKPOINT_SCHEMA,
    )
}

pub(crate) fn encode_channel_bytes(
    function_id: &str,
    continuation: &super::ResumableChannelContinuation,
) -> Result<Vec<u8>, CheckpointError> {
    encode_channel_schema(
        function_id,
        continuation,
        SEQUENTIAL_CHANNEL_BYTES_CHECKPOINT_SCHEMA,
    )
}

fn encode_channel_schema(
    function_id: &str,
    continuation: &super::ResumableChannelContinuation,
    schema: &str,
) -> Result<Vec<u8>, CheckpointError> {
    if function_id.len() > MAX_CHECKPOINT_FIELD_BYTES
        || continuation.state().as_str().len() > MAX_CHECKPOINT_FIELD_BYTES
    {
        return Err(CheckpointError::TooLarge);
    }
    if continuation.history().len() > MAX_HISTORY {
        return Err(CheckpointError::SuspensionMismatch);
    }
    let history = continuation
        .history()
        .map(|(request, answer)| history_entry(channel_json(request), channel_json(answer)))
        .collect();
    let payload = payload_json(
        schema,
        function_id,
        continuation.state().as_str(),
        binding_hex(continuation.binding().as_bytes()),
        channel_json(continuation.request()),
        Value::Array(history),
    );
    seal(payload, checkpoint_limit(schema))
}

/// [`decode`] widened to [`encode_channel`]'s schema. Recovery re-lowers the
/// program and derives the expected state/binding from the caller's current
/// facts plus the decoded answer bits, exactly like [`decode`]; it performs
/// no source evaluation and grants no ability to answer a yield.
pub(crate) fn decode_channel(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ArgumentValue],
    bytes: &[u8],
) -> Result<super::ResumableChannelContinuation, CheckpointError> {
    decode_channel_schema(
        program,
        function_id,
        arguments,
        bytes,
        SEQUENTIAL_CHANNEL_CHECKPOINT_SCHEMA,
        None,
    )
}

pub(crate) fn decode_channel_bytes(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ArgumentValue],
    bytes: &[u8],
) -> Result<super::ResumableChannelContinuation, CheckpointError> {
    decode_channel_schema(
        program,
        function_id,
        arguments,
        bytes,
        SEQUENTIAL_CHANNEL_BYTES_CHECKPOINT_SCHEMA,
        None,
    )
}

fn decode_channel_schema(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ArgumentValue],
    bytes: &[u8],
    expected_schema: &str,
    channel_arguments: Option<&[ResumableChannelValue]>,
) -> Result<super::ResumableChannelContinuation, CheckpointError> {
    let CheckedPayload {
        state,
        binding: claimed_binding,
        request: request_value,
        history,
    } = read_payload(bytes, function_id, expected_schema)?;
    let (plan, scalar_arguments) = if let Some(arguments) = channel_arguments {
        checked_channel_arguments_plan(program, function_id, arguments)?
    } else {
        checked_plan(program, function_id, arguments)?
    };
    let index = plan
        .suspensions
        .iter()
        .position(|site| site.state.id.as_str() == state)
        .ok_or(CheckpointError::SuspensionMismatch)?;
    if history.len() != index {
        return Err(CheckpointError::SuspensionMismatch);
    }

    let declarations = &program.declarations;
    let decode_value = |value: &Value| channel_from_json_with(value, Some(declarations));
    let mut records = Vec::with_capacity(history.len());
    let mut answer_scalars = Vec::with_capacity(history.len());
    let mut injected_allocations = 0_u32;
    for (index, raw) in history.iter().enumerate() {
        keys(raw, &["request", "answer"])?;
        let request = decode_value(&raw["request"])?;
        let answer = decode_value(&raw["answer"])?;
        let site = &plan.suspensions[index];
        typed_resume_channel_value(
            declarations,
            &site.request_type,
            &request,
            "historical request",
            &mut injected_allocations,
        )
        .map_err(|_| CheckpointError::SuspensionMismatch)?;
        typed_resume_channel_value(
            declarations,
            &site.response_type,
            &answer,
            "historical answer",
            &mut injected_allocations,
        )
        .map_err(|_| CheckpointError::SuspensionMismatch)?;
        answer_scalars
            .push(channel_to_resumable_scalar(&answer).ok_or(CheckpointError::SuspensionMismatch)?);
        records.push(super::ChannelYieldRecord { request, answer });
    }
    let request = decode_value(&request_value)?;
    let current = &plan.suspensions[index];
    typed_resume_channel_value(
        declarations,
        &current.request_type,
        &request,
        "request",
        &mut injected_allocations,
    )
    .map_err(|_| CheckpointError::SuspensionMismatch)?;
    let binding = plan
        .suspension_binding_at(index, &scalar_arguments, &answer_scalars)
        .map_err(|_| CheckpointError::ProgramMismatch)?;
    if binding.as_bytes() != &claimed_binding {
        return Err(CheckpointError::SuspensionMismatch);
    }
    let continuation = super::ResumableChannelContinuation {
        state: current.state.id.clone(),
        binding,
        request,
        history: records,
    };

    if encode_channel_schema(function_id, &continuation, expected_schema)?.as_slice() != bytes {
        return Err(CheckpointError::NonCanonical);
    }
    Ok(continuation)
}

/// Reuses interpreter admission without evaluating source or granting authority.
pub(crate) fn checked_channel_arguments_plan(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ResumableChannelValue],
) -> Result<(SequentialResumablePlan, Vec<ResumableScalar>), CheckpointError> {
    let admitted = super::channel::admit_channel_entry(program, function_id, arguments, 1, true)
        .map_err(|_| CheckpointError::ProgramMismatch)?;
    // v7 is selected by a genuine aggregate whole-function boundary, never
    // by caller-supplied checkpoint bytes. Owned channels remain on v6.
    let has_aggregate_boundary = admitted
        .entry
        .params
        .iter()
        .any(|p| !hir::is_scalar_resolved_type(&p.ty))
        || !hir::is_scalar_resolved_type(&admitted.entry.return_type);
    let has_owned_bytes = admitted
        .entry
        .params
        .iter()
        .any(|param| hir::yield_aggregate::has_bytes_leaf(&program.declarations, &param.ty))
        || hir::yield_aggregate::has_bytes_leaf(&program.declarations, &admitted.entry.return_type)
        || hir::yield_aggregate::has_bytes_leaf(
            &program.declarations,
            &admitted.yields.request_type,
        )
        || hir::yield_aggregate::has_bytes_leaf(
            &program.declarations,
            &admitted.yields.response_type,
        );
    if !has_aggregate_boundary || has_owned_bytes {
        return Err(CheckpointError::ProgramMismatch);
    }
    let plan = lowering::lower_sequential_with_arguments(program, admitted.entry)
        .map_err(|_| CheckpointError::ProgramMismatch)?;
    if plan.suspensions.is_empty() {
        return Err(CheckpointError::ProgramMismatch);
    }
    Ok((plan, admitted.arguments))
}

fn checked_plan(
    program: &hir::ResolvedProgram,
    function_id: &str,
    arguments: &[ArgumentValue],
) -> Result<(SequentialResumablePlan, Vec<ResumableScalar>), CheckpointError> {
    let entry = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == function_id)
        .ok_or(CheckpointError::ProgramMismatch)?;
    if !program
        .declarations
        .declaration(&entry.id)
        .is_some_and(|declaration| declaration.identity_origin == IdentityOrigin::Explicit)
        || entry.yields.is_none()
        || !super::super::resolved_signature_is_admitted(entry, &program.declarations)
    {
        return Err(CheckpointError::ProgramMismatch);
    }
    bind_scalar_arguments(entry, arguments).map_err(|_| CheckpointError::ProgramMismatch)?;
    let admitted = super::super::admitted_resolved_functions(program);
    super::super::scan_closure(function_id, &admitted, program)
        .map_err(|_| CheckpointError::ProgramMismatch)?;
    hir::validate(program).map_err(|_| CheckpointError::ProgramMismatch)?;
    let plan =
        lowering::lower_sequential(program, entry).map_err(|_| CheckpointError::ProgramMismatch)?;
    if plan.suspensions.is_empty() {
        return Err(CheckpointError::ProgramMismatch);
    }
    let scalars = resumable_scalars(arguments).ok_or(CheckpointError::ProgramMismatch)?;
    Ok((plan, scalars))
}

pub(crate) fn scalar_json(value: &ArgumentValue) -> Value {
    match value {
        ArgumentValue::Int(value) => json!({"tag": "i64", "value": value}),
        ArgumentValue::Int32(value) => json!({"tag": "i32", "value": value}),
        ArgumentValue::Uint8(value) => json!({"tag": "u8", "value": value}),
        ArgumentValue::Usize(value) => json!({"tag": "usize", "value": value}),
        ArgumentValue::Char(value) => json!({"tag": "char", "value": *value as u32}),
        ArgumentValue::Float32(value) => {
            json!({"tag": "f32", "bits": format!("{:08x}", value.to_bits())})
        }
        ArgumentValue::Float64(value) => {
            json!({"tag": "f64", "bits": format!("{:016x}", value.to_bits())})
        }
        ArgumentValue::Bool(value) => json!({"tag": "bool", "value": value}),
        ArgumentValue::BorrowedStr(_) | ArgumentValue::BorrowedSlice(_) => {
            unreachable!("only admitted resumable scalars are checkpointed")
        }
    }
}

pub(crate) fn scalar_from_json(value: &Value) -> Result<ArgumentValue, CheckpointError> {
    let tag = required_str(value, "tag")?;
    match tag {
        "i64" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_i64()
                .map(ArgumentValue::Int)
                .ok_or_else(|| CheckpointError::Malformed("i64.value".to_owned()))
        }
        "i32" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .map(ArgumentValue::Int32)
                .ok_or_else(|| CheckpointError::Malformed("i32.value".to_owned()))
        }
        "u8" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_u64()
                .and_then(|value| u8::try_from(value).ok())
                .map(ArgumentValue::Uint8)
                .ok_or_else(|| CheckpointError::Malformed("u8.value".to_owned()))
        }
        "usize" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_u64()
                .map(ArgumentValue::Usize)
                .ok_or_else(|| CheckpointError::Malformed("usize.value".to_owned()))
        }
        "char" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_u64()
                .and_then(|value| u32::try_from(value).ok())
                .filter(|value| char::from_u32(*value).is_some())
                .map(ArgumentValue::Char)
                .ok_or_else(|| CheckpointError::Malformed("char.value".to_owned()))
        }
        "f32" => {
            keys(value, &["tag", "bits"])?;
            let bits = parse_bits(required_str(value, "bits")?, 8)?;
            Ok(ArgumentValue::Float32(f32::from_bits(bits as u32)))
        }
        "f64" => {
            keys(value, &["tag", "bits"])?;
            let bits = parse_bits(required_str(value, "bits")?, 16)?;
            Ok(ArgumentValue::Float64(f64::from_bits(bits)))
        }
        "bool" => {
            keys(value, &["tag", "value"])?;
            value["value"]
                .as_bool()
                .map(ArgumentValue::Bool)
                .ok_or_else(|| CheckpointError::Malformed("bool.value".to_owned()))
        }
        _ => Err(CheckpointError::Malformed("scalar.tag".to_owned())),
    }
}

/// Issue #296 R20: the wire projection of a [`ResumableChannelValue`].
/// `Scalar` renders byte-for-byte identically to [`scalar_json`] -- the same
/// `"tag"` discriminant values a bare scalar always used -- so every
/// existing scalar-channel checkpoint or journal record stays exactly as it
/// was; `"record"`/`"variant"` are new tag values only a bounded aggregate
/// channel ever produces.
pub(crate) fn channel_json(value: &ResumableChannelValue) -> Value {
    match value {
        ResumableChannelValue::Scalar(scalar) => scalar_json(scalar),
        ResumableChannelValue::Record {
            declaration,
            fields,
        } => json!({
            "tag": "record",
            "declaration": declaration.as_str(),
            "fields": fields.iter().map(scalar_json).collect::<Vec<_>>(),
        }),
        ResumableChannelValue::Variant {
            declaration,
            case,
            fields,
        } => json!({
            "tag": "variant",
            "declaration": declaration.as_str(),
            "case": case.as_str(),
            "fields": fields.iter().map(scalar_json).collect::<Vec<_>>(),
        }),
        ResumableChannelValue::RecordBytes {
            declaration,
            fields,
        } => json!({
            "tag": "record-bytes",
            "declaration": declaration.as_str(),
            "fields": fields.iter().map(channel_field_json).collect::<Vec<_>>(),
        }),
        ResumableChannelValue::VariantBytes {
            declaration,
            case,
            fields,
        } => json!({
            "tag": "variant-bytes",
            "declaration": declaration.as_str(),
            "case": case.as_str(),
            "fields": fields.iter().map(channel_field_json).collect::<Vec<_>>(),
        }),
    }
}

pub(crate) fn channel_from_json(value: &Value) -> Result<ResumableChannelValue, CheckpointError> {
    channel_from_json_with(value, None)
}

/// Share only exact spelling. Unknown text must survive until the caller's
/// binding check, after all wire errors have been considered. This fallback
/// retains the infallible, unfunded allocation of the legacy wire decoder.
pub(crate) fn wire_identity(
    declarations: Option<&hir::DeclarationIndex>,
    text: &str,
) -> hir::DeclarationId {
    declarations
        .and_then(|index| index.identity_by_text(text))
        .cloned()
        .unwrap_or_else(|| hir::DeclarationId::new_unfunded_borrowed(text))
}

fn channel_from_json_with(
    value: &Value,
    declarations: Option<&hir::DeclarationIndex>,
) -> Result<ResumableChannelValue, CheckpointError> {
    let identity =
        |field: &str| required_str(value, field).map(|text| wire_identity(declarations, text));
    let scalar_fields = |error: &str| {
        value["fields"]
            .as_array()
            .ok_or_else(|| CheckpointError::Malformed(error.to_owned()))?
            .iter()
            .map(scalar_from_json)
            .collect::<Result<Vec<_>, _>>()
    };
    let tag = required_str(value, "tag")?;
    match tag {
        "record" => {
            keys(value, &["tag", "declaration", "fields"])?;
            let declaration = identity("declaration")?;
            let fields = scalar_fields("record.fields")?;
            Ok(ResumableChannelValue::Record {
                declaration,
                fields,
            })
        }
        "variant" => {
            keys(value, &["tag", "declaration", "case", "fields"])?;
            let declaration = identity("declaration")?;
            let case = identity("case")?;
            let fields = scalar_fields("variant.fields")?;
            Ok(ResumableChannelValue::Variant {
                declaration,
                case,
                fields,
            })
        }
        "record-bytes" => {
            keys(value, &["tag", "declaration", "fields"])?;
            Ok(ResumableChannelValue::RecordBytes {
                declaration: identity("declaration")?,
                fields: channel_fields(&value["fields"])?,
            })
        }
        "variant-bytes" => {
            keys(value, &["tag", "declaration", "case", "fields"])?;
            Ok(ResumableChannelValue::VariantBytes {
                declaration: identity("declaration")?,
                case: identity("case")?,
                fields: channel_fields(&value["fields"])?,
            })
        }
        _ => scalar_from_json(value).map(ResumableChannelValue::Scalar),
    }
}

fn channel_field_json(value: &super::channel_bytes::ChannelField) -> Value {
    match value {
        super::channel_bytes::ChannelField::Scalar(value) => scalar_json(value),
        super::channel_bytes::ChannelField::Bytes(value) => json!({"tag": "bytes", "value": value}),
    }
}

fn channel_fields(
    value: &Value,
) -> Result<Vec<super::channel_bytes::ChannelField>, CheckpointError> {
    let fields = value
        .as_array()
        .ok_or_else(|| CheckpointError::Malformed("channel.fields".to_owned()))?;
    fields
        .iter()
        .map(|field| {
            if required_str(field, "tag")? == "bytes" {
                keys(field, &["tag", "value"])?;
                let bytes = field["value"]
                    .as_array()
                    .ok_or_else(|| CheckpointError::Malformed("bytes.value".to_owned()))?
                    .iter()
                    .map(|value| {
                        value
                            .as_u64()
                            .and_then(|value| u8::try_from(value).ok())
                            .ok_or_else(|| CheckpointError::Malformed("bytes.value".to_owned()))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if bytes.len() > super::channel_bytes::MAX_CHANNEL_BYTES {
                    return Err(CheckpointError::TooLarge);
                }
                Ok(super::channel_bytes::ChannelField::Bytes(bytes))
            } else {
                scalar_from_json(field).map(super::channel_bytes::ChannelField::Scalar)
            }
        })
        .collect()
}

fn parse_bits(text: &str, width: usize) -> Result<u64, CheckpointError> {
    if text.len() != width || !text.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err(CheckpointError::Malformed("scalar.bits".to_owned()));
    }
    u64::from_str_radix(text, 16).map_err(|_| CheckpointError::Malformed("scalar.bits".to_owned()))
}

fn checkpoint_limit(schema: &str) -> usize {
    if schema == SEQUENTIAL_CHANNEL_BYTES_CHECKPOINT_SCHEMA {
        MAX_BYTES_CHANNEL_CHECKPOINT_BYTES
    } else {
        MAX_CHECKPOINT_BYTES
    }
}

fn history_entry(request: Value, answer: Value) -> Value {
    Value::Object(
        [("request".into(), request), ("answer".into(), answer)]
            .into_iter()
            .collect(),
    )
}

fn seal(mut payload: Value, limit: usize) -> Result<Vec<u8>, CheckpointError> {
    let digest = checkpoint_digest(&payload);
    payload["digest"] = Value::String(digest);
    let bytes = format!("{payload}\n").into_bytes();
    if bytes.len() > limit {
        return Err(CheckpointError::TooLarge);
    }
    Ok(bytes)
}

struct CheckedPayload {
    state: String,
    binding: [u8; 32],
    request: Value,
    history: Vec<Value>,
}

fn read_payload(
    bytes: &[u8],
    function_id: &str,
    expected_schema: &str,
) -> Result<CheckedPayload, CheckpointError> {
    if bytes.len() > checkpoint_limit(expected_schema) {
        return Err(CheckpointError::TooLarge);
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| CheckpointError::Malformed(error.to_string()))?;
    let mut document: Value = serde_json::from_str(text)
        .map_err(|error| CheckpointError::Malformed(error.to_string()))?;
    keys(
        &document,
        &[
            "schema", "function", "state", "binding", "request", "history", "digest",
        ],
    )?;
    // Move the nested values once. Rebuild the digest input in wire order,
    // including the normalized binding, even for noncanonical input.
    let request = document["request"].take();
    let history = document["history"].take();
    let schema = required_str(&document, "schema")?;
    if schema != expected_schema {
        return Err(CheckpointError::SchemaMismatch);
    }
    let encoded_function = required_str(&document, "function")?;
    if encoded_function != function_id {
        return Err(CheckpointError::FunctionMismatch);
    }
    let state = required_str(&document, "state")?;
    let claimed_binding = binding_from_hex(required_str(&document, "binding")?)?;
    let history_len = history
        .as_array()
        .ok_or_else(|| CheckpointError::Malformed("history".to_owned()))?
        .len();
    if history_len > MAX_HISTORY {
        return Err(CheckpointError::SuspensionMismatch);
    }
    let mut payload = payload_json(
        schema,
        encoded_function,
        state,
        binding_hex(&claimed_binding),
        request,
        history,
    );
    if required_str(&document, "digest")? != checkpoint_digest(&payload) {
        return Err(CheckpointError::DigestMismatch);
    }
    let Value::Array(history) = payload["history"].take() else {
        unreachable!("history checked above")
    };
    Ok(CheckedPayload {
        state: state.to_owned(),
        binding: claimed_binding,
        request: payload["request"].take(),
        history,
    })
}

fn payload_json(
    schema: &str,
    function: &str,
    state: &str,
    binding: String,
    request: Value,
    history: Value,
) -> Value {
    Value::Object(
        [
            ("schema".into(), Value::from(schema)),
            ("function".into(), Value::from(function)),
            ("state".into(), Value::from(state)),
            ("binding".into(), Value::String(binding)),
            ("request".into(), request),
            ("history".into(), history),
        ]
        .into_iter()
        .collect(),
    )
}

fn binding_hex(bytes: &[u8; 32]) -> String {
    format!("{:x}", crate::digest_hex::LowerHex(bytes))
}

fn binding_from_hex(text: &str) -> Result<[u8; 32], CheckpointError> {
    if text.len() != 64 || !text.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err(CheckpointError::Malformed("binding".to_owned()));
    }
    let mut bytes = [0_u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .map_err(|_| CheckpointError::Malformed("binding".to_owned()))?;
    }
    Ok(bytes)
}

fn checkpoint_digest(payload: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"semaprax.source-resumable-sequential-checkpoint-digest.v1\0");
    hasher.update(payload.to_string().as_bytes());
    format!(
        "sha256:{:x}",
        crate::digest_hex::LowerHex(hasher.finalize())
    )
}

fn required_str<'a>(value: &'a Value, field: &str) -> Result<&'a str, CheckpointError> {
    value[field]
        .as_str()
        .ok_or_else(|| CheckpointError::Malformed(field.to_owned()))
}

fn keys(value: &Value, expected: &[&str]) -> Result<(), CheckpointError> {
    let map = value
        .as_object()
        .ok_or_else(|| CheckpointError::Malformed("object".to_owned()))?;
    if map.len() != expected.len() || !expected.iter().all(|key| map.contains_key(*key)) {
        return Err(CheckpointError::Malformed(
            "unexpected or missing object keys".to_owned(),
        ));
    }
    Ok(())
}

#[test]
fn unknown_channel_ids_preserve_spelling_and_do_not_mask_field_errors() {
    for tag in ["record", "variant", "record-bytes", "variant-bytes"] {
        let mut wire = json!({
            "tag": tag, "declaration": "未登録.δ\0",
            "fields": [{"tag":"i64","value":-1}]
        });
        if tag.starts_with("variant") {
            wire["case"] = json!("case.未登録");
        }
        let decoded = channel_from_json(&wire).unwrap();
        assert_eq!(channel_json(&decoded), wire);
        wire["fields"] = Value::Null;
        let error = match tag {
            "record" => "record.fields",
            "variant" => "variant.fields",
            _ => "channel.fields",
        };
        assert_eq!(
            channel_from_json(&wire).unwrap_err(),
            CheckpointError::Malformed(error.to_owned())
        );
        wire["declaration"] = Value::Null;
        assert_eq!(
            channel_from_json(&wire).unwrap_err(),
            CheckpointError::Malformed("declaration".to_owned())
        );
    }
}
