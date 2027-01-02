//! Deterministic Reference Interpreter v1 over verified HIR.
//!
//! [`interpret`] evaluates ONE explicitly selected explicit-ID monomorphic
//! effect-free scalar function directly from the resolved HIR of one verified
//! single-file SEMAPRAX module — no backend toolchain, no code generation, no
//! target execution — and emits one canonical compact JSON envelope
//! (`semaprax.interpret.v1`) whose outcome is either the returned value or
//! the exact compiler-owned normalized failure status, together with fuel
//! accounting (steps used versus budget), an argument echo, and the source
//! digest. Evaluation reuses the existing checked-arithmetic semantics: every
//! integer overflow, division/remainder fault, and false contract clause is
//! reported through `runtime_status` normalization (`semaprax.status.v1`)
//! exactly as the native C11 and Core-Wasm backends report it.
//!
//! The admission profile is closed: the selected function (and every callee
//! reachable from it) must have an explicit stable identity, be monomorphic,
//! declare no effects, take only by-value direct parameters of the admitted
//! scalar types (`i64`, `i32`, `u8`, `char`, `f32`, `f64`, `bool`), and
//! return one direct value of those same types — mixed scalar signatures are
//! admitted. Function bodies may use the admitted
//! scalar surface — `let` (including `let mut`) and assignment statements,
//! blocks, `if`, lazy `&&`/`||`, unary negation/logical not, all admitted
//! binary operators with left-to-right evaluation and sticky failure
//! selection, `i64`/`i32`/`u8`/`char`/`f32`/`f64`/`bool` literals,
//! requires/ensures contracts, and calls to other admitted functions — and
//! plus verified internal Portable Indexed Byte Data v1 fixed arrays, owned
//! immutable `Bytes`, non-escaping byte views, and compiler-owned byte
//! operations. Exact flat monomorphic records containing direct `Bytes` and
//! Copy-scalar fields, flat monomorphic owned-byte variants, plus
//! compiler-owned `Option<Bytes>` and the exact
//! `Result<Bytes, i64|bool>`/`Result<i64|bool, Bytes>` instances, are admitted
//! only inside that resolved closure. Their explicit `match own`/`match borrow`
//! forms preserve unique ownership without widening the public interpreter
//! boundary. Postfix `?` runs over Copy `Result`/`Option` with `i64` or `bool`
//! payloads and over the owned-byte `Result` instances above. Other aggregate
//! construction/projection/
//! update, variant construction or matching, postfix `?`, import calls,
//! generic calls, place projections, strings at the boundary, and
//! backend-unlowerable scalar
//! operations (`f32`/`f64`/`u8`
//! remainder, `char` arithmetic) are rejected with one closed reason before
//! any evaluation.
//!
//! Two fixed interpreter-capacity limits are fail-closed and never language
//! statuses: a step budget (fuel; each expression node, statement, and
//! contract clause consumes exactly one step) and a call-depth ceiling.
//! Exhausting either stops evaluation and reports a dedicated outcome kind
//! inside the envelope.
//!
//! Diagnostics use the previously unused `SPX-F1xx` family:
//! - `SPX-F101`: invalid options (bounds, malformed values).
//! - `SPX-F102`: function selection or admission failure (closed reason).
//! - `SPX-F103`: argument count/type/literal mismatch.
//! - `SPX-F104`: output byte-budget exhaustion (fail-closed, no truncation).
//! - `SPX-F105`: fail-closed evaluation guard for an impossible post-verify
//!   state (never expected on verified programs).
//! - `SPX-F106`: envelope consistency or replay failure.
//!
//! This tranche contains no JIT/AOT/Cranelift machinery, no incremental
//! persistence, no hot reload, no debugger mapping, executes no target, and
//! changes no source.
pub mod admission_explanation;
mod api_admission;
mod binding_slots;
#[allow(
    dead_code,
    reason = "ordinary partition receiving closure pending targets and public copy-out; no Value installer"
)]
pub(crate) mod byte_partition;
mod call_frame;
mod call_operation;
mod checked_allocation;
mod closures;
pub mod command_journal;
mod command_state;
pub(crate) mod construction_fusion;
pub mod contract_trace;
mod copy_equality;
mod copy_projection;
mod copy_try;
pub(crate) mod hosted_batch;
pub mod hosted_budget;
pub mod partition_source;
pub(crate) mod private_deadline;
use construction_fusion::{BorrowedSliceValue, OwnedBytesValue};
mod static_text;
use field_map::FieldMap;
use static_text::{BorrowedRoot, Utf8Backing};
pub mod effect_trace;
pub(crate) mod environment;
mod evaluate_control;
mod evaluate_remaining;
mod evaluation_stack;
mod expression_children;
mod failure_detail;
pub mod failure_site;
mod field_map;
pub(crate) mod filesystem;
mod function_values;
mod generic_owned;
mod host_random;
pub mod internal_strings;
mod iterator;
mod lexical_control;
mod lexical_temporary;
mod list;
mod mutable_closure;
mod nested_owned;
pub(crate) mod network;
pub(crate) mod process;
pub mod source_entry;
use source_entry::EnvelopeUse;
mod test_decision;
use command_state::CommandInputState;
#[cfg(test)]
mod byte_traversal_peak_tests;
#[cfg(test)]
mod fused_row_backing;
pub mod observation;
mod owned_box;
mod owned_buffer;
mod owned_try;
mod owned_vec;
mod prepared;
mod projected_string_view;
pub(crate) mod property_case;
mod provided_text;
mod public_api_argument;
mod row_loan;
mod scalar_form;
mod string_slot;
mod vec_field;
pub use public_api_argument::PublicApiArgument;
mod map_collections;
mod map_update;
pub(crate) mod measures;
mod resolved_case;
pub mod resumable;
mod resumable_entry;
pub mod retained_call;
mod scalar_profile;
mod semantic_work;
mod sorted_rows;
pub(crate) mod source_command;
mod string_append;
mod string_conditions;
mod string_operations;
mod string_reads;
mod value_types;
use api_admission::{
    owned_utf8_api_result_matches, public_api_argument_matches, public_api_parameter_type_matches,
    public_api_result_is_admitted, require_acyclic_public_api_closure,
    resolved_data_parameter_is_admitted, resolved_data_result_is_admitted,
    resolved_data_signature_is_admitted, resolved_owned_utf8_signature_is_admitted,
    resolved_signature_is_admitted, validate_flat_owned_record_result_shape,
    validate_public_api_borrowed_input_bound,
};
use expression_children::{child_expressions, push_child_expressions};
pub use failure_detail::{
    ContractArgument, ContractFailureDetail, FailureDetail, FaultSource, RuntimeFaultDetail,
};
use hir::ResolvedHostCommandOperation as Operation;
pub(crate) use prepared::prepare_resolved_i64_with_profile;
pub(crate) use resolved_case::{
    evaluate_resolved_i64_function_with_profile, evaluate_resolved_profile_i64_entry,
    evaluate_resolved_zero_arg_i64_function, ResolvedFunctionProfile,
};
use scalar_profile::{is_admitted_resolved_scalar, pattern_value_matches};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::{path::Path, sync::Arc};
pub use test_decision::{TestComparison, TestDecision};

use crate::digest_hex::payload_digest as domain_digest;

use crate::ast::{BinaryOp, Function, ParamMode, Program, Type, UnaryOp};
use crate::bounded_output::{bformat, with_limit, BudgetedJoin as _};
use crate::cleanup_plan::{ContractPhase, StatusCase};
use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{
    DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedStatement,
    ResolvedType, ValueId,
};
use crate::runtime_status::{normalize_arithmetic, normalize_contract};
use crate::{graph, hir, parse, patch, verify};

pub(crate) use prepared::{
    evaluate_prepared_resolved_zero_arg_i64, prepare_resolved_zero_arg_i64,
    push_trace_child_expressions, trace_child_expressions, PreparedCancellation,
    PreparedResolvedEvaluation, PreparedResolvedEvaluationOutcome, PreparedResolvedI64,
    ResolvedTraceEvent, ResolvedTracePhase, MAX_PREPARED_INDEX_BYTES, MAX_PREPARED_ORIGIN_NODES,
};

pub const SCHEMA: &str = "semaprax.interpret.v1";

const DEFAULT_MAX_BYTES: usize = 64 * 1024;

/// Default interpreter fuel budget; each evaluated expression node, statement,
/// and contract clause consumes exactly one step.
pub const DEFAULT_MAX_STEPS: usize = 1_000_000;

/// The step budget of one case of `semaprax test` without `--max-steps`: a loop that never
/// ends stops after about two seconds, and 500,000 map insertions fit. `semaprax run` has
/// [`MAX_STEPS_LIMIT`], since a person sees that it runs and can stop it.
pub const RUN_MAX_STEPS: usize = 10_000_000;

/// Hard upper bound for the library-level step budget option.
pub const MAX_STEPS_LIMIT: usize = 160_000_000;

/// Fixed call-depth ceiling; exceeding it is an interpreter-capacity outcome,
/// never a language status.
pub const MAX_CALL_DEPTH: usize = 256;

/// What a caller can write instead; native C11 prints the same line.
pub const CALL_DEPTH_HELP: &str = "  help: a direct self call in tail position has no frame limit in a scalar function without effects or `ensures`; otherwise use a `while` loop; a function with many hundred local values counts as several frames";

/// Fixed cumulative logical UTF-8 materialization count for one retained
/// Project-v10 evaluation. Callers cannot widen this interpreter capacity.
pub const MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS: u64 = 4_096;

/// Fixed cumulative logical UTF-8 payload bytes for one retained Project-v10
/// evaluation. This bounds logical string payload, not allocator metadata.
pub const MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES: u64 = 65_536;

const SOURCE_DIGEST_DOMAIN: &[u8] = b"semaprax.interpret.source.v1\0";
const PAYLOAD_DIGEST_DOMAIN: &[u8] = b"semaprax.interpret.payload.v1\0";

const REASON_AUTOMATIC_IDENTITY: &str = "automatic_identity";
const REASON_GENERIC_FUNCTION: &str = "generic_function";
const REASON_DECLARED_EFFECTS: &str = "declared_effects";
/// Resumable Effects v1 (issue #204): explicit, tested refusal, matching
/// native and Wasm. Interpreter suspend/resume execution is the natural
/// follow-up this design enables but does not perform -- see
/// `docs/RESUMABLE-EFFECTS-V1.md`.
const REASON_DECLARES_YIELDS: &str = "declares_yields";
const REASON_UNSUPPORTED_PARAMETER_MODE: &str = "unsupported_parameter_mode";
const REASON_UNSUPPORTED_PARAMETER_TYPE: &str = "unsupported_parameter_type";
const REASON_UNSUPPORTED_RESULT_TYPE: &str = "unsupported_result_type";
const REASON_GENERIC_CALL: &str = "generic_call";
const REASON_IMPORT_CALL: &str = "import_call";
const REASON_RECORD_CONSTRUCTION: &str = "record_construction";
const REASON_VARIANT_CONSTRUCTION: &str = "variant_construction";
const REASON_RECORD_UPDATE: &str = "record_update";
const REASON_RECORD_PROJECTION: &str = "record_projection";
const REASON_MATCH_EXPRESSION: &str = "match_expression";
const REASON_TRY_EXPRESSION: &str = "try_expression";
const REASON_PLACE_PROJECTION: &str = "place_projection";
const REASON_UNSUPPORTED_CALLEE: &str = "unsupported_callee";
const REASON_UNSUPPORTED_SCALAR_OPERATION: &str = "unsupported_scalar_operation";
const REASON_UNSAFE_BOUNDARY: &str = "unsafe_boundary";

const OUTCOME_RETURNED: &str = "returned";
const OUTCOME_FAILED: &str = "failed";
const OUTCOME_FUEL_EXHAUSTED: &str = "fuel_exhausted";
const OUTCOME_CALL_DEPTH_EXCEEDED: &str = "call_depth_exceeded";

const NONCLAIMS_JSON: &str = "\"no_jit_aot_or_cranelift\",\
\"no_incremental_persistence\",\
\"no_hot_reload\",\
\"no_debugger_mapping\",\
\"no_target_execution\",\
\"read_only_evaluation_only\"";
const NONCLAIMS_LIST: [&str; 6] = [
    "no_jit_aot_or_cranelift",
    "no_incremental_persistence",
    "no_hot_reload",
    "no_debugger_mapping",
    "no_target_execution",
    "read_only_evaluation_only",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InterpreterOptions {
    pub max_bytes: usize,
    pub max_steps: usize,
}

impl InterpreterOptions {
    pub fn new(max_bytes: usize, max_steps: usize) -> Result<Self, Diagnostic> {
        if !(graph::MIN_AGENT_CONTEXT_BYTES..=graph::MAX_AGENT_CONTEXT_BYTES).contains(&max_bytes) {
            return Err(option_error(format!(
                "interpret max_bytes must be between {} and {}",
                graph::MIN_AGENT_CONTEXT_BYTES,
                graph::MAX_AGENT_CONTEXT_BYTES
            )));
        }
        if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
            return Err(option_error(format!(
                "interpret max_steps must be between 1 and {MAX_STEPS_LIMIT}"
            )));
        }
        Ok(Self {
            max_bytes,
            max_steps,
        })
    }
}

impl Default for InterpreterOptions {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_steps: DEFAULT_MAX_STEPS,
        }
    }
}

fn option_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-F101", message)
}

fn selection_error(reason: &str, detail: String) -> Diagnostic {
    Diagnostic::io(
        "SPX-F102",
        format!("interpreter admission failed ({reason}): {detail}"),
    )
    .with_help(if reason == REASON_AUTOMATIC_IDENTITY {
        "add `@id(\"your.namespace.name\")` on the line before the function, or run a single \
         file natively with `semaprax run <file> --native`"
    } else {
        ADMISSION_HELP
    })
}

/// A reachable callee written without `@id` on a route that records or exports
/// function identities. The reason stays
/// `unsupported_callee`; the message and help name the missing identity.
fn reject_callee(
    expression: &ResolvedExpr,
    callee: &hir::DeclarationId,
    program: &hir::ResolvedProgram,
) -> Vec<Diagnostic> {
    let Some(declaration) = program
        .declarations
        .declaration(callee)
        .filter(|declaration| declaration.identity_origin == hir::IdentityOrigin::Automatic)
    else {
        return reject_scan(expression, REASON_UNSUPPORTED_CALLEE);
    };
    let name = &declaration.name;
    let id = callee.as_str().trim_start_matches("auto:");
    vec![selection_error(
        REASON_UNSUPPORTED_CALLEE,
        format!(
            "function `{name}` has no `@id`; expression `{}` calls it",
            expression.id
        ),
    )
    .with_help(format!(
        "add `@id(\"{id}\")` on the line before `fn {name}`; this route records or exports \
         function identities (`semaprax run <file>` needs none)"
    ))]
}

/// The reference interpreter admits a closed subset; the native route admits
/// every verified single file.
pub(crate) const ADMISSION_HELP: &str = "the bounded reference interpreter does not admit this \
                                         program shape; run a single file natively with \
                                         `semaprax run <file> --native`";

fn argument_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-F103", message)
}

fn guard_error(detail: &str) -> Diagnostic {
    Diagnostic::io(
        "SPX-F105",
        format!("interpreter refused to continue on an impossible post-verify state: {detail}"),
    )
}

fn consistency_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-F106", message)
}

/// One CLI-level argument literal: one admitted scalar value.
#[derive(Clone, Debug, PartialEq)]
pub enum ArgumentValue {
    Int(i64),
    Int32(i32),
    Uint8(u8),
    Usize(u64),
    Char(u32),
    Float32(f32),
    Float64(f64),
    Bool(bool),
    BorrowedStr(String),
    BorrowedSlice(Vec<u8>),
    /// A generated `Vec<i64>`; no command-line literal spells one.
    ListI64(Vec<i64>),
}

impl ArgumentValue {
    fn type_text(&self) -> &'static str {
        match self {
            Self::Int(_) => "i64",
            Self::Int32(_) => "i32",
            Self::Uint8(_) => "u8",
            Self::Usize(_) => "usize",
            Self::Char(_) => "char",
            Self::Float32(_) => "f32",
            Self::Float64(_) => "f64",
            Self::Bool(_) => "bool",
            Self::BorrowedStr(_) => "str",
            Self::BorrowedSlice(_) => "Slice<u8>",
            Self::ListI64(_) => "Vec<i64>",
        }
    }

    pub(crate) fn render(&self) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            // Suffixed widths always render with their explicit suffix: bare
            // decimals canonically denote `i64`, so the suffix is what keeps
            // each rendering uniquely replayable.
            Self::Int32(value) => format!("{value}i32"),
            Self::Uint8(value) => format!("{value}u8"),
            Self::Usize(value) => format!("{value}usize"),
            Self::Char(value) => crate::format::canonical_char(*value),
            Self::Float32(value) => format!("{:08x}", value.to_bits()),
            Self::Float64(value) => format!("{:016x}", value.to_bits()),
            Self::Bool(value) => value.to_string(),
            Self::BorrowedStr(value) => {
                serde_json::to_string(value).expect("Rust strings always serialize as JSON")
            }
            Self::BorrowedSlice(value) => serde_json::to_string(value)
                .expect("byte arrays always serialize as canonical JSON"),
            Self::ListI64(value) => format!("{value:?}"),
        }
    }
}

/// Parses one canonical `--arg` literal for the widened scalar surface:
///
/// - `true`/`false`;
/// - a canonical optionally negative decimal integer that fits `i64`;
/// - the same integer with an explicit `i32` or `u8` suffix (exactly the
///   suffixes the language lexer admits; there is deliberately no `i64`
///   suffix), e.g. `7i32` or `200u8`;
/// - a floating-point literal in the language grammar — digits, a required
///   fraction, an optional exponent, and an optional `f32`/`f64` suffix —
///   whose value must be finite, e.g. `1.5`, `-0.0`, `2.5e-3`, `0.25f32`;
/// - a `char` literal in the language's escape syntax: one Unicode scalar
///   between single quotes, with the named escapes `\n`, `\r`, `\t`, `\0`,
///   `\'`, `\\` and `\u{...}` carrying one to six hexadecimal digits.
///
/// Non-canonical or out-of-range literals fail closed (`SPX-F103`).
pub fn parse_argument(text: &str) -> Result<ArgumentValue, Diagnostic> {
    if text.starts_with('[') {
        let value = serde_json::from_str::<Vec<u8>>(text).map_err(|_| {
            argument_error(format!(
                "argument `{text}` is not a canonical byte array literal"
            ))
        })?;
        if serde_json::to_string(&value).ok().as_deref() != Some(text) {
            return Err(argument_error(format!(
                "argument `{text}` is not a canonical byte array literal"
            )));
        }
        if value.len() as u64 > crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES {
            return Err(argument_error(format!(
                "borrowed `Slice<u8>` argument exceeds the {}-byte profile limit",
                crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES
            )));
        }
        return Ok(ArgumentValue::BorrowedSlice(value));
    }
    if text.starts_with('"') {
        let value = serde_json::from_str::<String>(text).map_err(|_| {
            argument_error(format!(
                "argument `{text}` is not a canonical UTF-8 string literal"
            ))
        })?;
        if serde_json::to_string(&value).ok().as_deref() != Some(text) {
            return Err(argument_error(format!(
                "argument `{text}` is not a canonical UTF-8 string literal"
            )));
        }
        if value.len() > crate::str_ops::MAX_BORROWED_STR_BYTES {
            return Err(argument_error(format!(
                "borrowed `str` argument exceeds the {}-byte profile limit",
                crate::str_ops::MAX_BORROWED_STR_BYTES
            )));
        }
        return Ok(ArgumentValue::BorrowedStr(value));
    }
    if text == "true" {
        return Ok(ArgumentValue::Bool(true));
    }
    if text == "false" {
        return Ok(ArgumentValue::Bool(false));
    }
    if text.starts_with('\'') {
        return parse_char_argument(text);
    }
    let (sign, remainder) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let digits_end = remainder
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let (digits, tail) = remainder.split_at(digits_end);
    if digits.is_empty()
        || (digits.len() > 1 && digits.starts_with('0'))
        || tail.starts_with(|character: char| character.is_ascii_digit())
    {
        return Err(argument_error(format!(
            "argument `{text}` is not a scalar literal"
        )));
    }
    if let Some(fraction) = tail.strip_prefix('.') {
        return parse_float_argument(text, sign, digits, fraction);
    }
    match tail {
        "" => format!("{sign}{digits}")
            .parse::<i64>()
            .map(ArgumentValue::Int)
            .map_err(|_| argument_error(format!("argument `{text}` does not fit i64"))),
        "i32" => format!("{sign}{digits}")
            .parse::<i32>()
            .map(ArgumentValue::Int32)
            .map_err(|_| argument_error(format!("argument `{text}` is outside the i32 range"))),
        "u8" => {
            if sign == "-" {
                return Err(argument_error(format!(
                    "argument `{text}` is outside the u8 range"
                )));
            }
            digits
                .parse::<u8>()
                .map(ArgumentValue::Uint8)
                .map_err(|_| argument_error(format!("argument `{text}` is outside the u8 range")))
        }
        "usize" => {
            if sign == "-" {
                return Err(argument_error(format!(
                    "argument `{text}` is outside the usize range"
                )));
            }
            digits
                .parse::<u64>()
                .map(ArgumentValue::Usize)
                .map_err(|_| {
                    argument_error(format!("argument `{text}` is outside the usize range"))
                })
        }
        _ => Err(argument_error(format!(
            "argument `{text}` is not a scalar literal"
        ))),
    }
}

/// Parses the character-literal form of one [`parse_argument`] input using
/// exactly the language's escape vocabulary.
fn parse_char_argument(text: &str) -> Result<ArgumentValue, Diagnostic> {
    let invalid = || argument_error(format!("argument `{text}` is not a char literal"));
    let mut characters = text.chars();
    if characters.next() != Some('\'') {
        return Err(invalid());
    }
    let value = match characters.next() {
        Some('\\') => match characters.next() {
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('0') => '\0',
            Some('\'') => '\'',
            Some('\\') => '\\',
            Some('u') => {
                if characters.next() != Some('{') {
                    return Err(invalid());
                }
                let mut digits = String::new();
                for character in characters.by_ref() {
                    if character == '}' {
                        break;
                    }
                    if !character.is_ascii_hexdigit() || digits.len() >= 6 {
                        return Err(invalid());
                    }
                    digits.push(character);
                }
                if digits.is_empty() {
                    return Err(invalid());
                }
                let scalar = u32::from_str_radix(&digits, 16).map_err(|_| invalid())?;
                char::from_u32(scalar).ok_or_else(invalid)?
            }
            _ => return Err(invalid()),
        },
        Some(character) if character != '\'' => character,
        _ => return Err(invalid()),
    };
    if characters.next() != Some('\'') || characters.next().is_some() {
        return Err(invalid());
    }
    Ok(ArgumentValue::Char(value as u32))
}

/// Parses the floating-point form of one [`parse_argument`] input: a required
/// fraction, an optional exponent, and an optional `f32`/`f64` suffix, with a
/// single rounding from decimal digits in the declared precision.
fn parse_float_argument(
    text: &str,
    sign: &str,
    digits: &str,
    fraction_and_more: &str,
) -> Result<ArgumentValue, Diagnostic> {
    let invalid = |detail: &str| {
        argument_error(format!(
            "argument `{text}` is not a float literal ({detail})"
        ))
    };
    let fraction_end = fraction_and_more
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let (fraction, mut tail) = fraction_and_more.split_at(fraction_end);
    if fraction.is_empty() {
        return Err(invalid("fraction requires at least one digit"));
    }
    let mut body = format!("{sign}{digits}.{fraction}");
    if matches!(tail.as_bytes().first(), Some(b'e') | Some(b'E')) {
        let mut exponent = &tail[1..];
        let negative_exponent = matches!(exponent.as_bytes().first(), Some(b'+') | Some(b'-'));
        if negative_exponent {
            exponent = &exponent[1..];
        }
        let exponent_digits = exponent
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if exponent_digits == 0 {
            return Err(invalid("exponent requires at least one digit"));
        }
        body.push_str(&tail[..1 + usize::from(negative_exponent) + exponent_digits]);
        tail = &tail[1 + usize::from(negative_exponent) + exponent_digits..];
    }
    let wide = match tail {
        "" | "f64" => true,
        "f32" => false,
        _ => return Err(invalid("only `f32` and `f64` suffixes are admitted")),
    };
    if wide {
        match body.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(ArgumentValue::Float64(value)),
            _ => Err(invalid("literal is outside the declared float range")),
        }
    } else {
        match body.parse::<f32>() {
            Ok(value) if value.is_finite() => Ok(ArgumentValue::Float32(value)),
            _ => Err(invalid("literal is outside the declared float range")),
        }
    }
}

/// One completed interpretation: the authenticated envelope plus whether the
/// outcome was a returned value (`true`) or any failure/capacity outcome
/// (`false`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Interpretation {
    pub envelope: String,
    pub returned: bool,
    /// Where a language failure happened, for human reports. The envelope does
    /// not carry it.
    pub failure: Option<FailureDetail>,
}

/// Deterministic facts from evaluating one already-validated resolved entry.
///
/// This is the reusable, artifact-free execution seam for authenticated
/// project snapshots. It carries no source, filesystem, process, or backend
/// authority: the caller owns validation and supplies the exact resolved
/// program plus its entry identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedEvaluation {
    pub outcome: ResolvedEvaluationOutcome,
    pub steps_used: usize,
    pub max_steps: usize,
    /// Where the failure happened when `outcome` is a language failure observed
    /// by an evaluator that records it.
    pub failure: Option<FailureDetail>,
    /// The condition that ended the entry with a nonzero result, when the
    /// evaluator observed one.
    pub decision: Option<TestDecision>,
}

/// Closed outcomes for the zero-argument `i64` resolved-entry profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolvedEvaluationOutcome {
    ReturnedI64(i64),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    /// An impossible state was observed after the caller's HIR validation.
    GuardError(String),
}

/// One normalized public owned-data value returned by the reference
/// interpreter. The outer invocation outcome remains separate from a
/// successful language-level `Result::Err`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnedDataValue {
    Bytes(Vec<u8>),
    OptionBytes(Option<Vec<u8>>),
    ResultBytesI64(Result<Vec<u8>, i64>),
}

/// Closed outcomes for the read-only public owned-data interpreter profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnedDataEvaluationOutcome {
    Returned(OwnedDataValue),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    GuardError(String),
}

/// Boundary cleanup observed while copying an interpreter-owned result into
/// its public host value. Each active returned `Bytes` carrier produces
/// exactly one event; `None` and `Result::Err` produce none.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnedDataCleanupEvent {
    CopyOutAndSettleBytes,
}

/// Deterministic, authority-free facts for one owned-data interpretation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedDataEvaluation {
    pub function_id: DeclarationId,
    pub outcome: OwnedDataEvaluationOutcome,
    pub cleanup_events: Vec<OwnedDataCleanupEvent>,
    pub steps_used: usize,
    pub max_steps: usize,
}

/// One normalized Project-v8 value returned by the reference interpreter.
/// Active byte payloads are copied into ordinary host-owned vectors first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PublicApiValue {
    I64(i64),
    Bool(bool),
    Usize(u64),
    Bytes(Vec<u8>),
    OptionBytes(Option<Vec<u8>>),
    ResultBytesI64(Result<Vec<u8>, i64>),
}

/// Closed outcome vocabulary for one Project-v8 public invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PublicApiEvaluationOutcome {
    Returned(PublicApiValue),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    GuardError(String),
}

/// Authority-free execution facts for one exact selected Project-v8 export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicApiEvaluation {
    pub function_id: DeclarationId,
    pub outcome: PublicApiEvaluationOutcome,
    pub cleanup_events: Vec<OwnedDataCleanupEvent>,
    pub steps_used: usize,
    pub max_steps: usize,
}

/// One normalized Project-v10 value. Owned UTF-8 is kept distinct from the
/// Project-v8 vocabulary so older callers cannot silently acquire a new
/// result shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnedUtf8ApiValue {
    I64(i64),
    Bool(bool),
    Usize(u64),
    Bytes(Vec<u8>),
    OptionBytes(Option<Vec<u8>>),
    ResultBytesI64(Result<Vec<u8>, i64>),
    Utf8(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnedUtf8ApiEvaluationOutcome {
    Returned(OwnedUtf8ApiValue),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    Utf8MaterializationLimitExceeded {
        attempted_materializations: u64,
        attempted_bytes: u64,
    },
    GuardError(String),
}

/// Public-boundary settlement after a private interpreter carrier has been
/// consumed. Internal drops do not create settlement evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnedUtf8SettlementEvent {
    CopyOutAndSettleBytes,
    CopyOutAndSettleUtf8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedUtf8ApiEvaluation {
    pub function_id: DeclarationId,
    pub outcome: OwnedUtf8ApiEvaluationOutcome,
    pub settlement_events: Vec<OwnedUtf8SettlementEvent>,
    pub steps_used: usize,
    pub max_steps: usize,
    pub utf8_materializations_used: u64,
    pub utf8_materializations_max: u64,
    pub utf8_bytes_used: u64,
    pub utf8_bytes_max: u64,
}

/// One identity-bound Project-v9 flat-record member. The vector containing
/// these values is always in authenticated descriptor order; it is not a
/// target layout or an offset-bearing aggregate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FlatOwnedRecordMemberValue {
    I64(i64),
    Bool(bool),
    Usize(u64),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlatOwnedRecordMember {
    pub field_id: DeclarationId,
    pub value: FlatOwnedRecordMemberValue,
}

/// Target-neutral copy-out of one authenticated Project-v9 result record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlatOwnedRecordValue {
    pub record_id: DeclarationId,
    pub fields: Vec<FlatOwnedRecordMember>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FlatOwnedRecordEvaluationOutcome {
    Returned(FlatOwnedRecordValue),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    GuardError(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlatOwnedRecordEvaluation {
    pub function_id: DeclarationId,
    pub outcome: FlatOwnedRecordEvaluationOutcome,
    pub cleanup_events: Vec<OwnedDataCleanupEvent>,
    pub steps_used: usize,
    pub max_steps: usize,
}

/// Closed outcomes for one hosted Language Command I/O v1 invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandEvaluationOutcome {
    ReturnedBool(bool),
    LanguageFailure(NormalizedStatus),
    FuelExhausted,
    CallDepthExceeded,
    GuardError(String),
}

/// Deterministic execution facts for one hosted language-command invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandEvaluation {
    pub outcome: CommandEvaluationOutcome,
    pub steps_used: usize,
    pub max_steps: usize,
}

/// Evaluate one exact zero-argument `i64` entry from already-validated HIR.
///
/// The selected identity must equal `program.entrypoint`; this API never
/// redirects execution to another function in the closure. The admitted
/// closure is checked again against the deterministic interpreter surface,
/// but the HIR itself is not rebuilt, parsed, or re-resolved. Evaluation runs
/// on the same fixed-size stack as [`interpret`] and performs no I/O.
pub(crate) fn evaluate_resolved_zero_arg_i64(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    max_steps: usize,
) -> Result<ResolvedEvaluation, Vec<Diagnostic>> {
    let evaluated = resolved_case::evaluate_resolved_zero_arg_i64_function(
        program,
        entry_id,
        max_steps,
        true,
        PreparedCancellation::Never,
    )?;
    let outcome = match evaluated.outcome {
        PreparedResolvedEvaluationOutcome::ReturnedI64(value) => {
            ResolvedEvaluationOutcome::ReturnedI64(value)
        }
        PreparedResolvedEvaluationOutcome::LanguageFailure(status) => {
            ResolvedEvaluationOutcome::LanguageFailure(status)
        }
        PreparedResolvedEvaluationOutcome::FuelExhausted => {
            ResolvedEvaluationOutcome::FuelExhausted
        }
        PreparedResolvedEvaluationOutcome::CallDepthExceeded => {
            ResolvedEvaluationOutcome::CallDepthExceeded
        }
        PreparedResolvedEvaluationOutcome::Cancelled { .. } => {
            ResolvedEvaluationOutcome::GuardError(
                "unexpected cancellation in legacy resolved evaluation".to_owned(),
            )
        }
        PreparedResolvedEvaluationOutcome::GuardError(detail) => {
            ResolvedEvaluationOutcome::GuardError(detail)
        }
    };
    Ok(ResolvedEvaluation {
        outcome,
        steps_used: evaluated.steps_used,
        max_steps: evaluated.max_steps,
        failure: evaluated.failure,
        decision: evaluated.decision,
    })
}

/// Evaluate one exact public owned-data export from already-validated HIR.
///
/// This is a read-only reference lane: it accepts exactly one invocation-
/// borrowed `Slice<u8>` and one of the three Project-v8 result shapes
/// (`Bytes`, `Option<Bytes>`, or `Result<Bytes, i64>`). It performs no target
/// execution and grants no filesystem, process, publication, or raw-carrier
/// authority. Copy-out consumes the interpreter carrier and records its one
/// normalized settlement event.
pub fn evaluate_resolved_owned_data(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    input: &[u8],
    max_steps: usize,
) -> Result<OwnedDataEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "owned-data evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if input.len() as u64 > crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES {
        return Err(vec![argument_error(format!(
            "owned-data argument exceeds {} bytes",
            crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES
        ))]);
    }
    let entry = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry_id)
        .ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("resolved owned-data export `{entry_id}` is absent"),
            )]
        })?;
    let explicit_entry = program
        .declarations
        .declaration(&entry.id)
        .is_some_and(|declaration| declaration.identity_origin == hir::IdentityOrigin::Explicit);
    if !explicit_entry {
        return Err(vec![selection_error(
            REASON_AUTOMATIC_IDENTITY,
            format!("resolved owned-data export `{entry_id}` has no explicit stable identity"),
        )]);
    }
    let [parameter] = entry.params.as_slice() else {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_PARAMETER_TYPE,
            format!("resolved owned-data export `{entry_id}` must take one borrowed Slice<u8>"),
        )]);
    };
    if parameter.ty != ResolvedType::SliceU8 || parameter.ownership != hir::OwnershipMode::Borrow {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_PARAMETER_TYPE,
            format!("resolved owned-data export `{entry_id}` must take one borrowed Slice<u8>"),
        )]);
    }
    if !owned_data_result_is_admitted(&entry.return_type) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!(
                "resolved owned-data export `{entry_id}` must return Bytes, Option<Bytes>, or Result<Bytes, i64>"
            ),
        )]);
    }
    if !entry.effects.is_empty() {
        return Err(vec![selection_error(
            REASON_DECLARED_EFFECTS,
            format!("resolved owned-data export `{entry_id}` declares effects"),
        )]);
    }

    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    let admitted = admitted_resolved_functions(program);
    scan_closure(entry_id, &admitted, program)?;
    let arguments = [(
        parameter.name.clone(),
        ArgumentValue::BorrowedSlice(input.to_vec()),
    )];
    let return_type = entry.return_type.clone();

    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("semaprax-owned-data-evaluate".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                let (evaluated, steps_used, _) = evaluate_resolved_entry(
                    entry, &arguments, &admitted, program, max_steps, false,
                );
                let mut cleanup_events = Vec::with_capacity(1);
                let outcome = match evaluated {
                    Ok(value) => {
                        match copy_out_owned_data(value, &return_type, &mut cleanup_events) {
                            Ok(value) => OwnedDataEvaluationOutcome::Returned(value),
                            Err(detail) => {
                                OwnedDataEvaluationOutcome::GuardError(detail.to_owned())
                            }
                        }
                    }
                    Err(Flow::Failure(status)) => {
                        OwnedDataEvaluationOutcome::LanguageFailure(status)
                    }
                    Err(Flow::Exhausted) => OwnedDataEvaluationOutcome::FuelExhausted,
                    Err(Flow::DepthExceeded) => OwnedDataEvaluationOutcome::CallDepthExceeded,
                    Err(Flow::Cancelled { .. }) => OwnedDataEvaluationOutcome::GuardError(
                        "unexpected cancellation in legacy owned-data evaluation".to_owned(),
                    ),
                    Err(Flow::Utf8MaterializationLimitExceeded { .. }) => {
                        OwnedDataEvaluationOutcome::GuardError(
                            "unexpected UTF-8 materialization limit in legacy owned-data evaluation"
                                .to_owned(),
                        )
                    }
                    Err(Flow::Guard(detail)) => {
                        OwnedDataEvaluationOutcome::GuardError(detail.to_owned())
                    }
                    Err(Flow::Residual(_) | Flow::Lexical(_)) => OwnedDataEvaluationOutcome::GuardError(
                        owned_try::ESCAPED_RESIDUAL_GUARD.to_owned(),
                    ),
                };
                OwnedDataEvaluation {
                    function_id: entry.id.clone(),
                    outcome,
                    cleanup_events,
                    steps_used,
                    max_steps,
                }
            })
            .map_err(|error| {
                vec![guard_error(&format!(
                    "owned-data evaluation thread failed to start: {error}"
                ))]
            })?;
        worker.join().map_err(|_| {
            vec![guard_error(
                "owned-data evaluation thread panicked after HIR validation",
            )]
        })
    })
}

/// Evaluate one exact Project-v8 public export from already-validated HIR.
///
/// Selection authority remains with the caller's authenticated Project
/// revision. This function accepts no descriptor, filesystem or process
/// authority and does not infer an export set from the program.
pub(crate) fn evaluate_resolved_public_api(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[PublicApiArgument<'_>],
    max_steps: usize,
) -> Result<PublicApiEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "public API evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if arguments.len() > crate::project::MAX_PUBLIC_API_PARAMETERS {
        return Err(vec![argument_error(format!(
            "public API invocation exceeds {} parameters",
            crate::project::MAX_PUBLIC_API_PARAMETERS
        ))]);
    }
    let mut borrowed_bytes = 0usize;
    for argument in arguments {
        let length = match argument {
            PublicApiArgument::BorrowStr(value) => value.len(),
            PublicApiArgument::BorrowSliceU8(value) => value.len(),
            PublicApiArgument::I64(_)
            | PublicApiArgument::U8(_)
            | PublicApiArgument::Usize(_)
            | PublicApiArgument::Bool(_) => 0,
        };
        borrowed_bytes = borrowed_bytes.checked_add(length).ok_or_else(|| {
            vec![argument_error(
                "public API cumulative borrowed input byte count overflowed".to_owned(),
            )]
        })?;
        if borrowed_bytes > crate::project::MAX_PUBLIC_API_BORROWED_INPUT_BYTES {
            return Err(vec![argument_error(format!(
                "public API cumulative borrowed input exceeds {} bytes",
                crate::project::MAX_PUBLIC_API_BORROWED_INPUT_BYTES
            ))]);
        }
    }
    let entry = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry_id)
        .ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("resolved public API export `{entry_id}` is absent"),
            )]
        })?;
    let explicit_entry = program
        .declarations
        .declaration(&entry.id)
        .is_some_and(|declaration| declaration.identity_origin == hir::IdentityOrigin::Explicit);
    if !explicit_entry {
        return Err(vec![selection_error(
            REASON_AUTOMATIC_IDENTITY,
            format!("resolved public API export `{entry_id}` has no explicit stable identity"),
        )]);
    }
    if entry.params.len() != arguments.len() {
        return Err(vec![argument_error(format!(
            "resolved public API export `{entry_id}` takes {} argument(s), {} were provided",
            entry.params.len(),
            arguments.len()
        ))]);
    }
    for (index, (parameter, argument)) in entry.params.iter().zip(arguments).enumerate() {
        let admitted = public_api_argument_matches(parameter, argument);
        if !admitted {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_PARAMETER_TYPE,
                format!(
                    "resolved public API export `{entry_id}` parameter {index} disagrees with its exact Project-v8 argument"
                ),
            )]);
        }
    }
    if !public_api_result_is_admitted(&entry.return_type) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!("resolved public API export `{entry_id}` has a non-v8 result type"),
        )]);
    }
    if !entry.effects.is_empty() {
        return Err(vec![selection_error(
            REASON_DECLARED_EFFECTS,
            format!("resolved public API export `{entry_id}` declares effects"),
        )]);
    }
    if !entry.requires.is_empty() || !entry.ensures.is_empty() {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("resolved public API export `{entry_id}` declares contracts"),
        )]);
    }

    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    let admitted = admitted_resolved_functions(program);
    if !admitted.contains_key(entry_id) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("resolved public API export `{entry_id}` is outside the interpreter profile"),
        )]);
    }
    let closure = scan_closure(entry_id, &admitted, program)?;
    if closure.len() > crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!(
                "public API selected closure exceeds {} functions",
                crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS
            ),
        )]);
    }
    for id in &closure {
        let function = admitted.get(id.as_str()).ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("public API closure function `{id}` is not admitted"),
            )]
        })?;
        if !function.effects.is_empty()
            || !function.requires.is_empty()
            || !function.ensures.is_empty()
        {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("public API closure function `{id}` must be effect- and contract-free"),
            )]);
        }
    }
    require_acyclic_public_api_closure(entry_id, &admitted)?;

    // Snapshot borrowed carriers before spawning the fixed-stack evaluator.
    let arguments = entry
        .params
        .iter()
        .zip(arguments)
        .map(|(parameter, argument)| {
            let value = match argument {
                PublicApiArgument::I64(value) => ArgumentValue::Int(*value),
                PublicApiArgument::U8(value) => ArgumentValue::Uint8(*value),
                PublicApiArgument::Usize(value) => ArgumentValue::Usize(*value),
                PublicApiArgument::Bool(value) => ArgumentValue::Bool(*value),
                PublicApiArgument::BorrowStr(value) => {
                    ArgumentValue::BorrowedStr((*value).to_owned())
                }
                PublicApiArgument::BorrowSliceU8(value) => {
                    ArgumentValue::BorrowedSlice((*value).to_vec())
                }
            };
            (parameter.name.clone(), value)
        })
        .collect::<Vec<_>>();
    let return_type = entry.return_type.clone();

    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("semaprax-public-api-evaluate".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                let (evaluated, steps_used, _) = evaluate_resolved_entry(
                    entry, &arguments, &admitted, program, max_steps, false,
                );
                let mut cleanup_events = Vec::with_capacity(1);
                let outcome = match evaluated {
                    Ok(value) => {
                        match copy_out_public_api(value, &return_type, &mut cleanup_events) {
                            Ok(value) => PublicApiEvaluationOutcome::Returned(value),
                            Err(detail) => {
                                PublicApiEvaluationOutcome::GuardError(detail.to_owned())
                            }
                        }
                    }
                    Err(Flow::Failure(status)) => {
                        PublicApiEvaluationOutcome::LanguageFailure(status)
                    }
                    Err(Flow::Exhausted) => PublicApiEvaluationOutcome::FuelExhausted,
                    Err(Flow::DepthExceeded) => PublicApiEvaluationOutcome::CallDepthExceeded,
                    Err(Flow::Cancelled { .. }) => PublicApiEvaluationOutcome::GuardError(
                        "unexpected cancellation in public API evaluation".to_owned(),
                    ),
                    Err(Flow::Utf8MaterializationLimitExceeded { .. }) => {
                        PublicApiEvaluationOutcome::GuardError(
                            "unexpected UTF-8 materialization limit in Project-v8 evaluation"
                                .to_owned(),
                        )
                    }
                    Err(Flow::Guard(detail)) => {
                        PublicApiEvaluationOutcome::GuardError(detail.to_owned())
                    }
                    Err(Flow::Residual(_) | Flow::Lexical(_)) => {
                        PublicApiEvaluationOutcome::GuardError(
                            owned_try::ESCAPED_RESIDUAL_GUARD.to_owned(),
                        )
                    }
                };
                PublicApiEvaluation {
                    function_id: entry.id.clone(),
                    outcome,
                    cleanup_events,
                    steps_used,
                    max_steps,
                }
            })
            .map_err(|error| {
                vec![guard_error(&format!(
                    "public API evaluation thread failed to start: {error}"
                ))]
            })?;
        worker.join().map_err(|_| {
            vec![guard_error(
                "public API evaluation thread panicked after HIR validation",
            )]
        })
    })
}

/// Evaluate one exact Project-v9 flat owned-record export from validated HIR.
///
/// The caller supplies the independently replayed descriptor export. This
/// lane rechecks its complete identity/type inventory against HIR, then keeps
/// the runtime record private until its sole byte carrier has been copied and
/// settled. Descriptor order is preserved without exposing a target layout.
pub(crate) fn evaluate_resolved_flat_owned_record_api(
    program: &hir::ResolvedProgram,
    expected: &crate::project::FlatOwnedRecordExport,
    arguments: &[PublicApiArgument<'_>],
    max_steps: usize,
) -> Result<FlatOwnedRecordEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "flat owned-record evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if arguments.len() > crate::project::MAX_PUBLIC_API_PARAMETERS {
        return Err(vec![argument_error(format!(
            "flat owned-record invocation exceeds {} parameters",
            crate::project::MAX_PUBLIC_API_PARAMETERS
        ))]);
    }
    validate_public_api_borrowed_input_bound(arguments, "flat owned-record")?;

    let entry_id = expected.stable_id().as_str();
    let entry = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry_id)
        .ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("resolved flat owned-record export `{entry_id}` is absent"),
            )]
        })?;
    if entry.id == program.entrypoint
        || program
            .declarations
            .declaration(&entry.id)
            .is_none_or(|declaration| declaration.identity_origin != hir::IdentityOrigin::Explicit)
    {
        return Err(vec![selection_error(
            REASON_AUTOMATIC_IDENTITY,
            format!(
                "resolved flat owned-record export `{entry_id}` is not an explicit non-entry identity"
            ),
        )]);
    }
    if entry.params.len() != expected.parameters().len() || entry.params.len() != arguments.len() {
        return Err(vec![argument_error(format!(
            "resolved flat owned-record export `{entry_id}` argument inventory disagrees with its descriptor"
        ))]);
    }
    for (index, ((parameter, expected_parameter), argument)) in entry
        .params
        .iter()
        .zip(expected.parameters())
        .zip(arguments)
        .enumerate()
    {
        let (expected_id, expected_name, expected_type) = expected_parameter;
        if parameter.id.as_str() != expected_id
            || parameter.name != *expected_name
            || !public_api_parameter_type_matches(parameter, *expected_type)
            || !public_api_argument_matches(parameter, argument)
        {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_PARAMETER_TYPE,
                format!(
                    "resolved flat owned-record export `{entry_id}` parameter {index} disagrees with its exact descriptor and argument"
                ),
            )]);
        }
    }
    validate_flat_owned_record_result_shape(program, entry, expected)?;
    if !entry.effects.is_empty() {
        return Err(vec![selection_error(
            REASON_DECLARED_EFFECTS,
            format!("resolved flat owned-record export `{entry_id}` declares effects"),
        )]);
    }
    if !entry.requires.is_empty() || !entry.ensures.is_empty() {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("resolved flat owned-record export `{entry_id}` declares contracts"),
        )]);
    }

    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    let admitted = admitted_resolved_functions(program);
    if !admitted.contains_key(entry_id) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!(
                "resolved flat owned-record export `{entry_id}` is outside the interpreter profile"
            ),
        )]);
    }
    let closure = scan_closure(entry_id, &admitted, program)?;
    if closure.len() > crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!(
                "flat owned-record selected closure exceeds {} functions",
                crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS
            ),
        )]);
    }
    for id in &closure {
        let function = admitted.get(id.as_str()).ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("flat owned-record closure function `{id}` is not admitted"),
            )]
        })?;
        if !function.effects.is_empty()
            || !function.requires.is_empty()
            || !function.ensures.is_empty()
        {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!(
                    "flat owned-record closure function `{id}` must be effect- and contract-free"
                ),
            )]);
        }
    }
    require_acyclic_public_api_closure(entry_id, &admitted)?;

    let arguments = entry
        .params
        .iter()
        .zip(arguments)
        .map(|(parameter, argument)| {
            let value = match argument {
                PublicApiArgument::I64(value) => ArgumentValue::Int(*value),
                PublicApiArgument::U8(value) => ArgumentValue::Uint8(*value),
                PublicApiArgument::Usize(value) => ArgumentValue::Usize(*value),
                PublicApiArgument::Bool(value) => ArgumentValue::Bool(*value),
                PublicApiArgument::BorrowStr(value) => {
                    ArgumentValue::BorrowedStr((*value).to_owned())
                }
                PublicApiArgument::BorrowSliceU8(value) => {
                    ArgumentValue::BorrowedSlice((*value).to_vec())
                }
            };
            (parameter.name.clone(), value)
        })
        .collect::<Vec<_>>();

    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("semaprax-flat-owned-record-evaluate".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                let (evaluated, steps_used, _) = evaluate_resolved_entry(
                    entry, &arguments, &admitted, program, max_steps, false,
                );
                let mut cleanup_events = Vec::with_capacity(1);
                let outcome = match evaluated {
                    Ok(value) => {
                        match copy_out_flat_owned_record(value, expected, &mut cleanup_events) {
                            Ok(value) => FlatOwnedRecordEvaluationOutcome::Returned(value),
                            Err(detail) => {
                                FlatOwnedRecordEvaluationOutcome::GuardError(detail.to_owned())
                            }
                        }
                    }
                    Err(Flow::Failure(status)) => {
                        FlatOwnedRecordEvaluationOutcome::LanguageFailure(status)
                    }
                    Err(Flow::Exhausted) => FlatOwnedRecordEvaluationOutcome::FuelExhausted,
                    Err(Flow::DepthExceeded) => FlatOwnedRecordEvaluationOutcome::CallDepthExceeded,
                    Err(Flow::Cancelled { .. }) => FlatOwnedRecordEvaluationOutcome::GuardError(
                        "unexpected cancellation in flat owned-record evaluation".to_owned(),
                    ),
                    Err(Flow::Utf8MaterializationLimitExceeded { .. }) => {
                        FlatOwnedRecordEvaluationOutcome::GuardError(
                            "unexpected UTF-8 materialization limit in Project-v9 evaluation"
                                .to_owned(),
                        )
                    }
                    Err(Flow::Guard(detail)) => {
                        FlatOwnedRecordEvaluationOutcome::GuardError(detail.to_owned())
                    }
                    Err(Flow::Residual(_) | Flow::Lexical(_)) => {
                        FlatOwnedRecordEvaluationOutcome::GuardError(
                            owned_try::ESCAPED_RESIDUAL_GUARD.to_owned(),
                        )
                    }
                };
                FlatOwnedRecordEvaluation {
                    function_id: entry.id.clone(),
                    outcome,
                    cleanup_events,
                    steps_used,
                    max_steps,
                }
            })
            .map_err(|error| {
                vec![guard_error(&format!(
                    "flat owned-record evaluation thread failed to start: {error}"
                ))]
            })?;
        worker.join().map_err(|_| {
            vec![guard_error(
                "flat owned-record evaluation thread panicked after HIR validation",
            )]
        })
    })
}

/// Evaluate one exact Project-v10 descriptor export against already-validated
/// HIR. The caller owns descriptor authentication; this seam independently
/// replays every selected signature/identity fact and the complete reachable
/// closure before enabling the fixed UTF-8 materialization meter.
pub(crate) fn evaluate_resolved_owned_utf8_api(
    program: &hir::ResolvedProgram,
    expected: &crate::project::PublicApiExport,
    arguments: &[PublicApiArgument<'_>],
    max_steps: usize,
) -> Result<OwnedUtf8ApiEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "owned UTF-8 API evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if arguments.len() > crate::project::MAX_PUBLIC_API_PARAMETERS {
        return Err(vec![argument_error(format!(
            "owned UTF-8 API invocation exceeds {} parameters",
            crate::project::MAX_PUBLIC_API_PARAMETERS
        ))]);
    }
    validate_public_api_borrowed_input_bound(arguments, "owned UTF-8 API")?;

    let entry_id = expected.stable_id().as_str();
    let entry = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry_id)
        .ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("resolved owned UTF-8 export `{entry_id}` is absent"),
            )]
        })?;
    if entry.id == program.entrypoint
        || program
            .declarations
            .declaration(&entry.id)
            .is_none_or(|declaration| declaration.identity_origin != hir::IdentityOrigin::Explicit)
    {
        return Err(vec![selection_error(
            REASON_AUTOMATIC_IDENTITY,
            format!(
                "resolved owned UTF-8 export `{entry_id}` is not an explicit non-entry identity"
            ),
        )]);
    }
    if entry.params.len() != expected.parameters().len() || entry.params.len() != arguments.len() {
        return Err(vec![argument_error(format!(
            "resolved owned UTF-8 export `{entry_id}` argument inventory disagrees with its descriptor"
        ))]);
    }
    for (index, ((parameter, descriptor_parameter), argument)) in entry
        .params
        .iter()
        .zip(expected.parameters())
        .zip(arguments)
        .enumerate()
    {
        if parameter.id != *descriptor_parameter.stable_id()
            || parameter.name != descriptor_parameter.source_name()
            || !public_api_parameter_type_matches(parameter, descriptor_parameter.ty())
            || !public_api_argument_matches(parameter, argument)
        {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_PARAMETER_TYPE,
                format!(
                    "resolved owned UTF-8 export `{entry_id}` parameter {index} disagrees with its exact descriptor and argument"
                ),
            )]);
        }
    }
    if !owned_utf8_api_result_matches(&entry.return_type, expected.result()) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!(
                "resolved owned UTF-8 export `{entry_id}` result disagrees with its exact descriptor"
            ),
        )]);
    }

    let admitted = program
        .functions
        .iter()
        .filter(|function| {
            resolved_owned_utf8_signature_is_admitted(function, &program.declarations)
        })
        .map(|function| (function.id.as_str(), function))
        .collect::<BTreeMap<_, _>>();
    if !admitted.contains_key(entry_id) {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("resolved owned UTF-8 export `{entry_id}` is outside the interpreter profile"),
        )]);
    }
    let closure = scan_closure(entry_id, &admitted, program)?;
    if closure.len() > crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!(
                "owned UTF-8 selected closure exceeds {} functions",
                crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS
            ),
        )]);
    }
    for id in &closure {
        let function = admitted.get(id.as_str()).ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("owned UTF-8 closure function `{id}` is not admitted"),
            )]
        })?;
        crate::project::validate_owned_utf8_closure_function(function).map_err(|detail| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!("owned UTF-8 closure function `{id}` failed replay: {detail}"),
            )]
        })?;
    }
    require_acyclic_public_api_closure(entry_id, &admitted)?;

    // Borrowed host carriers are bounded above and snapshotted before the
    // evaluator thread. They are not owned UTF-8 runtime materializations.
    let arguments = entry
        .params
        .iter()
        .zip(arguments)
        .map(|(parameter, argument)| {
            let value = match argument {
                PublicApiArgument::I64(value) => ArgumentValue::Int(*value),
                PublicApiArgument::U8(value) => ArgumentValue::Uint8(*value),
                PublicApiArgument::Usize(value) => ArgumentValue::Usize(*value),
                PublicApiArgument::Bool(value) => ArgumentValue::Bool(*value),
                PublicApiArgument::BorrowStr(value) => {
                    ArgumentValue::BorrowedStr((*value).to_owned())
                }
                PublicApiArgument::BorrowSliceU8(value) => {
                    ArgumentValue::BorrowedSlice((*value).to_vec())
                }
            };
            (parameter.name.clone(), value)
        })
        .collect::<Vec<_>>();
    let return_type = entry.return_type.clone();

    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("semaprax-owned-utf8-api-evaluate".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                let (evaluated, steps_used, _, (utf8_materializations_used, utf8_bytes_used)) =
                    evaluate_resolved_entry_with_utf8_budget(
                        entry,
                        &arguments,
                        &admitted,
                        program,
                        max_steps,
                        false,
                        Utf8MaterializationBudget::fixed(),
                    );
                let mut settlement_events = Vec::with_capacity(1);
                let outcome = match evaluated {
                    Ok(value) => {
                        match copy_out_owned_utf8_api(value, &return_type, &mut settlement_events) {
                            Ok(value) => OwnedUtf8ApiEvaluationOutcome::Returned(value),
                            Err(detail) => {
                                OwnedUtf8ApiEvaluationOutcome::GuardError(detail.to_owned())
                            }
                        }
                    }
                    Err(Flow::Failure(status)) => {
                        OwnedUtf8ApiEvaluationOutcome::LanguageFailure(status)
                    }
                    Err(Flow::Exhausted) => OwnedUtf8ApiEvaluationOutcome::FuelExhausted,
                    Err(Flow::DepthExceeded) => OwnedUtf8ApiEvaluationOutcome::CallDepthExceeded,
                    Err(Flow::Utf8MaterializationLimitExceeded {
                        attempted_materializations,
                        attempted_bytes,
                    }) => OwnedUtf8ApiEvaluationOutcome::Utf8MaterializationLimitExceeded {
                        attempted_materializations,
                        attempted_bytes,
                    },
                    Err(Flow::Cancelled { .. }) => OwnedUtf8ApiEvaluationOutcome::GuardError(
                        "unexpected cancellation in owned UTF-8 API evaluation".to_owned(),
                    ),
                    Err(Flow::Guard(detail)) => {
                        OwnedUtf8ApiEvaluationOutcome::GuardError(detail.to_owned())
                    }
                    Err(Flow::Residual(_) | Flow::Lexical(_)) => {
                        OwnedUtf8ApiEvaluationOutcome::GuardError(
                            owned_try::ESCAPED_RESIDUAL_GUARD.to_owned(),
                        )
                    }
                };
                OwnedUtf8ApiEvaluation {
                    function_id: entry.id.clone(),
                    outcome,
                    settlement_events,
                    steps_used,
                    max_steps,
                    utf8_materializations_used,
                    utf8_materializations_max: MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS,
                    utf8_bytes_used,
                    utf8_bytes_max: MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES,
                }
            })
            .map_err(|error| {
                vec![guard_error(&format!(
                    "owned UTF-8 API evaluation thread failed to start: {error}"
                ))]
            })?;
        worker.join().map_err(|_| {
            vec![guard_error(
                "owned UTF-8 API evaluation thread panicked after HIR validation",
            )]
        })
    })
}

fn owned_data_result_is_admitted(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Bytes)
        || matches!(
            ty,
            ResolvedType::Nominal {
                declaration,
                arguments,
            } if declaration.as_str() == crate::prelude::OPTION_ID
                && arguments.as_slice() == [ResolvedType::Bytes]
        )
        || matches!(
            ty,
            ResolvedType::Nominal {
                declaration,
                arguments,
            } if declaration.as_str() == crate::prelude::RESULT_ID
                && arguments.as_slice() == [ResolvedType::Bytes, ResolvedType::I64]
        )
}

fn settle_interpreted_bytes(
    value: Value,
    cleanup_events: &mut Vec<OwnedDataCleanupEvent>,
) -> Result<Vec<u8>, &'static str> {
    let Value::Bytes(value) = value else {
        return Err("owned-data result payload is not Bytes");
    };
    if matches!(value.bytes, construction_fusion::Backing::Leased(_)) {
        return Err("private invocation-owned range cannot cross the public ABI");
    }
    if value.bytes.len() as u64 > crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES {
        return Err("owned-data result exceeds the public output bound");
    }
    let bytes = value.bytes.as_ref().to_vec();
    cleanup_events.push(OwnedDataCleanupEvent::CopyOutAndSettleBytes);
    Ok(bytes)
}

fn copy_out_flat_owned_record(
    value: Value,
    expected: &crate::project::FlatOwnedRecordExport,
    cleanup_events: &mut Vec<OwnedDataCleanupEvent>,
) -> Result<FlatOwnedRecordValue, &'static str> {
    let Value::Record(record) = value else {
        return Err("flat owned-record result is not the private record carrier");
    };
    if record.record != *expected.record_id() || record.fields.len() != expected.fields().len() {
        return Err(
            "flat owned-record carrier identity or field inventory disagrees with its descriptor",
        );
    }

    // Authenticate the complete carrier before consuming or publishing any
    // member. This includes the sole owned field and every scalar field.
    for field in expected.fields() {
        let Some(value) = record.fields.get(field.stable_id()) else {
            return Err("flat owned-record carrier is missing an authenticated field");
        };
        let type_matches = matches!(
            (field.ty(), value),
            (crate::project::FlatOwnedRecordFieldType::I64, Value::Int(_))
                | (
                    crate::project::FlatOwnedRecordFieldType::Bool,
                    Value::Bool(_)
                )
                | (
                    crate::project::FlatOwnedRecordFieldType::Usize,
                    Value::Usize(_)
                )
                | (
                    crate::project::FlatOwnedRecordFieldType::OwnedBytes,
                    Value::Bytes(_)
                )
        );
        if !type_matches {
            return Err("flat owned-record carrier field type disagrees with its descriptor");
        }
    }

    let mut record = Arc::try_unwrap(record)
        .map_err(|_| "flat owned-record result still has a live alias at copy-out")?;
    let owned_field = expected
        .fields()
        .iter()
        .find(|field| field.ty() == crate::project::FlatOwnedRecordFieldType::OwnedBytes)
        .ok_or("flat owned-record descriptor has no owned Bytes field")?;
    let owned_value = record
        .fields
        .remove(owned_field.stable_id())
        .ok_or("flat owned-record carrier lost its owned Bytes field")?;
    let settled_bytes = settle_interpreted_bytes(owned_value, cleanup_events)?;

    // Scalar host values are not constructed until byte copy and settlement
    // have both succeeded. Output remains in descriptor order.
    let mut settled_bytes = Some(settled_bytes);
    let mut fields = Vec::with_capacity(expected.fields().len());
    for field in expected.fields() {
        let value = match field.ty() {
            crate::project::FlatOwnedRecordFieldType::OwnedBytes => {
                FlatOwnedRecordMemberValue::Bytes(
                    settled_bytes
                        .take()
                        .ok_or("flat owned-record Bytes field was published more than once")?,
                )
            }
            crate::project::FlatOwnedRecordFieldType::I64 => {
                let Some(Value::Int(value)) = record.fields.remove(field.stable_id()) else {
                    return Err("flat owned-record i64 field changed after authentication");
                };
                FlatOwnedRecordMemberValue::I64(value)
            }
            crate::project::FlatOwnedRecordFieldType::Bool => {
                let Some(Value::Bool(value)) = record.fields.remove(field.stable_id()) else {
                    return Err("flat owned-record bool field changed after authentication");
                };
                FlatOwnedRecordMemberValue::Bool(value)
            }
            crate::project::FlatOwnedRecordFieldType::Usize => {
                let Some(Value::Usize(value)) = record.fields.remove(field.stable_id()) else {
                    return Err("flat owned-record usize field changed after authentication");
                };
                FlatOwnedRecordMemberValue::Usize(value)
            }
        };
        fields.push(FlatOwnedRecordMember {
            field_id: field.stable_id().clone(),
            value,
        });
    }
    if !record.fields.is_empty() || settled_bytes.is_some() {
        return Err("flat owned-record carrier retained an unauthenticated field");
    }
    Ok(FlatOwnedRecordValue {
        record_id: expected.record_id().clone(),
        fields,
    })
}

fn copy_out_owned_data(
    value: Value,
    expected: &ResolvedType,
    cleanup_events: &mut Vec<OwnedDataCleanupEvent>,
) -> Result<OwnedDataValue, &'static str> {
    if expected == &ResolvedType::Bytes {
        return settle_interpreted_bytes(value, cleanup_events).map(OwnedDataValue::Bytes);
    }
    let Value::Variant(value) = value else {
        return Err("owned-data result is not the authenticated variant carrier");
    };
    if &value.ty != expected {
        return Err("owned-data result carrier type disagrees with its signature");
    }
    let mut value = Arc::try_unwrap(value)
        .map_err(|_| "owned-data result still has a live alias at copy-out")?;
    match value.variant.as_str() {
        crate::prelude::OPTION_ID => match value.case.as_str() {
            crate::prelude::OPTION_NONE_ID if value.fields.is_empty() => {
                Ok(OwnedDataValue::OptionBytes(None))
            }
            crate::prelude::OPTION_SOME_ID if value.fields.len() == 1 => {
                let (field, payload) = value
                    .fields
                    .pop_first()
                    .ok_or("Option::Some result has no authenticated value payload")?;
                if field.as_str() != crate::prelude::OPTION_SOME_VALUE_ID {
                    return Err("Option::Some result has an unauthenticated payload identity");
                }
                settle_interpreted_bytes(payload, cleanup_events)
                    .map(Some)
                    .map(OwnedDataValue::OptionBytes)
            }
            _ => Err("Option<Bytes> result has an invalid active case or payload inventory"),
        },
        crate::prelude::RESULT_ID => match value.case.as_str() {
            crate::prelude::RESULT_OK_ID if value.fields.len() == 1 => {
                let (field, payload) = value
                    .fields
                    .pop_first()
                    .ok_or("Result::Ok result has no authenticated value payload")?;
                if field.as_str() != crate::prelude::RESULT_OK_VALUE_ID {
                    return Err("Result::Ok result has an unauthenticated payload identity");
                }
                settle_interpreted_bytes(payload, cleanup_events)
                    .map(Ok)
                    .map(OwnedDataValue::ResultBytesI64)
            }
            crate::prelude::RESULT_ERR_ID if value.fields.len() == 1 => {
                let (field, error) = value
                    .fields
                    .pop_first()
                    .ok_or("Result::Err result has no authenticated error payload")?;
                if field.as_str() != crate::prelude::RESULT_ERR_ERROR_ID {
                    return Err("Result::Err result has an unauthenticated payload identity");
                }
                let Value::Int(error) = error else {
                    return Err("Result::Err payload is not i64");
                };
                Ok(OwnedDataValue::ResultBytesI64(Err(error)))
            }
            _ => Err("Result<Bytes, i64> has an invalid active case or payload inventory"),
        },
        _ => Err("owned-data result uses an unauthenticated variant identity"),
    }
}

fn copy_out_public_api(
    value: Value,
    expected: &ResolvedType,
    cleanup_events: &mut Vec<OwnedDataCleanupEvent>,
) -> Result<PublicApiValue, &'static str> {
    match expected {
        ResolvedType::I64 => match value {
            Value::Int(value) => Ok(PublicApiValue::I64(value)),
            _ => Err("public API i64 result disagrees with its signature"),
        },
        ResolvedType::Bool => match value {
            Value::Bool(value) => Ok(PublicApiValue::Bool(value)),
            _ => Err("public API bool result disagrees with its signature"),
        },
        ResolvedType::Usize => match value {
            Value::Usize(value) => Ok(PublicApiValue::Usize(value)),
            _ => Err("public API usize result disagrees with its signature"),
        },
        _ => match copy_out_owned_data(value, expected, cleanup_events)? {
            OwnedDataValue::Bytes(value) => Ok(PublicApiValue::Bytes(value)),
            OwnedDataValue::OptionBytes(value) => Ok(PublicApiValue::OptionBytes(value)),
            OwnedDataValue::ResultBytesI64(value) => Ok(PublicApiValue::ResultBytesI64(value)),
        },
    }
}

fn copy_out_owned_utf8_api(
    value: Value,
    expected: &ResolvedType,
    settlement_events: &mut Vec<OwnedUtf8SettlementEvent>,
) -> Result<OwnedUtf8ApiValue, &'static str> {
    match expected {
        ResolvedType::I64 => match value {
            Value::Int(value) => Ok(OwnedUtf8ApiValue::I64(value)),
            _ => Err("owned UTF-8 API i64 result disagrees with its signature"),
        },
        ResolvedType::Bool => match value {
            Value::Bool(value) => Ok(OwnedUtf8ApiValue::Bool(value)),
            _ => Err("owned UTF-8 API bool result disagrees with its signature"),
        },
        ResolvedType::Usize => match value {
            Value::Usize(value) => Ok(OwnedUtf8ApiValue::Usize(value)),
            _ => Err("owned UTF-8 API usize result disagrees with its signature"),
        },
        ResolvedType::String => {
            let Value::String(value) = value else {
                return Err("owned UTF-8 API String result disagrees with its signature");
            };
            let output_limit = u64::try_from(crate::project::MAX_PUBLIC_API_OWNED_OUTPUT_BYTES)
                .unwrap_or(u64::MAX);
            if u64::try_from(value.len()).unwrap_or(u64::MAX) > output_limit {
                return Err("owned UTF-8 API String result exceeds the public output bound");
            }
            // Host copy-out has its own fixed public bound and is deliberately
            // outside the private runtime meter. Settle the private carrier
            // only after the host allocation has completed.
            let host_value = value.clone();
            drop(value);
            settlement_events.push(OwnedUtf8SettlementEvent::CopyOutAndSettleUtf8);
            Ok(OwnedUtf8ApiValue::Utf8(host_value))
        }
        _ => {
            let mut byte_events = Vec::with_capacity(1);
            let value = copy_out_owned_data(value, expected, &mut byte_events)?;
            for event in byte_events {
                match event {
                    OwnedDataCleanupEvent::CopyOutAndSettleBytes => {
                        settlement_events.push(OwnedUtf8SettlementEvent::CopyOutAndSettleBytes)
                    }
                }
            }
            Ok(match value {
                OwnedDataValue::Bytes(value) => OwnedUtf8ApiValue::Bytes(value),
                OwnedDataValue::OptionBytes(value) => OwnedUtf8ApiValue::OptionBytes(value),
                OwnedDataValue::ResultBytesI64(value) => OwnedUtf8ApiValue::ResultBytesI64(value),
            })
        }
    }
}

/// Interpret one selected function of one verified source file.
///
/// Read-only: source bytes must remain unchanged between the snapshot and the
/// final check or the whole command fails closed.
pub fn interpret(
    source_path: &Path,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
) -> Result<Interpretation, Vec<Diagnostic>> {
    interpret_with_profile(
        source_path,
        function_token,
        arguments,
        options,
        SourceProfile::Legacy,
    )
}

#[derive(Clone, Copy)]
enum SourceProfile {
    Legacy,
    InternalStrings,
}

impl SourceProfile {
    fn schema(self) -> &'static str {
        match self {
            Self::Legacy => SCHEMA,
            Self::InternalStrings => internal_strings::SCHEMA,
        }
    }

    fn payload_domain(self) -> &'static [u8] {
        match self {
            Self::Legacy => PAYLOAD_DIGEST_DOMAIN,
            Self::InternalStrings => internal_strings::PAYLOAD_DIGEST_DOMAIN,
        }
    }
}

fn interpret_with_profile(
    source_path: &Path,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
    profile: SourceProfile,
) -> Result<Interpretation, Vec<Diagnostic>> {
    interpret_worker(
        source_path,
        function_token,
        arguments,
        options,
        profile,
        EntryMode::Explicit,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EntryMode {
    Explicit,
    AutomaticMain,
    FailureSite,
}

fn interpret_worker(
    source_path: &Path,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
    profile: SourceProfile,
    mode: EntryMode,
) -> Result<Interpretation, Vec<Diagnostic>> {
    if matches!(profile, SourceProfile::InternalStrings) {
        InterpreterOptions::new(options.max_bytes, options.max_steps)
            .map_err(|error| vec![error])?;
    }
    let options_owned = *options;
    // Evaluation recurses per SPX call frame; a dedicated thread with a fixed
    // generous stack keeps the call-depth ceiling reachable without native
    // stack exhaustion. The thread changes nothing about the output bytes.
    let source_path = source_path.to_path_buf();
    let function_token = function_token.to_owned();
    let arguments = arguments.to_vec();
    let observed = observation::current();
    let refusal = evaluation_stack::current();
    let stack = std::thread::Builder::new()
        .name("semaprax-interpret".to_owned())
        .stack_size(evaluation_stack_bytes())
        .spawn(move || {
            observation::adopt(observed);
            evaluation_stack::adopt(refusal);
            interpret_on_current_thread(
                &source_path,
                &function_token,
                &arguments,
                &options_owned,
                profile,
                mode,
            )
        })
        .map_err(|error| {
            vec![Diagnostic::io(
                "SPX-F105",
                format!("interpreter evaluation thread failed to start: {error}"),
            )]
        })?;
    stack
        .join()
        .unwrap_or_else(|_| Err(vec![guard_error("evaluation thread panicked")]))
}

pub(crate) use evaluation_stack::{
    adopt as adopt_refusal, current as shared_refusal, declaration_site, take_depth_site,
};
pub use evaluation_stack::{call_depth_refusal, evaluation_stack_bytes};

fn interpret_on_current_thread(
    source_path: &Path,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
    profile: SourceProfile,
    mode: EntryMode,
) -> Result<Interpretation, Vec<Diagnostic>> {
    let held = HeldSource::read(source_path, profile, mode)?;
    interpret_source_on_current_thread(
        source_path,
        held.snapshot.source(),
        Some(&held),
        Utf8MaterializationBudget::UnlimitedLegacy,
        function_token,
        arguments,
        options,
        profile,
        mode,
    )
}

/// The file an evaluation read, rechecked before its result is returned.
struct HeldSource {
    canonical_path: std::path::PathBuf,
    snapshot: patch::SourceSnapshot,
}

impl HeldSource {
    fn read(
        source_path: &Path,
        profile: SourceProfile,
        mode: EntryMode,
    ) -> Result<Self, Vec<Diagnostic>> {
        let canonical_path = patch::canonical_source_path(source_path)?;
        let snapshot = read_held_snapshot(&canonical_path, profile, mode)?;
        Ok(Self {
            canonical_path,
            snapshot,
        })
    }
}

fn read_held_snapshot(
    canonical_source_path: &Path,
    profile: SourceProfile,
    mode: EntryMode,
) -> Result<patch::SourceSnapshot, Vec<Diagnostic>> {
    match profile {
        SourceProfile::Legacy if mode == EntryMode::FailureSite => {
            patch::read_source_snapshot_bounded(
                canonical_source_path,
                failure_site::MAX_SOURCE,
                "SPX-F104",
            )
        }
        SourceProfile::Legacy => patch::read_source_snapshot(canonical_source_path),
        SourceProfile::InternalStrings => patch::read_source_snapshot_bounded(
            canonical_source_path,
            internal_strings::MAX_SOURCE_BYTES,
            "SPX-F104",
        ),
    }
}

/// Evaluate `source`. With no held file the text is the caller's own, so there
/// is nothing on disk to recheck and `source_path` is only a label.
#[allow(clippy::too_many_arguments)]
fn interpret_source_on_current_thread(
    source_path: &Path,
    source: &str,
    held: Option<&HeldSource>,
    text_budget: Utf8MaterializationBudget,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
    profile: SourceProfile,
    mode: EntryMode,
) -> Result<Interpretation, Vec<Diagnostic>> {
    let program = parse(source, source_path).map_err(|error| vec![error])?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        return Err(diagnostics);
    }
    interpret_program_on_current_thread(
        &program,
        source_path,
        source,
        held,
        text_budget,
        function_token,
        arguments,
        options,
        profile,
        mode,
        EnvelopeUse::Published,
    )
}

/// Evaluate a parsed and verified `program`, whose text is `source`.
#[allow(clippy::too_many_arguments)]
fn interpret_program_on_current_thread(
    program: &Program,
    source_path: &Path,
    source: &str,
    held: Option<&HeldSource>,
    text_budget: Utf8MaterializationBudget,
    function_token: &str,
    arguments: &[String],
    options: &InterpreterOptions,
    profile: SourceProfile,
    mode: EntryMode,
    envelope_use: EnvelopeUse,
) -> Result<Interpretation, Vec<Diagnostic>> {
    let function = if mode == EntryMode::FailureSite {
        program
            .functions
            .iter()
            .find(|f| f.stable_id == function_token)
            .ok_or_else(|| {
                vec![Diagnostic::io(
                    "SPX-F102",
                    "failure-site requires a function stable ID",
                )]
            })?
    } else {
        select_function(program, function_token)?
    };
    let automatic_main = source_entry::admit_automatic(function, mode == EntryMode::AutomaticMain);
    // `interpret` also passes and returns owned text; the failure-site and
    // internal-strings reports keep their scalar boundary.
    let owned_text = mode == EntryMode::Explicit && matches!(profile, SourceProfile::Legacy);
    if let Some(reason) = admission_with_entry_policy(function, automatic_main, owned_text) {
        return Err(vec![selection_error(
            reason,
            format!("function `{}`", function.name),
        )]);
    }
    let parsed_arguments = bind_arguments(function, arguments)?;

    // The interpreter's bounded owning-closure lowering remains unchanged.
    let desugared = hir::closure::desugar_owning_closures(program);
    let resolved = hir::resolve(desugared.as_ref().unwrap_or(program))?;
    let entry = resolved
        .functions
        .iter()
        .find(|candidate| candidate.id.as_str() == function.stable_id)
        .ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!(
                    "admitted function `{}` is absent from resolved HIR",
                    function.stable_id
                ),
            )]
        })?;

    // The source boundary remains scalar/borrow-only on both entry routes.
    let mut admitted = admitted_resolved_functions_with_profile(&resolved, profile);
    source_entry::include_entry(&mut admitted, entry, automatic_main || owned_text);
    // A failure-site report names the failing function by its identity, so
    // that route keeps every reachable identity explicit.
    if mode != EntryMode::FailureSite {
        source_entry::include_automatic_callees(&mut admitted, &resolved, profile);
    }
    scan_closure(entry.id.as_str(), &admitted, &resolved)?;
    // Before the evaluation, so that nothing is left to compute after it.
    let revision = envelope_use.revision(program);
    let evaluated = function_values::evaluate_with_detail(
        entry,
        &parsed_arguments,
        &admitted,
        &resolved,
        options.max_steps,
        false,
        text_budget,
    );
    let steps_used = evaluated.steps;
    let outcome = match evaluated.outcome {
        Ok(value) => returned_outcome(&value),
        Err(flow) => match flow {
            Flow::Failure(status) => failed_outcome(&status.to_json()),
            Flow::Exhausted => capacity_outcome(OUTCOME_FUEL_EXHAUSTED),
            Flow::DepthExceeded => capacity_outcome(OUTCOME_CALL_DEPTH_EXCEEDED),
            Flow::Cancelled { .. } => {
                return Err(vec![guard_error(
                    "unexpected cancellation in legacy source evaluation",
                )]);
            }
            Flow::Utf8MaterializationLimitExceeded { .. } if held.is_none() => {
                return Err(vec![Diagnostic::io(
                    "SPX-F104",
                    "the run built more owned text than its byte budget",
                )
                .with_help("build less text, or raise the byte budget")]);
            }
            Flow::Utf8MaterializationLimitExceeded { .. } => {
                return Err(vec![guard_error(
                    "unexpected UTF-8 materialization limit in legacy source evaluation",
                )]);
            }
            Flow::Guard(detail) => return Err(vec![guard_error(detail)]),
            Flow::Residual(_) | Flow::Lexical(_) => {
                return Err(vec![guard_error(owned_try::ESCAPED_RESIDUAL_GUARD)]);
            }
        },
    };
    if mode == EntryMode::FailureSite {
        let report = failure_site::Facts {
            source,
            revision: &revision,
            function: function_token,
            arguments: &parsed_arguments,
            steps_used,
            options,
            outcome,
            failure: evaluated.failure,
        }
        .render()?;
        if let Some(held) = held {
            patch::validate_source_unchanged_bounded(
                &held.canonical_path,
                &held.snapshot,
                failure_site::MAX_SOURCE,
            )?;
        }
        return Ok(report);
    }
    let digest = source_digest(source);
    let path_text = source_path.display().to_string();
    let arguments_json = parsed_arguments
        .iter()
        .enumerate()
        .map(|(index, (name, value))| {
            let type_text = match function.params[index].ty {
                Type::String => "string",
                _ => value.type_text(),
            };
            bformat!(
                "{{\"index\":{},\"name\":{},\"type\":{},\"value\":{}}}",
                index,
                quote_json(name),
                quote_json(type_text),
                quote_json(&value.render()),
            )
        })
        .collect::<Vec<_>>();
    let exhausted = outcome.kind == OUTCOME_FUEL_EXHAUSTED;
    let render_limit = match profile {
        SourceProfile::Legacy => options.max_bytes,
        SourceProfile::InternalStrings => options.max_bytes.checked_mul(3).ok_or_else(|| {
            vec![option_error(
                "interpret render budget overflowed".to_owned(),
            )]
        })?,
    };
    let (envelope, overflowed) = with_limit(render_limit, || {
        render_with_profile(
            &RenderFacts {
                path_text: &path_text,
                revision: &revision,
                digest: &digest,
                function: entry,
                arguments_json: &arguments_json,
                max_bytes: options.max_bytes,
                max_steps: options.max_steps,
                steps_used,
                exhausted,
                outcome_json: &outcome.json,
            },
            profile,
        )
    });
    if overflowed
        || (matches!(profile, SourceProfile::InternalStrings) && envelope.len() > options.max_bytes)
    {
        return Err(vec![Diagnostic::io(
            "SPX-F104",
            "interpret output exceeds the max-bytes budget; refusing to truncate".to_owned(),
        )]);
    }
    match (profile, held) {
        (_, None) => {}
        (SourceProfile::Legacy, Some(held)) => {
            patch::validate_source_unchanged(&held.canonical_path, &held.snapshot)?
        }
        (SourceProfile::InternalStrings, Some(held)) => {
            // Preserve F104 for observable capacity growth. The subsequent
            // identity/revision recheck remains bounded and fail-closed if
            // the source changes again between these two reads.
            patch::read_source_snapshot_bounded(
                &held.canonical_path,
                internal_strings::MAX_SOURCE_BYTES,
                "SPX-F104",
            )?;
            patch::validate_source_unchanged_bounded(
                &held.canonical_path,
                &held.snapshot,
                internal_strings::MAX_SOURCE_BYTES,
            )?;
        }
    }
    Ok(Interpretation {
        returned: outcome.kind == OUTCOME_RETURNED,
        envelope,
        failure: evaluated.failure,
    })
}

fn select_function<'a>(program: &'a Program, token: &str) -> Result<&'a Function, Vec<Diagnostic>> {
    program
        .functions
        .iter()
        .find(|candidate| candidate.stable_id == token || candidate.name == token)
        .ok_or_else(|| {
            vec![Diagnostic::io(
                "SPX-F102",
                format!("selection `{token}` does not name a function in this program"),
            )]
        })
}

#[cfg(test)]
fn admission(function: &Function) -> Option<&'static str> {
    admission_with_entry_policy(function, false, false)
}

fn admission_with_entry_policy(
    function: &Function,
    automatic_main: bool,
    owned_text: bool,
) -> Option<&'static str> {
    let by_value = |ty: &Type| is_admitted_scalar(ty) || (owned_text && *ty == Type::String);
    if !function.explicit_id && !automatic_main {
        return Some(REASON_AUTOMATIC_IDENTITY);
    }
    if !function.type_parameters.is_empty() {
        return Some(REASON_GENERIC_FUNCTION);
    }
    if !function.effects.is_empty() {
        return Some(REASON_DECLARED_EFFECTS);
    }
    if function.yields.is_some() {
        return Some(REASON_DECLARES_YIELDS);
    }
    for param in &function.params {
        let admitted = (param.mode == ParamMode::Value && by_value(&param.ty))
            || (param.mode == ParamMode::Borrow && matches!(param.ty, Type::Str | Type::SliceU8));
        if !admitted && param.mode != ParamMode::Value {
            return Some(REASON_UNSUPPORTED_PARAMETER_MODE);
        }
        if !admitted {
            return Some(REASON_UNSUPPORTED_PARAMETER_TYPE);
        }
    }
    if !by_value(&function.return_type) {
        return Some(REASON_UNSUPPORTED_RESULT_TYPE);
    }
    None
}

/// The widened direct scalar boundary: exactly the primitive scalar types the
/// engine already evaluates; records, variants, and generics stay outside the
/// profile, and an owned `string` is admitted by `interpret` alone.
fn is_admitted_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::F32
            | Type::F64
            | Type::Char
            | Type::Bool
    )
}

use nested_owned::{
    admitted_owned_record_field, bind_borrowed_pattern, bind_owned_pattern,
    is_admitted_owned_byte_record, record_construction_is_admitted, record_pattern_is_admitted,
    record_update_is_admitted, take_owned_place, update_owned_record,
};

mod guarded_variants;
mod variant_admission;
use variant_admission::{
    is_admitted_copy_aggregate_variant, is_admitted_fieldless_variant,
    is_admitted_owned_byte_variant, is_admitted_owned_variant, is_option_u8,
    option_i64_match_is_admitted, option_u8_pattern_is_admitted,
};

struct ConcreteVariantCaseFields<'decl> {
    fields: &'decl [hir::ResolvedFieldDeclaration],
    substituted: Option<Vec<ResolvedType>>,
}

impl ConcreteVariantCaseFields<'_> {
    fn len(&self) -> usize {
        self.fields.len()
    }

    fn type_of(&self, id: &hir::DeclarationId) -> Option<&ResolvedType> {
        let (index, field) = self
            .fields
            .iter()
            .enumerate()
            .find(|(_, field)| field.id == *id)?;
        Some(match &self.substituted {
            Some(types) => &types[index],
            None => &field.ty,
        })
    }
}

fn concrete_variant_case_fields<'decl>(
    declarations: &'decl hir::DeclarationIndex,
    ty: &ResolvedType,
    case: &hir::DeclarationId,
) -> Option<ConcreteVariantCaseFields<'decl>> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    let declared_case = declarations
        .variant_cases(declaration)?
        .iter()
        .find(|candidate| candidate.id == *case)?;
    let fields = declared_case.fields.as_slice();
    let substituted = if fields.iter().all(|field| field.ty.is_substitution_leaf()) {
        None
    } else {
        // Preserve eager validation of all field templates in declaration
        // order, even when the caller will look up just one field.
        Some(
            fields
                .iter()
                .map(|field| hir::substitute_type(&field.ty, declaration, arguments).ok())
                .collect::<Option<Vec<_>>>()?,
        )
    };
    Some(ConcreteVariantCaseFields {
        fields,
        substituted,
    })
}

fn variant_constructor_is_admitted(
    declarations: &hir::DeclarationIndex,
    expression: &ResolvedExpr,
) -> bool {
    if !(is_admitted_owned_variant(declarations, &expression.ty)
        || variant_admission::is_admitted_copy_scalar_variant(declarations, &expression.ty))
        || !(expression.ownership == hir::OwnershipMode::Own
            || (expression.ownership == hir::OwnershipMode::Value
                && variant_admission::is_admitted_copy_scalar_variant(
                    declarations,
                    &expression.ty,
                )))
    {
        return false;
    }
    let ResolvedType::Nominal {
        declaration: concrete_variant,
        ..
    } = &expression.ty
    else {
        return false;
    };
    let ResolvedExprKind::ConstructVariant {
        variant,
        case,
        fields,
    } = &expression.kind
    else {
        return false;
    };
    if variant != concrete_variant {
        return false;
    }
    let Some(declared_fields) = concrete_variant_case_fields(declarations, &expression.ty, case)
    else {
        return false;
    };
    if fields.len() != declared_fields.len() {
        return false;
    }
    let mut seen = BTreeSet::new();
    fields.iter().all(|field| {
        let Some(declared_ty) = declared_fields.type_of(&field.field) else {
            return false;
        };
        seen.insert(field.field.clone())
            && field.value.ty == *declared_ty
            && field.value.ownership
                == if variant_admission::field_is_owned(
                    declarations,
                    &expression.ty,
                    case,
                    &field.field,
                    declared_ty,
                ) {
                    hir::OwnershipMode::Own
                } else if *declared_ty == ResolvedType::Str {
                    hir::OwnershipMode::Borrow
                } else {
                    hir::OwnershipMode::Value
                }
    })
}

fn variant_pattern_is_admitted(
    declarations: &hir::DeclarationIndex,
    mode: hir::ResolvedMatchMode,
    ty: &ResolvedType,
    arms: &[hir::ResolvedMatchArm],
) -> bool {
    let list_step = crate::list_ops::step_shape(declarations, ty);
    if !(is_admitted_owned_variant(declarations, ty)
        || variant_admission::is_admitted_copy_scalar_variant(declarations, ty)
        || list_step)
        || !(matches!(
            mode,
            hir::ResolvedMatchMode::Own | hir::ResolvedMatchMode::Borrow
        ) || (mode == hir::ResolvedMatchMode::Value
            && (variant_admission::is_admitted_copy_scalar_variant(declarations, ty) || list_step)))
        || arms.is_empty()
    {
        return false;
    }
    let ResolvedType::Nominal {
        declaration: expected_variant,
        ..
    } = ty
    else {
        return false;
    };
    let Some(declared_cases) = declarations.variant_cases(expected_variant) else {
        return false;
    };
    let mut seen_cases = BTreeSet::new();
    let mut seen_bindings = BTreeSet::new();
    let mut wildcard = false;
    for (index, arm) in arms.iter().enumerate() {
        if let Some(guard) = &arm.guard {
            if !crate::variant_guards::admitted(declarations, ty, mode, &arm.pattern, guard)
                || guard.ty != ResolvedType::Bool
            {
                return false;
            }
        }
        // A Value-mode match may end in one `_` arm covering the remaining
        // cases; it binds nothing, so no owned payload can hide behind it.
        if matches!(arm.pattern, hir::ResolvedMatchPattern::Wildcard)
            && mode == hir::ResolvedMatchMode::Value
            && (arm.guard.is_some() || index + 1 == arms.len())
        {
            wildcard = arm.guard.is_none();
            continue;
        }
        let Some(patterns) = nested_owned::arm_case_patterns(&arm.pattern) else {
            return false;
        };
        for pattern in patterns {
            let hir::ResolvedMatchPattern::Variant {
                variant,
                case,
                fields,
            } = pattern
            else {
                return false;
            };
            if variant != expected_variant
                || seen_cases.contains(case)
                || (arm.guard.is_none() && !seen_cases.insert(case.clone()))
            {
                return false;
            }
            let Some(declared_fields) = concrete_variant_case_fields(declarations, ty, case) else {
                return false;
            };
            if fields.len() != declared_fields.len() {
                return false;
            }
            let mut seen_fields = BTreeSet::new();
            for field in fields {
                let Some(declared_ty) = declared_fields.type_of(&field.field) else {
                    return false;
                };
                if !seen_fields.insert(field.field.clone())
                    || !seen_bindings.insert(field.binding.id.clone())
                    || field.binding.ty != *declared_ty
                {
                    return false;
                }
                let expected_ownership = if variant_admission::field_is_owned(
                    declarations,
                    ty,
                    case,
                    &field.field,
                    declared_ty,
                ) {
                    match mode {
                        hir::ResolvedMatchMode::Own => hir::OwnershipMode::Own,
                        hir::ResolvedMatchMode::Borrow => hir::OwnershipMode::Borrow,
                        hir::ResolvedMatchMode::Value => return false,
                    }
                } else if *declared_ty == ResolvedType::Str {
                    // A text of the node store.
                    hir::OwnershipMode::Borrow
                } else {
                    hir::OwnershipMode::Value
                };
                if field.binding.ownership != expected_ownership {
                    return false;
                }
            }
        }
    }
    wildcard
        || (seen_cases.len() == declared_cases.len()
            && declared_cases
                .iter()
                .all(|case| seen_cases.contains(&case.id)))
}

fn bind_arguments(
    function: &Function,
    arguments: &[String],
) -> Result<Vec<(String, ArgumentValue)>, Vec<Diagnostic>> {
    if arguments.len() != function.params.len() {
        return Err(vec![argument_error(format!(
            "function `{}` takes {} argument(s), {} were provided",
            function.name,
            function.params.len(),
            arguments.len()
        ))]);
    }
    let mut bound = Vec::with_capacity(arguments.len());
    for (param, text) in function.params.iter().zip(arguments) {
        let value = parse_argument(text).map_err(|error| vec![error])?;
        let type_matches = matches!(
            (&param.ty, &value),
            (Type::I64, ArgumentValue::Int(_))
                | (Type::I32, ArgumentValue::Int32(_))
                | (Type::U8, ArgumentValue::Uint8(_))
                | (Type::Usize, ArgumentValue::Usize(_))
                | (Type::Char, ArgumentValue::Char(_))
                | (Type::F32, ArgumentValue::Float32(_))
                | (Type::F64, ArgumentValue::Float64(_))
                | (Type::Bool, ArgumentValue::Bool(_))
                | (Type::Str | Type::String, ArgumentValue::BorrowedStr(_))
                | (Type::SliceU8, ArgumentValue::BorrowedSlice(_))
        );
        if !type_matches {
            return Err(vec![argument_error(format!(
                "parameter `{}` of function `{}` expects {}, but argument `{text}` is {}",
                param.name,
                function.name,
                param.ty,
                value.type_text(),
            ))]);
        }
        bound.push((param.name.clone(), value));
    }
    Ok(bound)
}

/// Decide one expression without its children. [`scan_closure`] stops at the
/// first refusal; [`admission_explanation`] asks about every reachable one.
fn admit_expression(
    expression: &ResolvedExpr,
    function: &ResolvedFunction,
    program: &hir::ResolvedProgram,
    admitted: &BTreeMap<&str, &ResolvedFunction>,
    root_types: &BTreeMap<ValueId, ResolvedType>,
) -> Result<(), Vec<Diagnostic>> {
    let declarations = &program.declarations;
    match &expression.kind {
        ResolvedExprKind::ConstructRecord { .. }
            if record_construction_is_admitted(declarations, &expression.ty) =>
        {
            Ok(())
        }
        ResolvedExprKind::ConstructRecord { .. } => {
            Err(reject_scan(expression, REASON_RECORD_CONSTRUCTION))
        }
        ResolvedExprKind::ConstructVariant { .. }
            if variant_constructor_is_admitted(declarations, expression)
                || nested_owned::bc_construct(declarations, expression) =>
        {
            Ok(())
        }
        ResolvedExprKind::ConstructVariant { .. } => {
            Err(reject_scan(expression, REASON_VARIANT_CONSTRUCTION))
        }
        ResolvedExprKind::UpdateRecord { record, fields, .. }
            if record_update_is_admitted(declarations, &expression.ty, record, fields) =>
        {
            Ok(())
        }
        ResolvedExprKind::UpdateRecord { .. } => Err(reject_scan(expression, REASON_RECORD_UPDATE)),
        ResolvedExprKind::Project { .. } => {
            if copy_projection::admitted(program, expression) {
                Ok(())
            } else {
                Err(reject_scan(expression, REASON_RECORD_PROJECTION))
            }
        }
        ResolvedExprKind::Upcast { .. }
            if copy_projection::upcast_admitted(program, expression) =>
        {
            Ok(())
        }
        ResolvedExprKind::Upcast { .. } => Err(reject_scan(expression, REASON_RECORD_PROJECTION)),
        ResolvedExprKind::Match {
            mode,
            scrutinee,
            arms,
        } => {
            // Refutable scalar decisions admit literal/or/binding patterns.
            let scalar = matches!(
                scrutinee.ty,
                ResolvedType::I64
                    | ResolvedType::I32
                    | ResolvedType::U8
                    | ResolvedType::Usize
                    | ResolvedType::Char
                    | ResolvedType::Bool
            );
            let patterns_admitted = arms
                .iter()
                .all(|arm| arm.pattern_is_literal_or_irrefutable());
            let option_u8 = (is_option_u8(&scrutinee.ty)
                && arms
                    .iter()
                    .all(|arm| option_u8_pattern_is_admitted(&arm.pattern)))
                || option_i64_match_is_admitted(scrutinee, arms);
            let owned_byte_record = is_admitted_owned_byte_record(declarations, &scrutinee.ty)
                && matches!(
                    mode,
                    hir::ResolvedMatchMode::Own | hir::ResolvedMatchMode::Borrow
                )
                && arms.len() == 1
                && arms[0].guard.is_none()
                && is_admitted_resolved_scalar(&expression.ty)
                && record_pattern_is_admitted(declarations, *mode, &scrutinee.ty, &arms[0].pattern);
            let owned_record_result = generic_owned::match_result_is_admitted(
                program, function, expression, scrutinee, arms,
            );
            // A `string` arm result is an independent value: each arm
            // builds its own, exactly as for a scalar result.
            let owned_byte_variant = (is_admitted_resolved_scalar(&expression.ty)
                    || expression.ty == ResolvedType::String
                    // Any other single owner handle, through a by-value match.
                    || (*mode == hir::ResolvedMatchMode::Value
                        && hir::collection_outcome::arm_owner_leaf(declarations, &expression.ty))
                    // Every arm exits, so no value joins.
                    || (*mode == hir::ResolvedMatchMode::Value
                        && expression.ty == ResolvedType::Never)
                    || hir::collection_outcome::match_join(declarations, expression))
                && variant_pattern_is_admitted(declarations, *mode, &scrutinee.ty, arms);
            let agg = nested_owned::bc_match(declarations, *mode, &scrutinee.ty, arms);
            if (!scalar
                && !option_u8
                && !owned_byte_record
                && !nested_owned::copy_record_scalar_match(declarations, expression)
                && !owned_byte_variant
                && !owned_record_result
                && !agg)
                || (scalar && !patterns_admitted)
                || arms.is_empty()
            {
                Err(reject_scan(expression, REASON_MATCH_EXPRESSION))
            } else {
                Ok(())
            }
        }
        ResolvedExprKind::Try { .. } | ResolvedExprKind::TryOption { .. }
            if copy_try::is_admitted(expression)
                || owned_try::scan_is_admitted(declarations, expression) =>
        {
            Ok(())
        }
        ResolvedExprKind::Try { .. } | ResolvedExprKind::TryOption { .. } => {
            Err(reject_scan(expression, REASON_TRY_EXPRESSION))
        }
        ResolvedExprKind::NativeRustImportCall(_) => {
            Err(reject_scan(expression, REASON_IMPORT_CALL))
        }
        ResolvedExprKind::Place(place)
            if !place.projections.is_empty()
                && !root_types.get(&place.root).is_some_and(|root| {
                    admitted_owned_record_field(declarations, root, place, &expression.ty)
                }) =>
        {
            Err(reject_scan(expression, REASON_PLACE_PROJECTION))
        }
        ResolvedExprKind::LiteralFormat { .. }
        | ResolvedExprKind::VecFieldRead { .. }
        | ResolvedExprKind::RowLoan { .. } => Ok(()),
        ResolvedExprKind::Call {
            callee, instance, ..
        } => {
            if callee.as_str() == crate::construction_fusion::partition::ID {
                return Err(reject_scan(expression, REASON_UNSUPPORTED_CALLEE));
            }
            let intrinsic = crate::map_ops::by_id(callee.as_str()).is_some()
                || crate::string_ops::by_id(callee.as_str()).is_some()
                || crate::str_ops::by_id(callee.as_str()).is_some()
                || crate::byte_ops::by_id(callee.as_str()).is_some()
                || crate::vec_ops::by_id(callee.as_str()).is_some()
                || crate::box_ops::by_id(callee.as_str()).is_some()
                || crate::iterator_ops::by_id(callee.as_str()).is_some()
                || crate::list_ops::by_id(callee.as_str()).is_some()
                || crate::host_io_ops::by_id(callee.as_str()).is_some();
            let execution = instance
                .as_ref()
                .map_or_else(|| callee.as_str(), hir::FunctionInstanceId::as_str);
            if !intrinsic && !admitted.contains_key(execution) {
                if instance.is_some() {
                    return Err(reject_scan(expression, REASON_GENERIC_CALL));
                }
                return Err(reject_callee(expression, callee, program));
            }
            Ok(())
        }
        ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } => {
            for statement in statements {
                if matches!(statement, ResolvedStatement::Unsafe { .. }) {
                    return Err(reject_scan(expression, REASON_UNSAFE_BOUNDARY));
                }
            }
            Ok(())
        }
        ResolvedExprKind::Binary { op, .. } => {
            let unsupported = matches!(
                (*op, &expression.ty),
                (BinaryOp::Rem, ResolvedType::F32)
                    | (BinaryOp::Rem, ResolvedType::F64)
                    | (BinaryOp::Add, ResolvedType::Char)
                    | (BinaryOp::Sub, ResolvedType::Char)
                    | (BinaryOp::Mul, ResolvedType::Char)
                    | (BinaryOp::Div, ResolvedType::Char)
                    | (BinaryOp::Rem, ResolvedType::Char)
            );
            if unsupported {
                return Err(reject_scan(expression, REASON_UNSUPPORTED_SCALAR_OPERATION));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_closure(
    entry_id: &str,
    admitted: &BTreeMap<&str, &ResolvedFunction>,
    program: &hir::ResolvedProgram,
) -> Result<BTreeSet<String>, Vec<Diagnostic>> {
    fn scan<'a>(
        expression: &ResolvedExpr,
        function: &ResolvedFunction,
        program: &'a hir::ResolvedProgram,
        admitted: &BTreeMap<&'a str, &'a ResolvedFunction>,
        root_types: &BTreeMap<ValueId, ResolvedType>,
        visited: &mut BTreeSet<&'a str>,
        queue: &mut Vec<&'a str>,
    ) -> Result<(), Vec<Diagnostic>> {
        admit_expression(expression, function, program, admitted, root_types)?;
        if matches!(expression.kind, ResolvedExprKind::Closure { .. }) {
            let body =
                hir::closure::closure_function(program, expression).map_err(|error| vec![error])?;
            let roots = resolved_function_value_types(&body);
            scan(&body.body, &body, program, admitted, &roots, visited, queue)?;
        }
        for child in child_expressions(expression) {
            scan(
                child, function, program, admitted, root_types, visited, queue,
            )?;
        }
        function_values::scan_targets(expression, program, admitted, visited, queue)?;
        if let ResolvedExprKind::Call {
            callee, instance, ..
        } = &expression.kind
        {
            // The monotone set makes recursive call cycles terminate.
            let execution = instance
                .as_ref()
                .map_or_else(|| callee.as_str(), hir::FunctionInstanceId::as_str);
            if let Some((id, _)) = admitted.get_key_value(execution) {
                if visited.insert(*id) {
                    queue.push(*id);
                }
            }
        }
        Ok(())
    }

    let mut visited = BTreeSet::new();
    visited.insert(entry_id);
    let mut frontier: Vec<&str> = vec![entry_id];
    while let Some(id) = frontier.pop() {
        let Some(function) = admitted.get(id) else {
            continue;
        };
        let root_types = resolved_function_value_types(function);
        let mut queue: Vec<&str> = Vec::new();
        for clause in function.requires.iter().chain(&function.ensures) {
            scan(
                clause,
                function,
                program,
                admitted,
                &root_types,
                &mut visited,
                &mut queue,
            )?;
        }
        scan(
            &function.body,
            function,
            program,
            admitted,
            &root_types,
            &mut visited,
            &mut queue,
        )?;
        frontier.extend(queue);
    }
    Ok(visited.iter().map(|id| (*id).to_owned()).collect())
}

fn resolved_function_value_types(function: &ResolvedFunction) -> BTreeMap<ValueId, ResolvedType> {
    fn add_pattern(
        pattern: &hir::ResolvedMatchPattern,
        values: &mut BTreeMap<ValueId, ResolvedType>,
    ) {
        match pattern {
            hir::ResolvedMatchPattern::Variant { fields, .. } => {
                for field in fields {
                    values.insert(field.binding.id.clone(), field.binding.ty.clone());
                }
            }
            hir::ResolvedMatchPattern::Binding(binding) => {
                values.insert(binding.id.clone(), binding.ty.clone());
            }
            hir::ResolvedMatchPattern::Record { fields, .. } => {
                let mut pending = fields
                    .iter()
                    .map(|field| &field.pattern)
                    .collect::<Vec<_>>();
                while let Some(pattern) = pending.pop() {
                    match pattern {
                        hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                            values.insert(binding.id.clone(), binding.ty.clone());
                        }
                        hir::ResolvedRecordMatchFieldPattern::Record { fields, .. } => {
                            pending.extend(fields.iter().map(|field| &field.pattern));
                        }
                        hir::ResolvedRecordMatchFieldPattern::Wildcard => {}
                    }
                }
            }
            hir::ResolvedMatchPattern::Wildcard
            | hir::ResolvedMatchPattern::Literal(_)
            | hir::ResolvedMatchPattern::Or(_) => {}
        }
    }

    let mut values = function
        .params
        .iter()
        .map(|parameter| (parameter.id.clone(), parameter.ty.clone()))
        .collect::<BTreeMap<_, _>>();
    values.insert(function.result_id.clone(), function.return_type.clone());
    let mut pending = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect::<Vec<_>>();
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::Block { statements, .. }
            | ResolvedExprKind::VecConstructor { statements, .. } => {
                for statement in statements {
                    if let ResolvedStatement::Let { binding, .. }
                    | ResolvedStatement::Assign { binding, .. } = statement
                    {
                        values.insert(binding.id.clone(), binding.ty.clone());
                    }
                }
            }
            ResolvedExprKind::Match { arms, .. } => {
                for arm in arms {
                    add_pattern(&arm.pattern, &mut values);
                }
            }
            _ => {}
        }
        push_child_expressions(expression, &mut pending);
    }
    values
}

fn admitted_resolved_functions(
    program: &hir::ResolvedProgram,
) -> BTreeMap<&str, &ResolvedFunction> {
    admitted_resolved_functions_with_profile(program, SourceProfile::Legacy)
}

fn admitted_resolved_functions_with_profile(
    program: &hir::ResolvedProgram,
    profile: SourceProfile,
) -> BTreeMap<&str, &ResolvedFunction> {
    let mut admitted = program
        .functions
        .iter()
        .filter(|function| {
            program
                .declarations
                .declaration(&function.id)
                .is_some_and(|declaration| {
                    declaration.identity_origin == hir::IdentityOrigin::Explicit
                        || hir::record_invariants::is_synthesized(&declaration.name)
                })
        })
        .filter(|function| profile_signature_is_admitted(function, program, profile))
        .map(|function| (function.id.as_str(), function))
        .collect::<BTreeMap<_, _>>();
    admitted.extend(admitted_instances(program));
    admitted
}

/// Pure instances admitted across profiles. A source command separately
/// admits output helpers after checking its authority.
fn admitted_instances(
    program: &hir::ResolvedProgram,
) -> impl Iterator<Item = (&str, &ResolvedFunction)> {
    let admitted = move |instance: &&hir::ResolvedFunctionInstance| {
        instance.function.effects.is_empty()
            && (owned_vec::instance_is_admitted(program, instance)
                || owned_box::instance_is_admitted(program, instance)
                || internal_strings::signature_is_admitted(
                    &instance.function,
                    &program.declarations,
                ))
    };
    let instances = program.function_instances.iter().filter(admitted);
    instances.map(|instance| (instance.id.as_str(), &instance.function))
}

fn profile_signature_is_admitted(
    function: &ResolvedFunction,
    program: &hir::ResolvedProgram,
    profile: SourceProfile,
) -> bool {
    match profile {
        SourceProfile::Legacy => {
            (resolved_signature_is_admitted(function, &program.declarations)
                // Shared data admission also serves additive host profiles;
                // direct String signatures require the explicit source profile.
                && function.return_type != ResolvedType::String
                && function
                    .params
                    .iter()
                    .all(|parameter| parameter.ty != ResolvedType::String))
                || internal_strings::record_string_result_is_admitted(
                    function,
                    &program.declarations,
                )
        }
        SourceProfile::InternalStrings => {
            function.effects.is_empty()
                && internal_strings::signature_is_admitted(function, &program.declarations)
        }
    }
}

pub(crate) fn evaluate_resolved_stdout_transcript(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    max_steps: usize,
) -> Result<(ResolvedEvaluation, Vec<u8>), Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "hosted evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if program.entrypoint.as_str() != entry_id
        || !program
            .permits
            .iter()
            .any(|effect| effect == crate::host_io_ops::STDOUT_WRITE_EFFECT)
    {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            "hosted stdout evaluation requires the exact entry point and module permit".to_owned(),
        )]);
    }
    let admitted = program
        .functions
        .iter()
        .filter(|function| source_entry::identity_is_admitted(program, function, entry_id))
        .filter(|function| {
            resolved_data_signature_is_admitted(function, &program.declarations)
                && function
                    .effects
                    .iter()
                    .all(|effect| effect == crate::host_io_ops::STDOUT_WRITE_EFFECT)
        })
        .map(|function| (function.id.as_str(), function))
        .chain(admitted_instances(program))
        .collect::<BTreeMap<_, _>>();
    let entry = admitted.get(entry_id).copied().ok_or_else(|| {
        vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("hosted entry `{entry_id}` is outside the stdout transcript profile"),
        )]
    })?;
    if !entry.params.is_empty() || entry.return_type != ResolvedType::I64 {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!("hosted entry `{entry_id}` must have type `fn main() -> i64`"),
        )]);
    }
    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    scan_closure(entry_id, &admitted, program)?;
    let evaluated = function_values::evaluate_with_detail(
        entry,
        &[],
        &admitted,
        program,
        max_steps,
        true,
        Utf8MaterializationBudget::UnlimitedLegacy,
    );
    let mut transcript = evaluated.transcript;
    let outcome = match evaluated.outcome {
        Ok(Value::Int(value)) => ResolvedEvaluationOutcome::ReturnedI64(value),
        Ok(_) => ResolvedEvaluationOutcome::GuardError(
            "hosted zero-argument i64 entry returned a non-i64 value".to_owned(),
        ),
        Err(Flow::Failure(status)) => ResolvedEvaluationOutcome::LanguageFailure(status),
        Err(Flow::Exhausted) => ResolvedEvaluationOutcome::FuelExhausted,
        Err(Flow::DepthExceeded) => ResolvedEvaluationOutcome::CallDepthExceeded,
        Err(Flow::Cancelled { .. }) => ResolvedEvaluationOutcome::GuardError(
            "unexpected cancellation in legacy hosted evaluation".to_owned(),
        ),
        Err(Flow::Utf8MaterializationLimitExceeded { .. }) => {
            ResolvedEvaluationOutcome::GuardError(
                "unexpected UTF-8 materialization limit in legacy hosted evaluation".to_owned(),
            )
        }
        Err(Flow::Guard(detail)) => ResolvedEvaluationOutcome::GuardError(detail.to_owned()),
        Err(Flow::Residual(_) | Flow::Lexical(_)) => {
            ResolvedEvaluationOutcome::GuardError(owned_try::ESCAPED_RESIDUAL_GUARD.to_owned())
        }
    };
    if !matches!(outcome, ResolvedEvaluationOutcome::ReturnedI64(_)) {
        transcript.clear();
    }
    Ok((
        ResolvedEvaluation {
            outcome,
            steps_used: evaluated.steps,
            max_steps,
            failure: evaluated.failure,
            decision: None,
        },
        transcript,
    ))
}

/// Evaluate one selected zero-argument bool command against an immutable,
/// invocation-owned argv/stdin snapshot. Both output channels are published
/// only for a returned bool (including `false`); every other outcome discards
/// both transcripts.
pub(crate) fn evaluate_resolved_language_command(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
) -> Result<(CommandEvaluation, Vec<u8>, Vec<u8>), Vec<Diagnostic>> {
    let (evaluation, stdout, stderr, _) = evaluate_language_command_inner(
        program,
        entry_id,
        arguments,
        stdin,
        max_steps,
        None,
        HostedExtras::default(),
    )?;
    Ok((evaluation, stdout, stderr))
}

pub(crate) fn evaluate_resolved_language_command_budgeted(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
    budget: hosted_budget::HostedCommandBudget,
    extras: HostedExtras<'_>,
) -> Result<
    (
        CommandEvaluation,
        Vec<u8>,
        Vec<u8>,
        hosted_budget::HostedBudgetObservation,
    ),
    Vec<Diagnostic>,
> {
    let (evaluation, stdout, stderr, report) = evaluate_language_command_inner(
        program,
        entry_id,
        arguments,
        stdin,
        max_steps,
        Some(budget),
        extras,
    )?;
    Ok((
        evaluation,
        stdout,
        stderr,
        report.expect("budgeted command has a meter"),
    ))
}

fn evaluate_language_command_inner(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
    budget: Option<hosted_budget::HostedCommandBudget>,
    extras: HostedExtras<'_>,
) -> Result<
    (
        CommandEvaluation,
        Vec<u8>,
        Vec<u8>,
        Option<hosted_budget::HostedBudgetObservation>,
    ),
    Vec<Diagnostic>,
> {
    let prepared = prepare_hosted_command(
        program,
        entry_id,
        arguments,
        stdin,
        max_steps,
        budget.as_ref(),
        extras.file_effects,
        extras.clock_ms,
    )?;
    execute_prepared_hosted_command(
        program, &prepared, arguments, stdin, max_steps, budget, extras,
    )
}

/// What one budgeted run may reach beside its immutable input snapshot.
#[derive(Default)]
pub(crate) struct HostedExtras<'a> {
    pub(crate) files: Option<&'a mut dyn crate::filesystem_provider::FileProvider>,
    /// The file effects that the module may permit (`module_effects`).
    pub(crate) file_effects: &'static [&'static str],
    pub(crate) journal: Option<command_journal::CommandJournal>,
    pub(crate) clock_ms: Option<i64>,
}

struct PreparedHostedCommand<'a> {
    clock_ms: Option<i64>,
    admitted: BTreeMap<&'a str, &'a ResolvedFunction>,
    entry: &'a ResolvedFunction,
}

fn validate_hosted_input(
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
) -> Result<(), Vec<Diagnostic>> {
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "hosted command max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if arguments.len() > crate::command_io_ops::MAX_ARGUMENTS as usize {
        return Err(vec![argument_error(format!(
            "hosted command accepts at most {} arguments",
            crate::command_io_ops::MAX_ARGUMENTS
        ))]);
    }
    let mut input_bytes = stdin.len();
    for argument in arguments {
        if argument.as_bytes().contains(&0) {
            return Err(vec![argument_error(
                "hosted command arguments must not contain NUL bytes".to_owned(),
            )]);
        }
        input_bytes = input_bytes.checked_add(argument.len()).ok_or_else(|| {
            vec![argument_error(
                "hosted command input length overflowed".to_owned(),
            )]
        })?;
    }
    if input_bytes > crate::command_io_ops::MAX_INPUT_BYTES as usize {
        return Err(vec![argument_error(format!(
            "hosted command argv plus stdin exceeds {} bytes",
            crate::command_io_ops::MAX_INPUT_BYTES
        ))]);
    }

    Ok(())
}

fn prepare_hosted_command<'a>(
    program: &'a hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
    budget: Option<&hosted_budget::HostedCommandBudget>,
    file_effects: &[&str],
    clock_ms: Option<i64>,
) -> Result<PreparedHostedCommand<'a>, Vec<Diagnostic>> {
    if budget
        .as_ref()
        .is_some_and(|budget| !hosted_budget::Meter::validate(budget))
    {
        return Err(vec![option_error(
            "invalid hosted command budget".to_owned(),
        )]);
    }
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    validate_hosted_input(arguments, stdin, max_steps)?;

    // Canonical permit order. File effects need a caller that grants them, and
    // `clock.read` one that supplies a time. Provider-mode markers grant nothing.
    let base = filesystem::provider_mode::prepared_base(&program.permits, clock_ms)?;
    let clock_ms =
        crate::clock_ops::admit(&base, clock_ms).map_err(|message| vec![option_error(message)])?;
    let command_permits = crate::clock_ops::without_clock(&base);
    let command_effects = [
        crate::command_io_ops::ARGS_READ_EFFECT,
        crate::command_io_ops::STDERR_WRITE_EFFECT,
        crate::command_io_ops::STDIN_READ_EFFECT,
        crate::host_io_ops::STDOUT_WRITE_EFFECT,
    ];
    let required_effects = &command_effects[..];
    if budget.is_some() {
        // A budget meters every operation, so a module may permit only the
        // effects it uses.
        let other: Vec<&str> = command_permits
            .iter()
            .map(String::as_str)
            .filter(|permit| !required_effects.contains(permit) && !file_effects.contains(permit))
            .collect();
        if !other.is_empty() {
            return Err(vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!(
                    "a hosted command under a budget does not admit the module's permit of {}",
                    other.join(", ")
                ),
            )
            .with_help(
                "under `run --policy`, `fs.read` needs its `--caps` grant and a `files` \
                 allowlist (or an `fs.stat` or `fs.list` grant with its scope), `fs.write` needs \
                 its grant and a `write` scope, and only the four command permits and \
                 `clock.read` are admitted beside them; remove every other permit",
            )]);
        }
    } else if command_permits != required_effects {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            "hosted command requires exactly the Language Command I/O v1 permits".to_owned(),
        )]);
    }
    let admitted = program
        .functions
        .iter()
        .filter(|function| {
            program
                .declarations
                .declaration(&function.id)
                .is_some_and(|declaration| {
                    declaration.identity_origin == hir::IdentityOrigin::Explicit
                })
        })
        .filter(|function| {
            resolved_data_signature_is_admitted(function, &program.declarations)
                && function
                    .effects
                    .iter()
                    .all(|effect| program.permits.contains(effect))
        })
        .map(|function| (function.id.as_str(), function))
        .chain(admitted_instances(program))
        .collect::<BTreeMap<_, _>>();
    let entry = admitted.get(entry_id).copied().ok_or_else(|| {
        vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("hosted command entry `{entry_id}` is outside the command profile"),
        )]
    })?;
    if !entry.params.is_empty() || entry.return_type != ResolvedType::Bool {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!("hosted command entry `{entry_id}` must have type `fn () -> bool`"),
        )]);
    }
    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    scan_closure(entry_id, &admitted, program)?;
    if let Some(message) =
        budget.and_then(|budget| hosted_budget::unknown_scope(program, budget, &admitted))
    {
        return Err(vec![option_error(message)]);
    }

    Ok(PreparedHostedCommand {
        clock_ms,
        admitted,
        entry,
    })
}

fn execute_prepared_hosted_command(
    program: &hir::ResolvedProgram,
    prepared: &PreparedHostedCommand<'_>,
    arguments: &[String],
    stdin: &[u8],
    max_steps: usize,
    budget: Option<hosted_budget::HostedCommandBudget>,
    extras: HostedExtras<'_>,
) -> Result<
    (
        CommandEvaluation,
        Vec<u8>,
        Vec<u8>,
        Option<hosted_budget::HostedBudgetObservation>,
    ),
    Vec<Diagnostic>,
> {
    filesystem::provider_mode::hosted_files(&program.permits, extras.files.as_deref())?;
    let command_input = CommandInputState {
        arguments: arguments
            .iter()
            .map(|value| Arc::<[u8]>::from(value.as_bytes()))
            .collect(),
        stdin: Arc::from(stdin),
        stdin_consumed: false,
        clock_ms: prepared.clock_ms,
        random: None,
        network: None,
        // A closure for the trait-object lifetime, as in `source_command`.
        #[allow(clippy::redundant_closure)]
        filesystem: extras
            .files
            .map(|provider| filesystem::FileState::new(provider)),
        environment: None,
        process: None,
        hosted_budget: budget.map(|spec| hosted_budget::Meter::new(spec, extras.journal)),
        single_file: false,
        output: None,
    };
    let mut evaluator = Evaluator {
        admitted: FunctionLookup::Borrowed(&prepared.admitted),
        closure_functions: closures::checked_functions(program).map_err(|error| vec![error])?,
        declarations: &program.declarations,
        steps: 0,
        budget: max_steps,
        next_byte_allocation: 0,
        allocated_byte_payload: 0,
        partition: None,
        fused: Default::default(),
        box_live_allocations: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        utf8_materialization_budget: Utf8MaterializationBudget::UnlimitedLegacy,
        stdout_transcript: Some(Vec::new()),
        stderr_transcript: Some(Vec::new()),
        command_input: Some(command_input),
        cancellation: PreparedCancellation::Never,
        trace_limit: 0,
        trace_events: Vec::new(),
        dropped_trace_events: 0,
        current_function: None,
        trace_identities: BTreeMap::new(),
        trace_phase: ResolvedTracePhase::Body,
        failure_detail: None,
        resumption: resumable::Resumption::Refused,
        semantic: Default::default(),
        in_contract: false,
        self_tail: Default::default(),
        string_appends: Default::default(),
        map_updates: Default::default(),
        nodes: Default::default(),
        frame_facts: Default::default(),
        checked_allocation: None,
        observer: observation::recorder(),
    };
    let mut evaluated = evaluator.call_frame(prepared.entry, Vec::new(), 0);
    if let Some(files) = evaluator
        .command_input
        .as_mut()
        .and_then(|input| input.filesystem.take())
    {
        files.settle();
    }
    let budget_report = evaluator
        .command_input
        .as_mut()
        .and_then(|input| input.hosted_budget.take())
        .map(|meter| meter.finish(evaluated.is_ok()));
    if evaluated.is_ok()
        && budget_report
            .as_ref()
            .is_some_and(|report| report.failure.is_some())
    {
        evaluated = Err(Flow::Guard("hosted command budget exhausted"));
    }
    let outcome = match evaluated {
        Ok(Value::Bool(value)) => CommandEvaluationOutcome::ReturnedBool(value),
        Ok(_) => CommandEvaluationOutcome::GuardError(
            "hosted zero-argument bool command returned a non-bool value".to_owned(),
        ),
        Err(Flow::Failure(status)) => CommandEvaluationOutcome::LanguageFailure(status),
        Err(Flow::Exhausted) => CommandEvaluationOutcome::FuelExhausted,
        Err(Flow::DepthExceeded) => CommandEvaluationOutcome::CallDepthExceeded,
        Err(Flow::Cancelled { .. }) => CommandEvaluationOutcome::GuardError(
            "unexpected cancellation in legacy hosted command evaluation".to_owned(),
        ),
        Err(Flow::Utf8MaterializationLimitExceeded { .. }) => CommandEvaluationOutcome::GuardError(
            "unexpected UTF-8 materialization limit in hosted command evaluation".to_owned(),
        ),
        Err(Flow::Guard(detail)) => CommandEvaluationOutcome::GuardError(detail.to_owned()),
        Err(Flow::Residual(_) | Flow::Lexical(_)) => {
            CommandEvaluationOutcome::GuardError(owned_try::ESCAPED_RESIDUAL_GUARD.to_owned())
        }
    };
    let mut stdout = evaluator.stdout_transcript.take().unwrap_or_default();
    let mut stderr = evaluator.stderr_transcript.take().unwrap_or_default();
    if !matches!(outcome, CommandEvaluationOutcome::ReturnedBool(_)) {
        stdout = Vec::new();
        stderr = Vec::new();
    }
    Ok((
        CommandEvaluation {
            outcome,
            steps_used: evaluator.steps,
            max_steps,
        },
        stdout,
        stderr,
        budget_report,
    ))
}

fn reject_scan(expression: &ResolvedExpr, reason: &'static str) -> Vec<Diagnostic> {
    vec![selection_error(
        reason,
        format!("expression `{}`", expression.id),
    )]
}

#[derive(Debug, PartialEq)]
enum Value {
    Int(i64),
    Uint32(u32),
    Int32(i32),
    Uint8(u8),
    Usize(u64),
    Char(u32),
    Float32(f32),
    Float64(f64),
    Bool(bool),
    Function(hir::DeclarationId),
    Closure(Arc<closures::ClosureValue>),
    OnceClosure(Box<closures::ClosureValue>),
    ArrayU8(Arc<[u8]>),
    Bytes(OwnedBytesValue),
    Vec(Arc<owned_vec::OwnedVecValue>),
    PartitionVec(byte_partition::flat::PartitionVec),
    PartitionIter(byte_partition::flat::PartitionIterator),
    Iter(Arc<iterator::IteratorValue>),
    List(crate::immutable_list::ImmutableList),
    Box(Arc<owned_box::OwnedBoxValue>),
    /// String Collections v1: one uniquely owned `Map<string, i64>`.
    Map(Arc<string_operations::StringMapValue>),
    Collection(Arc<map_collections::MapValue>),
    String(String),
    CheckedString(checked_allocation::OwnedUtf8),
    BorrowedStr(BorrowedStrValue),
    /// Shared, because it is more than twice as large as any other value: every
    /// element of a vector and every field of a row would take its room.
    BorrowedSlice(Arc<BorrowedSliceValue>),
    /// A `byte_get` or `str_byte_at` result under the `match` that reads it.
    /// Every other place holds the ordinary `Variant` carrier.
    OptionU8(Option<u8>),
    /// The `string_to_i64` result, likewise.
    OptionI64(Option<i64>),
    /// Private, monomorphic flat-record carrier. Field lookup is exclusively
    /// by authenticated declaration identity; source display names never
    /// participate in runtime selection.
    Record(Arc<OwnedRecordValue>),
    /// Exact authenticated non-Copy variant carrier. The concrete nominal
    /// instance, active case, and payload fields are all stable-ID keyed so a
    /// display-name collision or wrong generic substitution cannot select or
    /// transfer an owned payload.
    Variant(Arc<OwnedVariantValue>),
    /// Runtime tombstone for a verifier-authenticated move from an owned
    /// storage slot. Reaching it again is an impossible post-verify state.
    Moved,
}

#[derive(Clone, Debug, PartialEq)]
struct BorrowedStrValue {
    invocation_root: BorrowedRoot,
    bytes: Utf8Backing,
}

#[derive(Debug, PartialEq)]
struct OwnedRecordValue {
    record: hir::DeclarationId,
    fields: FieldMap,
}

#[derive(Debug, PartialEq)]
struct OwnedVariantValue {
    ty: ResolvedType,
    variant: hir::DeclarationId,
    case: hir::DeclarationId,
    fields: FieldMap,
}

fn borrowed_text(value: &Value) -> Option<&str> {
    match value {
        Value::BorrowedStr(value) => std::str::from_utf8(value.bytes.as_ref()).ok(),
        _ => None,
    }
}

#[derive(Debug)]
enum Flow {
    Lexical(lexical_control::ExitFlow),
    Failure(NormalizedStatus),
    /// Function-local early return synthesized by an authenticated Copy or
    /// owned postfix `?`. `call_frame_inner` catches it before postconditions.
    Residual(Value),
    Exhausted,
    DepthExceeded,
    Cancelled {
        before_step: usize,
    },
    Utf8MaterializationLimitExceeded {
        attempted_materializations: u64,
        attempted_bytes: u64,
    },
    Guard(&'static str),
}

#[derive(Clone, Copy)]
enum Utf8MaterializationBudget {
    UnlimitedLegacy,
    Fixed {
        used_materializations: u64,
        used_bytes: u64,
    },
    /// Bytes of owned text one caller-supplied source may still build.
    Bytes(u64),
}

impl Utf8MaterializationBudget {
    fn fixed() -> Self {
        Self::Fixed {
            used_materializations: 0,
            used_bytes: 0,
        }
    }

    fn usage(self) -> (u64, u64) {
        match self {
            Self::UnlimitedLegacy | Self::Bytes(_) => (0, 0),
            Self::Fixed {
                used_materializations,
                used_bytes,
            } => (used_materializations, used_bytes),
        }
    }

    fn charge(&mut self, byte_len: usize) -> Result<(), Flow> {
        if let Self::Bytes(remaining) = self {
            let attempted_bytes = u64::try_from(byte_len).unwrap_or(u64::MAX);
            *remaining = remaining.checked_sub(attempted_bytes).ok_or(
                Flow::Utf8MaterializationLimitExceeded {
                    attempted_materializations: 1,
                    attempted_bytes,
                },
            )?;
            return Ok(());
        }
        let Self::Fixed {
            used_materializations,
            used_bytes,
        } = self
        else {
            return Ok(());
        };
        let attempted_materializations = used_materializations.saturating_add(1);
        let byte_len = u64::try_from(byte_len).unwrap_or(u64::MAX);
        let attempted_bytes = used_bytes.saturating_add(byte_len);
        if attempted_materializations > MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS
            || attempted_bytes > MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES
        {
            return Err(Flow::Utf8MaterializationLimitExceeded {
                attempted_materializations,
                attempted_bytes,
            });
        }
        *used_materializations = attempted_materializations;
        *used_bytes = attempted_bytes;
        Ok(())
    }
}

struct OutcomeJson {
    kind: &'static str,
    json: String,
}

/// The type and canonical rendering of a scalar result.
fn rendered_scalar(value: &Value) -> Option<(&'static str, String)> {
    Some(match value {
        Value::Int(value) => ("i64", value.to_string()),
        // Suffixed widths always render with their explicit suffix so each
        // canonical rendering replays uniquely against the closed grammars.
        Value::Uint32(value) => ("u32", format!("{value}u32")),
        Value::Int32(value) => ("i32", format!("{value}i32")),
        Value::Uint8(value) => ("u8", format!("{value}u8")),
        Value::Usize(value) => ("usize", format!("{value}usize")),
        Value::Char(value) => ("char", crate::format::canonical_char(*value)),
        // Floats render as their exact big-endian IEEE-754 bit pattern so the
        // envelope distinguishes `-0.0`, infinities, and NaN payloads without
        // relying on any platform's decimal formatting.
        Value::Float32(value) => ("f32", format!("{:08x}", value.to_bits())),
        Value::Float64(value) => ("f64", format!("{:016x}", value.to_bits())),
        Value::Bool(value) => ("bool", value.to_string()),
        _ => return None,
    })
}

fn returned_outcome(value: &Value) -> OutcomeJson {
    let (type_text, rendered) = match value {
        Value::String(text) => (
            "string",
            serde_json::to_string(text).expect("Rust strings always serialize as JSON"),
        ),
        _ => rendered_scalar(value).unwrap_or_else(|| {
            unreachable!("admitted boundary types keep results on scalars, found {value:?}")
        }),
    };
    OutcomeJson {
        kind: OUTCOME_RETURNED,
        json: bformat!(
            "{{\"kind\":\"{}\",\"type\":{},\"value\":{}}}",
            OUTCOME_RETURNED,
            quote_json(type_text),
            quote_json(&rendered),
        ),
    }
}

fn failed_outcome(status_json: &str) -> OutcomeJson {
    OutcomeJson {
        kind: OUTCOME_FAILED,
        json: bformat!(
            "{{\"kind\":\"{}\",\"status\":{}}}",
            OUTCOME_FAILED,
            status_json
        ),
    }
}

fn capacity_outcome(kind: &'static str) -> OutcomeJson {
    OutcomeJson {
        kind,
        json: bformat!("{{\"kind\":\"{kind}\"}}"),
    }
}

fn normalize_command_input(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        crate::command_io_ops::STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned command input status table is valid")
}

fn normalize_command_output(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        crate::command_io_ops::OUTPUT_STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned command output status table is valid")
}

fn normalize_byte_range(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        crate::byte_ops::RANGE_STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned byte range status table is valid")
}

/// One call frame with constant-time binding lookup.
///
/// Resolved value identities are unique within a live frame. Blocks truncate
/// their suffix in structural order, so a retained binding keeps its position.
struct Environment {
    // Innermost failing operation of this frame, before parent expressions unwind.
    failed_operation: Option<hir::ExpressionId>,
    byte_cleanup_owner: Option<hir::DeclarationId>,
    self_tail: call_frame::SelfTailSites,
    slot_function: Option<usize>,
    slot_views: bool,
    control: Option<Box<lexical_control::FrameControl>>,
    bindings: Vec<(ValueId, Value)>,
    slots: binding_slots::BindingSlots,
}

impl From<Vec<(ValueId, Value)>> for Environment {
    fn from(bindings: Vec<(ValueId, Value)>) -> Self {
        let slots = binding_slots::BindingSlots::new(&bindings);
        Self {
            failed_operation: None,
            byte_cleanup_owner: None,
            self_tail: None,
            slot_function: None,
            slot_views: false,
            control: None,
            bindings,
            slots,
        }
    }
}

impl Environment {
    fn len(&self) -> usize {
        self.bindings.len()
    }

    fn push(&mut self, binding: (ValueId, Value)) {
        debug_assert!(
            self.position(&binding.0).is_none(),
            "resolved frame identities are unique"
        );
        self.bindings.push(binding);
        self.slots.bound(&self.bindings);
    }

    fn extend(&mut self, bindings: impl IntoIterator<Item = (ValueId, Value)>) {
        for binding in bindings {
            self.push(binding);
        }
    }

    fn pop(&mut self) -> Option<(ValueId, Value)> {
        self.bindings.pop()
    }

    fn truncate(&mut self, length: usize) {
        while self.bindings.len() > length {
            let _ = self.pop();
        }
    }

    fn position(&self, id: &ValueId) -> Option<usize> {
        self.slots.find(&self.bindings, id)
    }

    fn get(&self, id: &ValueId) -> Option<&Value> {
        self.binding(id).map(|(_, value)| value)
    }

    fn binding(&self, id: &ValueId) -> Option<&(ValueId, Value)> {
        self.bindings.get(self.position(id)?)
    }

    fn get_mut(&mut self, id: &ValueId) -> Option<&mut Value> {
        let index = self.position(id)?;
        self.bindings.get_mut(index).map(|(_, value)| value)
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = &(ValueId, Value)> {
        self.bindings.iter()
    }

    fn iter_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut (ValueId, Value)> {
        self.bindings.iter_mut()
    }
}

enum FunctionLookup<'a> {
    Checked(&'a hir::ResolvedProgram),
    Borrowed(&'a BTreeMap<&'a str, &'a ResolvedFunction>),
    Prepared {
        functions: &'a [ResolvedFunction],
        function_instances: &'a [hir::ResolvedFunctionInstance],
        indices: &'a BTreeMap<String, prepared::PreparedFunctionIndex>,
    },
}

impl<'a> FunctionLookup<'a> {
    fn get(&self, id: &str) -> Option<&'a ResolvedFunction> {
        match self {
            Self::Borrowed(functions) => functions.get(id).copied(),
            Self::Checked(program) => program
                .functions
                .iter()
                .find(|function| function.id.as_str() == id),
            Self::Prepared {
                functions,
                function_instances,
                indices,
            } => match indices.get(id)? {
                prepared::PreparedFunctionIndex::Function(index) => functions.get(*index),
                prepared::PreparedFunctionIndex::FunctionInstance(index) => function_instances
                    .get(*index)
                    .map(|instance| &instance.function),
            },
        }
    }
}

struct Evaluator<'a> {
    admitted: FunctionLookup<'a>,
    closure_functions: closures::CheckedFunctions,
    declarations: &'a hir::DeclarationIndex,
    steps: usize,
    budget: usize,
    next_byte_allocation: u32,
    allocated_byte_payload: u64,
    partition: Option<byte_partition::invocation::Invocation<'a>>,
    fused: construction_fusion::Registry<'a>,
    box_live_allocations: Arc<std::sync::atomic::AtomicUsize>,
    utf8_materialization_budget: Utf8MaterializationBudget,
    stdout_transcript: Option<Vec<u8>>,
    stderr_transcript: Option<Vec<u8>>,
    command_input: Option<CommandInputState<'a>>,
    cancellation: PreparedCancellation<'a>,
    trace_limit: usize,
    trace_events: Vec<ResolvedTraceEvent>,
    dropped_trace_events: usize,
    current_function: Option<Arc<str>>,
    trace_identities: BTreeMap<String, Arc<str>>,
    trace_phase: ResolvedTracePhase,
    failure_detail: Option<FailureDetail>,
    resumption: resumable::Resumption,
    semantic: semantic_work::SemanticMeter,
    /// Whether a contract clause, not a function body, is being evaluated.
    in_contract: bool,
    self_tail: HashMap<usize, call_frame::SelfTailSites>,
    string_appends: HashMap<usize, u32>,
    map_updates: map_update::Sites,
    nodes: list::NodeStore,
    frame_facts: call_frame::FrameFactCache,
    checked_allocation: Option<checked_allocation::Invocation<'a>>,
    observer: Option<Box<observation::Recorder>>,
}

use function_values::{evaluate_resolved_entry, evaluate_resolved_entry_with_utf8_budget};

impl Evaluator<'_> {
    /// Charge one command operation, then record it or compare it with the
    /// recording. `call` runs only for a journaled command.
    fn charge_hosted_effect(
        &mut self,
        effect: hosted_budget::CommandEffect,
        call: impl FnOnce() -> command_journal::JournalCall,
    ) -> Result<(), Flow> {
        // Declared inputs have no budget and no journal.
        if effect_trace::is_active() {
            effect_trace::note_journaled(call());
            return Ok(());
        }
        if let Some(meter) = self
            .command_input
            .as_mut()
            .and_then(|state| state.hosted_budget.as_mut())
        {
            meter
                .charge(effect)
                .map_err(|()| Flow::Guard("hosted command budget exhausted"))?;
            if let Some(journal) = meter.journal() {
                journal
                    .call(call())
                    .map_err(|_| Flow::Guard("hosted command journal stopped the run"))?;
            }
        }
        Ok(())
    }

    /// The compiler itself evaluates through here (the formatter's checked
    /// handoff), so only a caller that runs the user's program attaches an
    /// observer.
    fn new_prepared<'a>(
        admitted: FunctionLookup<'a>,
        closure_functions: closures::CheckedFunctions,
        declarations: &'a hir::DeclarationIndex,
        budget: usize,
        trace_limit: usize,
        cancellation: PreparedCancellation<'a>,
    ) -> Evaluator<'a> {
        Evaluator {
            admitted,
            closure_functions,
            declarations,
            steps: 0,
            budget,
            next_byte_allocation: 0,
            allocated_byte_payload: 0,
            partition: None,
            fused: Default::default(),
            box_live_allocations: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            utf8_materialization_budget: Utf8MaterializationBudget::UnlimitedLegacy,
            stdout_transcript: None,
            stderr_transcript: None,
            command_input: None,
            cancellation,
            trace_limit,
            trace_events: Vec::with_capacity(trace_limit.min(4096)),
            dropped_trace_events: 0,
            current_function: None,
            trace_identities: BTreeMap::new(),
            trace_phase: ResolvedTracePhase::Body,
            failure_detail: None,
            resumption: resumable::Resumption::Refused,
            semantic: Default::default(),
            in_contract: false,
            self_tail: Default::default(),
            string_appends: Default::default(),
            map_updates: Default::default(),
            nodes: Default::default(),
            frame_facts: Default::default(),
            checked_allocation: None,
            observer: None,
        }
    }

    /// Charges one step before evaluating a node and observes cancellation at
    /// that exact deterministic boundary.
    fn charge(&mut self) -> Result<(), Flow> {
        if private_deadline::expired() {
            self.steps = self.budget;
            return Err(Flow::Exhausted);
        }
        if self.steps >= self.budget {
            return Err(Flow::Exhausted);
        }
        if self.cancellation.cancelled(self.steps) {
            return Err(Flow::Cancelled {
                before_step: self.steps.saturating_add(1),
            });
        }
        self.steps += 1;
        if let Some(observer) = &mut self.observer {
            observer.step();
        }
        Ok(())
    }

    fn begin_expression(&mut self, expression: &ResolvedExpr, depth: usize) -> Result<(), Flow> {
        self.charge()?;
        if let Some(observer) = &mut self.observer {
            observer.expression(&expression.id);
        }
        if self.trace_limit == 0 {
            return Ok(());
        }
        if self.trace_events.len() < self.trace_limit {
            let expression_id = self.intern_trace_identity(expression.id.as_str());
            self.trace_events.push(ResolvedTraceEvent {
                step: self.steps,
                depth,
                phase: self.trace_phase,
                function_id: self.current_function.clone().ok_or(Flow::Guard(
                    "trace evaluation has no authenticated function frame",
                ))?,
                expression_id,
                span: expression.span,
            });
        } else {
            self.dropped_trace_events = self
                .dropped_trace_events
                .checked_add(1)
                .ok_or(Flow::Guard("trace event accounting overflowed"))?;
        }
        Ok(())
    }

    fn charge_utf8_materialization(&mut self, byte_len: usize) -> Result<(), Flow> {
        self.utf8_materialization_budget.charge(byte_len)
    }

    fn materialize_utf8_copy(&mut self, value: &str) -> Result<String, Flow> {
        self.charge_utf8_materialization(value.len())?;
        string_operations::joined_text(&[value])
    }

    /// Field Mutation v1: replace exactly one direct scalar Copy field of a
    /// named record or class binding, leaving every other field untouched.
    ///
    /// Record carriers alias by handle here, while the native and Wasm
    /// backends copy the whole record when a Copy carrier is bound. A store
    /// into a shared Copy carrier therefore copies first; writing through the
    /// alias would let a sibling binding observe the mutation on this backend
    /// alone. An owned-byte carrier is never copied — duplicating a logical
    /// allocation is not a store — and a shared one fails closed instead.
    fn store_record_field(
        &mut self,
        environment: &mut Environment,
        binding: &hir::ResolvedBinding,
        field: &hir::DeclarationId,
        value: Value,
    ) -> Result<(), Flow> {
        let owns_bytes = is_admitted_owned_byte_record(self.declarations, &binding.ty);
        let Some(slot) = environment.get_mut(&binding.id) else {
            return Err(Flow::Guard("assignment to an unknown binding"));
        };
        let Value::Record(record) = slot else {
            return Err(Flow::Guard(
                "field assignment target is not a record carrier",
            ));
        };
        if let Some(unique) = Arc::get_mut(record) {
            let Some(existing) = unique.fields.get_mut(field) else {
                return Err(Flow::Guard(
                    "field assignment names an absent runtime field",
                ));
            };
            *existing = value;
            return Ok(());
        }
        if owns_bytes {
            return Err(Flow::Guard(
                "field assignment target still has a live owned alias",
            ));
        }
        if !record.fields.contains_key(field) {
            return Err(Flow::Guard(
                "field assignment names an absent runtime field",
            ));
        }
        let identity = record.record.clone();
        let mut fields = FieldMap::new();
        for (id, existing) in &record.fields {
            let copied = if id == field {
                None
            } else {
                Some(self.clone_value(existing)?)
            };
            if let Some(copied) = copied {
                fields.insert(id.clone(), copied);
            }
        }
        fields.insert(field.clone(), value);
        *record = Arc::new(OwnedRecordValue {
            record: identity,
            fields,
        });
        Ok(())
    }

    fn lookup(&mut self, environment: &Environment, root: &ValueId) -> Result<Option<Value>, Flow> {
        let value = environment.get(root);
        match value {
            Some(Value::Moved) | None => Ok(None),
            Some(value) => self.clone_value(value).map(Some),
        }
    }

    fn lookup_place(
        &mut self,
        environment: &Environment,
        place: &hir::Place,
    ) -> Result<Option<Value>, Flow> {
        let Some(mut value) = self.lookup(environment, &place.root)? else {
            return Ok(None);
        };
        for projection in &place.projections {
            let hir::PlaceProjection::Field(field) = projection else {
                return Ok(None);
            };
            let Value::Record(record) = value else {
                return Ok(None);
            };
            let Some(field) = record.fields.get(field) else {
                return Ok(None);
            };
            value = self.clone_value(field)?;
        }
        Ok(Some(value))
    }

    /// Stage one verifier-authenticated synchronous `borrow Bytes` call
    /// argument without evaluating the owned place as a move. The callee
    /// receives another read-only carrier for the same logical allocation;
    /// neither the named caller slot nor a projected owned-record field is
    /// tombstoned, and the byte allocation counters are unchanged.
    fn borrow_bytes_call_argument(
        &mut self,
        environment: &Environment,
        argument: &ResolvedExpr,
        depth: usize,
    ) -> Result<Value, Flow> {
        // Ordinary argument evaluation would charge this expression before
        // moving it. Borrow admission changes only the storage action, not
        // deterministic fuel or trace accounting at the call boundary.
        self.begin_expression(argument, depth)?;
        let ResolvedExprKind::Place(place) = &argument.kind else {
            return Err(Flow::Guard(
                "borrowed Bytes call argument is not an exact place",
            ));
        };
        if !place.projections.is_empty() {
            let root_ty = environment
                .binding(&place.root)
                .and_then(|(_, value)| match value {
                    Value::Record(record) => Some(ResolvedType::Nominal {
                        declaration: record.record.clone(),
                        arguments: Vec::new(),
                    }),
                    _ => None,
                })
                .ok_or(Flow::Guard(
                    "borrowed Bytes call root is not an owned record carrier",
                ))?;
            if !admitted_owned_record_field(
                self.declarations,
                &root_ty,
                place,
                &ResolvedType::Bytes,
            ) {
                return Err(Flow::Guard(
                    "borrowed Bytes call argument has an unauthenticated field path",
                ));
            }
        }
        let value = self
            .lookup_place(environment, place)?
            .ok_or(Flow::Guard("borrowed Bytes call owner is unavailable"))?;
        let Value::Bytes(value) = value else {
            return Err(Flow::Guard(
                "borrowed Bytes call place does not contain owned bytes",
            ));
        };
        if value.allocation == 0 || value.allocation > self.byte_allocation_count() {
            return Err(Flow::Guard(
                "borrowed Bytes call has an invalid logical allocation",
            ));
        }
        Ok(Value::Bytes(value))
    }

    fn evaluate_entry(
        &mut self,
        function: &ResolvedFunction,
        arguments: &[(String, ArgumentValue)],
    ) -> Result<Value, Flow> {
        Self::check_entry_roots(arguments.iter().map(|(_, arg)| arg), 0)?;
        let mut values = Vec::with_capacity(arguments.len());
        for (param, (_, argument)) in function.params.iter().zip(arguments.iter()) {
            let value = Self::entry_value(param, argument)?;
            values.push((param.id.clone(), value));
        }
        if values.len() != function.params.len() {
            return Err(Flow::Guard("incomplete parameter frame"));
        }
        self.call_frame(function, values, 0)
    }

    fn check_entry_roots<'b>(
        arguments: impl Iterator<Item = &'b ArgumentValue> + Clone,
        extra_bytes: u64,
    ) -> Result<(), Flow> {
        // Every distinct external parameter position is one invocation root,
        // irrespective of whether its source carrier is validated UTF-8 or an
        // arbitrary byte slice. Derived str_as_bytes views preserve that root
        // and therefore never recharge it.
        let has_str_root = arguments
            .clone()
            .any(|argument| matches!(argument, ArgumentValue::BorrowedStr(_)));
        let has_slice_root = arguments
            .clone()
            .any(|argument| matches!(argument, ArgumentValue::BorrowedSlice(_)));
        let budget_error = match (has_str_root, has_slice_root) {
            (true, false) => "borrowed string invocation exceeds byte budget",
            (false, true) => "borrowed byte invocation exceeds byte budget",
            _ => "borrowed invocation exceeds byte budget",
        };
        let byte_roots = arguments.filter_map(|argument| match argument {
            ArgumentValue::BorrowedStr(value) => u64::try_from(value.len()).ok(),
            ArgumentValue::BorrowedSlice(value) => u64::try_from(value.len()).ok(),
            _ => None,
        });
        let mut charged = 0u64;
        for length in std::iter::once(extra_bytes).chain(byte_roots) {
            charged = charged
                .checked_add(length)
                .ok_or(Flow::Guard(budget_error))?;
            if charged > crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES {
                return Err(Flow::Guard(budget_error));
            }
        }
        Ok(())
    }

    fn entry_value(param: &hir::ResolvedParam, argument: &ArgumentValue) -> Result<Value, Flow> {
        let value = match (&param.ty, argument) {
            (ResolvedType::I64, ArgumentValue::Int(inner)) => Value::Int(*inner),
            (ResolvedType::I32, ArgumentValue::Int32(inner)) => Value::Int32(*inner),
            (ResolvedType::U8, ArgumentValue::Uint8(inner)) => Value::Uint8(*inner),
            (ResolvedType::Usize, ArgumentValue::Usize(inner)) => Value::Usize(*inner),
            (ResolvedType::Char, ArgumentValue::Char(inner)) => Value::Char(*inner),
            (ResolvedType::F32, ArgumentValue::Float32(inner)) => Value::Float32(*inner),
            (ResolvedType::F64, ArgumentValue::Float64(inner)) => Value::Float64(*inner),
            (ResolvedType::Bool, ArgumentValue::Bool(inner)) => Value::Bool(*inner),
            (ResolvedType::Str, ArgumentValue::BorrowedStr(inner)) => {
                Value::BorrowedStr(BorrowedStrValue {
                    invocation_root: param.id.clone().into(),
                    bytes: Arc::<[u8]>::from(inner.as_bytes()).into(),
                })
            }
            (ResolvedType::String, ArgumentValue::BorrowedStr(inner)) => {
                Value::String(inner.clone())
            }
            (ResolvedType::SliceU8, ArgumentValue::BorrowedSlice(inner)) => {
                Value::BorrowedSlice(Arc::new(BorrowedSliceValue::whole(
                    param.id.clone(),
                    Arc::from(inner.as_slice()),
                )))
            }
            (ty, ArgumentValue::ListI64(inner))
                if crate::vec_ops::resolved_vec_matches(ty, &ResolvedType::I64) =>
            {
                owned_vec::i64_list(inner)
            }
            _ => return Err(Flow::Guard("argument/parameter binding mismatch")),
        };
        Ok(value)
    }

    fn call_frame(
        &mut self,
        function: &ResolvedFunction,
        values: Vec<(ValueId, Value)>,
        depth: usize,
    ) -> Result<Value, Flow> {
        if depth == 0 {
            evaluation_stack::clear();
        }
        // A function with a very large native frame counts as several frames.
        let extra = self.frame_facts(function).0 as usize - 1;
        let full = depth + self.frame_facts.extra + extra >= MAX_CALL_DEPTH;
        if full || evaluation_stack::is_low(depth) {
            if function.cleanup_plan.lexical_control.is_some() {
                let mut frame = Environment::from(values);
                frame.control = lexical_control::frame_control(function)?;
                self.settle_execution_boundary(
                    function,
                    &mut frame,
                    crate::cleanup_plan::ExecutionBoundaryKind::FunctionEntry,
                    &function.body.id,
                )?;
            }
            evaluation_stack::record(
                (!full).then_some(depth),
                &function.name,
                function.id.as_str(),
                function.span,
            );
            return Err(Flow::DepthExceeded);
        }
        let selected = self
            .command_input
            .as_mut()
            .and_then(|state| state.hosted_budget.as_mut())
            .is_some_and(|meter| meter.enter(hosted_budget::scope_id(function)));
        self.frame_facts.extra += extra;
        let measured = measures::mark();
        let result = self.observe_frame(function.id.as_str(), |evaluator| {
            if evaluator.trace_limit == 0 {
                return evaluator.call_frame_inner(function, values, depth);
            }
            let function_id = evaluator.intern_trace_identity(function.id.as_str());
            let previous_function = evaluator.current_function.replace(function_id);
            let previous_phase = evaluator.trace_phase;
            let result = evaluator.call_frame_inner(function, values, depth);
            evaluator.current_function = previous_function;
            evaluator.trace_phase = previous_phase;
            result
        });
        measures::restore(measured);
        self.frame_facts.extra -= extra;
        if matches!(result, Err(Flow::Failure(_))) {
            self.attribute_failure(function);
        }
        if selected
            && self
                .command_input
                .as_mut()
                .and_then(|state| state.hosted_budget.as_mut())
                .expect("selected budget meter")
                .leave(result.is_ok())
                .is_err()
        {
            return Err(Flow::Guard("hosted command budget minimum not met"));
        }
        result
    }

    fn evaluate(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.begin_expression(expression, depth)?;
        let outcome = match &expression.kind {
            ResolvedExprKind::Binary { .. } => {
                self.evaluate_binary_expression(expression, environment, depth)
            }
            ResolvedExprKind::If { .. } => {
                self.evaluate_conditional_expression(expression, environment, depth)
            }
            ResolvedExprKind::Call { .. } => self
                .evaluate_call_expression(expression, environment, depth)
                .and_then(|value| copy_try::named_carrier(&expression.ty, value)),
            ResolvedExprKind::Block { .. } | ResolvedExprKind::VecConstructor { .. } => {
                self.evaluate_block_expression(expression, environment, depth)
            }
            _ => match scalar_leaf(expression, environment) {
                Some(value) => return Ok(value),
                None => self.evaluate_remaining(expression, environment, depth),
            },
        };
        if matches!(outcome, Err(Flow::Failure(_))) {
            environment
                .failed_operation
                .get_or_insert_with(|| expression.id.clone());
            self.site_failure(expression);
        }
        outcome
    }

    fn intern_trace_identity(&mut self, identity: &str) -> Arc<str> {
        if let Some(retained) = self.trace_identities.get(identity) {
            return Arc::clone(retained);
        }
        let retained: Arc<str> = Arc::from(identity);
        self.trace_identities
            .insert(identity.to_owned(), Arc::clone(&retained));
        retained
    }

    fn set_trace_phase(&mut self, phase: ResolvedTracePhase) {
        if self.trace_limit != 0 {
            self.trace_phase = phase;
        }
    }
}

/// The value of an integer or boolean literal, or of a whole scalar binding.
/// Reading one moves nothing and charges nothing beyond its expression, so it
/// needs neither the general dispatch nor the ownership rules of a place.
/// `None` leaves every other case, a missing binding included, to those.
fn scalar_leaf(expression: &ResolvedExpr, environment: &Environment) -> Option<Value> {
    match &expression.kind {
        ResolvedExprKind::Place(place)
            if place.projections.is_empty()
                && matches!(
                    expression.ty,
                    ResolvedType::I64
                        | ResolvedType::U32
                        | ResolvedType::I32
                        | ResolvedType::U8
                        | ResolvedType::Usize
                        | ResolvedType::Char
                        | ResolvedType::F32
                        | ResolvedType::F64
                        | ResolvedType::Bool
                ) =>
        {
            owned_vec::copy_scalar(environment.get(&place.root)?)
        }
        ResolvedExprKind::Int(value) => Some(Value::Int(*value)),
        ResolvedExprKind::Usize(value) => Some(Value::Usize(*value)),
        ResolvedExprKind::Bool(value) => Some(Value::Bool(*value)),
        _ => None,
    }
}

/// Typed binary evaluation. `None` marks an ill-typed combination (impossible
/// on verified programs); `Some(Err(..))` is the exact compiler-owned failure
/// status selected by the checked operation.
fn combine(op: BinaryOp, lhs: Value, rhs: Value) -> Option<Result<Value, NormalizedStatus>> {
    combine_operands(op, &lhs, &rhs)
}

/// [`combine`] for a caller that still reports its operands afterwards.
fn combine_operands(
    op: BinaryOp,
    lhs: &Value,
    rhs: &Value,
) -> Option<Result<Value, NormalizedStatus>> {
    // The status owns its domain text; build it only for an actual failure.
    let arithmetic = |outcome: Option<Value>, case: StatusCase| {
        outcome.map_or_else(
            || Some(Err(normalize_arithmetic(case))),
            |value| Some(Ok(value)),
        )
    };
    let ordered = |less: bool, equal: bool| -> Option<Result<Value, NormalizedStatus>> {
        let value = match op {
            BinaryOp::Eq => equal,
            BinaryOp::Ne => !equal,
            BinaryOp::Lt => less,
            BinaryOp::Le => less || equal,
            BinaryOp::Gt => !less && !equal,
            BinaryOp::Ge => !less,
            _ => return None,
        };
        Some(Ok(Value::Bool(value)))
    };
    match (lhs, rhs) {
        (&Value::Int(a), &Value::Int(b)) => match op {
            BinaryOp::Add => arithmetic(a.checked_add(b).map(Value::Int), StatusCase::AddOverflow),
            BinaryOp::Sub => arithmetic(a.checked_sub(b).map(Value::Int), StatusCase::SubOverflow),
            BinaryOp::Mul => arithmetic(a.checked_mul(b).map(Value::Int), StatusCase::MulOverflow),
            BinaryOp::Div => {
                if b == 0 {
                    arithmetic(None, StatusCase::DivisionByZero)
                } else if a == i64::MIN && b == -1 {
                    arithmetic(None, StatusCase::DivisionOverflow)
                } else {
                    Some(Ok(Value::Int(a / b)))
                }
            }
            BinaryOp::Rem => {
                if b == 0 {
                    arithmetic(None, StatusCase::RemainderByZero)
                } else if a == i64::MIN && b == -1 {
                    arithmetic(None, StatusCase::RemainderOverflow)
                } else {
                    Some(Ok(Value::Int(a % b)))
                }
            }
            _ => ordered(a < b, a == b),
        },
        (&Value::Uint32(a), &Value::Uint32(b)) => match op {
            BinaryOp::Add => {
                arithmetic(a.checked_add(b).map(Value::Uint32), StatusCase::AddOverflow)
            }
            _ => ordered(a < b, a == b),
        },
        (&Value::Int32(a), &Value::Int32(b)) => match op {
            BinaryOp::Add => {
                arithmetic(a.checked_add(b).map(Value::Int32), StatusCase::AddOverflow)
            }
            BinaryOp::Sub => {
                arithmetic(a.checked_sub(b).map(Value::Int32), StatusCase::SubOverflow)
            }
            BinaryOp::Mul => {
                arithmetic(a.checked_mul(b).map(Value::Int32), StatusCase::MulOverflow)
            }
            BinaryOp::Div => {
                if b == 0 {
                    arithmetic(None, StatusCase::DivisionByZero)
                } else if a == i32::MIN && b == -1 {
                    arithmetic(None, StatusCase::DivisionOverflow)
                } else {
                    Some(Ok(Value::Int32(a / b)))
                }
            }
            BinaryOp::Rem => {
                if b == 0 {
                    arithmetic(None, StatusCase::RemainderByZero)
                } else if a == i32::MIN && b == -1 {
                    arithmetic(None, StatusCase::RemainderOverflow)
                } else {
                    Some(Ok(Value::Int32(a % b)))
                }
            }
            _ => ordered(a < b, a == b),
        },
        (&Value::Uint8(a), &Value::Uint8(b)) => match op {
            BinaryOp::Add => {
                arithmetic(a.checked_add(b).map(Value::Uint8), StatusCase::AddOverflow)
            }
            BinaryOp::Sub => {
                arithmetic(a.checked_sub(b).map(Value::Uint8), StatusCase::SubOverflow)
            }
            BinaryOp::Mul => {
                arithmetic(a.checked_mul(b).map(Value::Uint8), StatusCase::MulOverflow)
            }
            // `u8` division has no overflow case, so `None` selects exactly
            // the zero-divisor status.
            BinaryOp::Div => a.checked_div(b).map_or_else(
                || arithmetic(None, StatusCase::DivisionByZero),
                |quotient| Some(Ok(Value::Uint8(quotient))),
            ),
            // Like division, `u8` remainder can only fail on a zero divisor.
            BinaryOp::Rem => a.checked_rem(b).map_or_else(
                || arithmetic(None, StatusCase::RemainderByZero),
                |remainder| Some(Ok(Value::Uint8(remainder))),
            ),
            _ => ordered(a < b, a == b),
        },
        (&Value::Usize(a), &Value::Usize(b)) => match op {
            BinaryOp::Add => {
                arithmetic(a.checked_add(b).map(Value::Usize), StatusCase::AddOverflow)
            }
            BinaryOp::Sub => {
                arithmetic(a.checked_sub(b).map(Value::Usize), StatusCase::SubOverflow)
            }
            BinaryOp::Mul => {
                arithmetic(a.checked_mul(b).map(Value::Usize), StatusCase::MulOverflow)
            }
            BinaryOp::Div => a.checked_div(b).map_or_else(
                || arithmetic(None, StatusCase::DivisionByZero),
                |quotient| Some(Ok(Value::Usize(quotient))),
            ),
            BinaryOp::Rem => a.checked_rem(b).map_or_else(
                || arithmetic(None, StatusCase::RemainderByZero),
                |remainder| Some(Ok(Value::Usize(remainder))),
            ),
            _ => ordered(a < b, a == b),
        },
        (&Value::Char(a), &Value::Char(b)) => ordered(a < b, a == b),
        (&Value::Float32(a), &Value::Float32(b)) => match op {
            BinaryOp::Add => Some(Ok(Value::Float32(a + b))),
            BinaryOp::Sub => Some(Ok(Value::Float32(a - b))),
            BinaryOp::Mul => Some(Ok(Value::Float32(a * b))),
            BinaryOp::Div => Some(Ok(Value::Float32(a / b))),
            _ => float_ordered(op, a.partial_cmp(&b), a == b).map(Ok),
        },
        (&Value::Float64(a), &Value::Float64(b)) => match op {
            BinaryOp::Add => Some(Ok(Value::Float64(a + b))),
            BinaryOp::Sub => Some(Ok(Value::Float64(a - b))),
            BinaryOp::Mul => Some(Ok(Value::Float64(a * b))),
            BinaryOp::Div => Some(Ok(Value::Float64(a / b))),
            _ => float_ordered(op, a.partial_cmp(&b), a == b).map(Ok),
        },
        (&Value::Bool(a), &Value::Bool(b)) => match op {
            BinaryOp::Eq => Some(Ok(Value::Bool(a == b))),
            BinaryOp::Ne => Some(Ok(Value::Bool(a != b))),
            _ => None,
        },
        // Copy aggregates compare by identity, case and then active payload.
        (Value::Record(_), Value::Record(_)) | (Value::Variant(_), Value::Variant(_)) => {
            copy_equality::compare(op, lhs, rhs).map(Ok)
        }
        // Borrowed views compare exact bytes without cloning their owners.
        (Value::BorrowedStr(a), Value::BorrowedStr(b)) => {
            let (a, b): (&[u8], &[u8]) = (a.bytes.as_ref(), b.bytes.as_ref());
            ordered(a < b, a == b)
        }
        (Value::CheckedString(a), Value::CheckedString(b)) => match op {
            BinaryOp::Eq => Some(Ok(Value::Bool(a.as_str() == b.as_str()))),
            BinaryOp::Ne => Some(Ok(Value::Bool(a.as_str() != b.as_str()))),
            BinaryOp::Lt => Some(Ok(Value::Bool(
                a.as_str().as_bytes() < b.as_str().as_bytes(),
            ))),
            BinaryOp::Le => Some(Ok(Value::Bool(
                a.as_str().as_bytes() <= b.as_str().as_bytes(),
            ))),
            BinaryOp::Gt => Some(Ok(Value::Bool(
                a.as_str().as_bytes() > b.as_str().as_bytes(),
            ))),
            BinaryOp::Ge => Some(Ok(Value::Bool(
                a.as_str().as_bytes() >= b.as_str().as_bytes(),
            ))),
            _ => None,
        },
        (Value::String(a), Value::String(b)) => match op {
            BinaryOp::Eq => Some(Ok(Value::Bool(a == b))),
            BinaryOp::Ne => Some(Ok(Value::Bool(a != b))),
            BinaryOp::Lt => Some(Ok(Value::Bool(a.as_bytes() < b.as_bytes()))),
            BinaryOp::Le => Some(Ok(Value::Bool(a.as_bytes() <= b.as_bytes()))),
            BinaryOp::Gt => Some(Ok(Value::Bool(a.as_bytes() > b.as_bytes()))),
            BinaryOp::Ge => Some(Ok(Value::Bool(a.as_bytes() >= b.as_bytes()))),
            _ => None,
        },
        _ => None,
    }
}

/// IEEE-754 comparisons: unordered operands (NaN) compare false everywhere
/// except `!=`, exactly like the hardware backends.
fn float_ordered(op: BinaryOp, ordering: Option<std::cmp::Ordering>, equal: bool) -> Option<Value> {
    use std::cmp::Ordering;
    let value = match op {
        BinaryOp::Eq => equal,
        BinaryOp::Ne => !equal,
        BinaryOp::Lt => ordering == Some(Ordering::Less),
        BinaryOp::Le => matches!(ordering, Some(Ordering::Less) | Some(Ordering::Equal)),
        BinaryOp::Gt => ordering == Some(Ordering::Greater),
        BinaryOp::Ge => matches!(ordering, Some(Ordering::Greater) | Some(Ordering::Equal)),
        _ => return None,
    };
    Some(Value::Bool(value))
}

struct RenderFacts<'a> {
    path_text: &'a str,
    revision: &'a str,
    digest: &'a str,
    function: &'a ResolvedFunction,
    arguments_json: &'a [String],
    max_bytes: usize,
    max_steps: usize,
    steps_used: usize,
    exhausted: bool,
    outcome_json: &'a str,
}

fn render_with_profile(facts: &RenderFacts<'_>, profile: SourceProfile) -> String {
    let payload = bformat!(
        "{{\"schema\":\"{}\",\"source\":{{\"path\":{},\"revision\":{},\"sha256\":{}}},\
\"function\":{{\"stable_id\":{},\"name\":{}}},\
\"arguments\":[{}],\
\"limits\":{{\"max_bytes\":{},\"max_steps\":{}}},\
\"fuel\":{{\"steps_used\":{},\"budget\":{},\"exhausted\":{}}},\
\"outcome\":{},\"nonclaims\":[{}]}}",
        profile.schema(),
        quote_json(facts.path_text),
        quote_json(facts.revision),
        quote_json(facts.digest),
        quote_json(facts.function.id.as_str()),
        quote_json(&facts.function.name),
        facts.arguments_json.budgeted_join(","),
        facts.max_bytes,
        facts.max_steps,
        facts.steps_used,
        facts.max_steps,
        facts.exhausted,
        facts.outcome_json,
        NONCLAIMS_JSON,
    );
    bformat!(
        "{{\"schema\":\"{}\",\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        profile.schema(),
        quote_json(&domain_digest(profile.payload_domain(), payload.as_bytes())),
        payload.len(),
        payload,
    )
}

fn source_digest(source: &str) -> String {
    domain_digest(SOURCE_DIGEST_DOMAIN, source.as_bytes())
}

/// Independently verify one envelope produced by [`interpret`].
///
/// Recomputes the outer payload digest over the exact serialized payload
/// bytes, re-checks the declared byte count, and replays every closed
/// derivation the payload carries: argument/fuel/outcome shapes and
/// vocabularies, fuel-budget invariants (`exhausted` implies
/// `steps_used == budget`), canonical literal grammars, and exact
/// compiler-owned normalized-status reconstruction for failed outcomes.
pub fn verify_envelope(envelope: &str) -> Result<(), Diagnostic> {
    verify_envelope_with_profile(envelope, SourceProfile::Legacy)
}

/// In valid JSON each unquoted colon contributes exactly one object member.
/// A duplicate decoded key removes at least one member from the parsed tree,
/// even if its spelling differs by escapes or its old value was a subtree.
/// Count without a second key table or imposing canonical whitespace.
fn unique_envelope_members(text: &str, value: &serde_json::Value) -> bool {
    fn members(value: &serde_json::Value) -> usize {
        match value {
            serde_json::Value::Object(map) => map.len() + map.values().map(members).sum::<usize>(),
            serde_json::Value::Array(items) => items.iter().map(members).sum(),
            _ => 0,
        }
    }

    let mut bytes = text.bytes();
    let mut quoted = false;
    let mut count = 0;
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if quoted => {
                let _ = bytes.next();
            }
            b'"' => quoted = !quoted,
            b':' if !quoted => count += 1,
            _ => {}
        }
    }
    count == members(value)
}

fn verify_envelope_with_profile(envelope: &str, profile: SourceProfile) -> Result<(), Diagnostic> {
    let schema = profile.schema();
    // Both profiles end at envelope.payload.arguments[] or .outcome.status.
    crate::json_depth::check_wire_nesting(envelope, 4)
        .map_err(|_| consistency_error("invalid envelope nesting".to_owned()))?;
    let value: serde_json::Value = serde_json::from_str(envelope)
        .map_err(|error| consistency_error(format!("envelope is not valid JSON: {error}")))?;
    if !unique_envelope_members(envelope, &value) {
        return Err(consistency_error("duplicate envelope member".to_owned()));
    }
    let Some(object) = value.as_object() else {
        return Err(consistency_error(
            "envelope must be a JSON object".to_owned(),
        ));
    };
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    if keys != ["bytes", "digest", "payload", "schema"] {
        return Err(consistency_error(format!(
            "envelope keys must be exactly [bytes, digest, payload, schema], found {keys:?}"
        )));
    }
    if object["schema"].as_str() != Some(schema) {
        return Err(consistency_error(format!(
            "envelope schema must be {schema}"
        )));
    }
    let Some(envelope_digest) = object["digest"].as_str() else {
        return Err(consistency_error(
            "envelope digest must be a string".to_owned(),
        ));
    };
    let Some(declared_bytes) = object["bytes"].as_u64() else {
        return Err(consistency_error(
            "envelope bytes must be an unsigned integer".to_owned(),
        ));
    };
    const PAYLOAD_KEY: &str = "\"payload\":";
    let Some(offset) = envelope.find(PAYLOAD_KEY) else {
        return Err(consistency_error(
            "envelope is missing its payload member".to_owned(),
        ));
    };
    if !envelope.ends_with('}') {
        return Err(consistency_error("envelope must end with `}`".to_owned()));
    }
    let payload = &envelope[offset + PAYLOAD_KEY.len()..envelope.len() - 1];
    if !payload.starts_with('{') || !payload.ends_with('}') {
        return Err(consistency_error(
            "envelope payload must be a JSON object".to_owned(),
        ));
    }
    if declared_bytes != payload.len() as u64 {
        return Err(consistency_error(format!(
            "envelope declares {declared_bytes} payload bytes but {} are present",
            payload.len()
        )));
    }
    if envelope_digest != domain_digest(profile.payload_domain(), payload.as_bytes()) {
        return Err(consistency_error(
            "envelope digest does not match the exact payload bytes".to_owned(),
        ));
    }

    let payload_value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| consistency_error(format!("payload is not valid JSON: {error}")))?;
    let Some(payload_object) = payload_value.as_object() else {
        return Err(consistency_error(
            "payload must be a JSON object".to_owned(),
        ));
    };
    let mut payload_keys: Vec<&str> = payload_object.keys().map(String::as_str).collect();
    payload_keys.sort_unstable();
    if payload_keys
        != [
            "arguments",
            "fuel",
            "function",
            "limits",
            "nonclaims",
            "outcome",
            "schema",
            "source",
        ]
    {
        return Err(consistency_error(format!(
            "payload keys must be exactly [arguments, function, fuel, limits, nonclaims, outcome, schema, source], found {payload_keys:?}"
        )));
    }
    if payload_object["schema"].as_str() != Some(schema) {
        return Err(consistency_error(format!(
            "payload schema must be {schema}"
        )));
    }

    let Some(source) = payload_object["source"].as_object() else {
        return Err(consistency_error(
            "payload source must be an object".to_owned(),
        ));
    };
    if source.keys().map(String::as_str).collect::<Vec<_>>() != ["path", "revision", "sha256"] {
        return Err(consistency_error(
            "payload source keys must be exactly [path, revision, sha256]".to_owned(),
        ));
    }
    for key in ["path", "revision", "sha256"] {
        if source[key].as_str().is_none_or(str::is_empty) {
            return Err(consistency_error(format!(
                "payload source `{key}` must be a nonempty string"
            )));
        }
    }
    if !source["sha256"]
        .as_str()
        .is_some_and(|digest| digest.starts_with("sha256:"))
    {
        return Err(consistency_error(
            "payload source sha256 must start with `sha256:`".to_owned(),
        ));
    }

    let Some(function) = payload_object["function"].as_object() else {
        return Err(consistency_error(
            "payload function must be an object".to_owned(),
        ));
    };
    if function.keys().map(String::as_str).collect::<Vec<_>>() != ["name", "stable_id"] {
        return Err(consistency_error(
            "payload function keys must be exactly [name, stable_id]".to_owned(),
        ));
    }
    for key in ["name", "stable_id"] {
        if function[key].as_str().is_none_or(str::is_empty) {
            return Err(consistency_error(format!(
                "payload function `{key}` must be a nonempty string"
            )));
        }
    }

    let Some(arguments) = payload_object["arguments"].as_array() else {
        return Err(consistency_error(
            "payload arguments must be an array".to_owned(),
        ));
    };
    for (index, argument) in arguments.iter().enumerate() {
        let Some(argument) = argument.as_object() else {
            return Err(consistency_error(
                "each payload argument must be an object".to_owned(),
            ));
        };
        if argument.keys().map(String::as_str).collect::<Vec<_>>()
            != ["index", "name", "type", "value"]
        {
            return Err(consistency_error(
                "argument keys must be exactly [index, name, type, value]".to_owned(),
            ));
        }
        if argument["index"].as_u64() != Some(index as u64) {
            return Err(consistency_error(
                "argument indices must be sequential from zero".to_owned(),
            ));
        }
        if argument["name"].as_str().is_none_or(str::is_empty) {
            return Err(consistency_error(
                "argument name must be a nonempty string".to_owned(),
            ));
        }
        let type_text = match argument["type"].as_str() {
            Some(
                type_text @ ("i64" | "i32" | "u8" | "usize" | "char" | "f32" | "f64" | "bool"
                | "str" | "Slice<u8>"),
            ) => type_text,
            Some("string") if matches!(profile, SourceProfile::Legacy) => "string",
            _ => {
                return Err(consistency_error(
                    "argument type is outside the canonical interpreter boundary".to_owned(),
                ));
            }
        };
        let Some(value_text) = argument["value"].as_str() else {
            return Err(consistency_error(
                "argument value must be a string".to_owned(),
            ));
        };
        if !canonical_scalar_value_matches(type_text, value_text) {
            return Err(consistency_error(format!(
                "argument value `{value_text}` is not the canonical rendering of `{type_text}`"
            )));
        }
    }

    let Some(limits) = payload_object["limits"].as_object() else {
        return Err(consistency_error(
            "payload limits must be an object".to_owned(),
        ));
    };
    if limits.keys().map(String::as_str).collect::<Vec<_>>() != ["max_bytes", "max_steps"] {
        return Err(consistency_error(
            "payload limits keys must be exactly [max_bytes, max_steps]".to_owned(),
        ));
    }
    let Some(max_bytes) = limits["max_bytes"].as_u64() else {
        return Err(consistency_error(
            "limits max_bytes must be an unsigned integer".to_owned(),
        ));
    };
    if !(graph::MIN_AGENT_CONTEXT_BYTES as u64..=graph::MAX_AGENT_CONTEXT_BYTES as u64)
        .contains(&max_bytes)
    {
        return Err(consistency_error(
            "limits max_bytes is outside the admitted bounds".to_owned(),
        ));
    }
    let Some(max_steps) = limits["max_steps"].as_u64() else {
        return Err(consistency_error(
            "limits max_steps must be an unsigned integer".to_owned(),
        ));
    };
    if !(1..=MAX_STEPS_LIMIT as u64).contains(&max_steps) {
        return Err(consistency_error(
            "limits max_steps is outside the admitted bounds".to_owned(),
        ));
    }

    let Some(fuel) = payload_object["fuel"].as_object() else {
        return Err(consistency_error(
            "payload fuel must be an object".to_owned(),
        ));
    };
    if fuel.keys().map(String::as_str).collect::<Vec<_>>() != ["budget", "exhausted", "steps_used"]
    {
        return Err(consistency_error(
            "payload fuel keys must be exactly [budget, exhausted, steps_used]".to_owned(),
        ));
    }
    if fuel["budget"].as_u64() != Some(max_steps) {
        return Err(consistency_error(
            "fuel budget must equal limits max_steps".to_owned(),
        ));
    }
    let Some(steps_used) = fuel["steps_used"].as_u64() else {
        return Err(consistency_error(
            "fuel steps_used must be an unsigned integer".to_owned(),
        ));
    };
    let Some(exhausted) = fuel["exhausted"].as_bool() else {
        return Err(consistency_error(
            "fuel exhausted must be a boolean".to_owned(),
        ));
    };
    if steps_used > max_steps {
        return Err(consistency_error(
            "fuel steps_used exceeds the declared budget".to_owned(),
        ));
    }
    if exhausted && steps_used != max_steps {
        return Err(consistency_error(
            "exhausted fuel must report steps_used equal to the budget".to_owned(),
        ));
    }

    let Some(outcome) = payload_object["outcome"].as_object() else {
        return Err(consistency_error(
            "payload outcome must be an object".to_owned(),
        ));
    };
    match outcome["kind"].as_str() {
        Some(OUTCOME_RETURNED) => {
            if outcome.keys().map(String::as_str).collect::<Vec<_>>() != ["kind", "type", "value"] {
                return Err(consistency_error(
                    "returned outcomes must carry exactly [kind, type, value]".to_owned(),
                ));
            }
            let type_text =
                match outcome["type"].as_str() {
                    Some(type_text @ ("i64" | "i32" | "u8" | "usize" | "char" | "f32" | "f64" | "bool")) => {
                        type_text
                    }
                    Some("string") if matches!(profile, SourceProfile::Legacy) => "string",
                    _ => return Err(consistency_error(
                        "returned outcome type must be one of i64, i32, u8, usize, char, f32, f64, bool"
                            .to_owned(),
                    )),
                };
            let Some(value_text) = outcome["value"].as_str() else {
                return Err(consistency_error(
                    "returned outcome value must be a string".to_owned(),
                ));
            };
            if !canonical_scalar_value_matches(type_text, value_text) {
                return Err(consistency_error(format!(
                    "returned outcome value `{value_text}` is not the canonical rendering of `{type_text}`"
                )));
            }
        }
        Some(OUTCOME_FAILED) => {
            if outcome.keys().map(String::as_str).collect::<Vec<_>>() != ["kind", "status"] {
                return Err(consistency_error(
                    "failed outcomes must carry exactly [kind, status]".to_owned(),
                ));
            }
            verify_status(&outcome["status"])?;
        }
        Some(kind @ (OUTCOME_FUEL_EXHAUSTED | OUTCOME_CALL_DEPTH_EXCEEDED)) => {
            if outcome.keys().map(String::as_str).collect::<Vec<_>>() != ["kind"] {
                return Err(consistency_error(format!(
                    "capacity outcome `{kind}` must carry exactly [kind]"
                )));
            }
            if kind == OUTCOME_FUEL_EXHAUSTED && !exhausted {
                return Err(consistency_error(
                    "fuel_exhausted outcome contradicts the fuel section".to_owned(),
                ));
            }
        }
        _ => {
            return Err(consistency_error(format!(
                "outcome kind must be one of [{OUTCOME_RETURNED}, {OUTCOME_FAILED}, \
                 {OUTCOME_FUEL_EXHAUSTED}, {OUTCOME_CALL_DEPTH_EXCEEDED}]"
            )));
        }
    }

    let Some(nonclaims) = payload_object["nonclaims"].as_array() else {
        return Err(consistency_error(
            "payload nonclaims must be an array".to_owned(),
        ));
    };
    let rendered: Vec<Option<&str>> = nonclaims.iter().map(|item| item.as_str()).collect();
    if rendered
        != NONCLAIMS_LIST
            .iter()
            .map(|&claim| Some(claim))
            .collect::<Vec<_>>()
    {
        return Err(consistency_error(
            "payload nonclaims must equal the fixed closed list".to_owned(),
        ));
    }
    if matches!(profile, SourceProfile::InternalStrings) {
        internal_strings::verify_canonical(envelope, &value, max_bytes)?;
    }
    Ok(())
}

/// Replays one canonical scalar value rendering against its declared type:
/// integers and booleans through the closed [`parse_argument`] grammar, chars
/// as canonical language literals, and floats as exact big-endian IEEE-754
/// bit patterns (`f32` eight, `f64` sixteen lowercase hexadecimal digits).
fn canonical_scalar_value_matches(type_text: &str, value_text: &str) -> bool {
    match type_text {
        // Signed integer inputs can spell zero with a minus. Neither an
        // argument echo nor a returned integer ever has that spelling.
        "i64" | "i32" | "u8" | "usize" => parse_argument(value_text)
            .is_ok_and(|value| value.type_text() == type_text && value.render() == value_text),
        "bool" => matches!(parse_argument(value_text), Ok(ArgumentValue::Bool(_))),
        "str" => matches!(
            parse_argument(value_text),
            Ok(ArgumentValue::BorrowedStr(value))
                if serde_json::to_string(&value).ok().as_deref() == Some(value_text)
        ),
        // A result may be longer than any argument.
        "string" => serde_json::from_str::<String>(value_text)
            .and_then(|value| serde_json::to_string(&value))
            .is_ok_and(|canonical| canonical == value_text),
        "Slice<u8>" => matches!(
            parse_argument(value_text),
            Ok(ArgumentValue::BorrowedSlice(value))
                if serde_json::to_string(&value).ok().as_deref() == Some(value_text)
        ),
        "char" => matches!(
            parse_argument(value_text),
            Ok(ArgumentValue::Char(value))
                if crate::format::canonical_char(value) == value_text
        ),
        "f32" | "f64" => {
            let width = if type_text == "f32" { 8 } else { 16 };
            value_text.len() == width
                && value_text
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        }
        _ => false,
    }
}

/// Rebuilds the exact compiler-owned normalized status from its closed
/// vocabulary and compares it byte-for-byte with the embedded rendering.
fn verify_status(status: &serde_json::Value) -> Result<(), Diagnostic> {
    let Some(status) = status.as_object() else {
        return Err(consistency_error(
            "failed outcome status must be an object".to_owned(),
        ));
    };
    if status.keys().map(String::as_str).collect::<Vec<_>>()
        != ["class", "code", "domain_id", "retryable", "schema"]
    {
        return Err(consistency_error(
            "status keys must be exactly [class, code, domain_id, retryable, schema]".to_owned(),
        ));
    }
    if status["schema"].as_str() != Some(crate::conformance::NORMALIZED_STATUS_SCHEMA_V1) {
        return Err(consistency_error(format!(
            "status schema must be {}",
            crate::conformance::NORMALIZED_STATUS_SCHEMA_V1
        )));
    }
    let Some(code) = status["code"].as_u64() else {
        return Err(consistency_error(
            "status code must be an unsigned integer".to_owned(),
        ));
    };
    if status["retryable"].as_bool() != Some(false) {
        return Err(consistency_error(
            "compiler-owned statuses are never retryable".to_owned(),
        ));
    }
    let rebuilt = match status["domain_id"].as_str() {
        Some(crate::conformance::ARITHMETIC_STATUS_DOMAIN_V1) => {
            if status["class"].as_str() != Some("arithmetic") {
                return Err(consistency_error(
                    "arithmetic statuses must declare class arithmetic".to_owned(),
                ));
            }
            let Some(case) = status_case_from_code(u32::try_from(code).unwrap_or(u32::MAX)) else {
                return Err(consistency_error(
                    "arithmetic status code is outside the closed v1 table".to_owned(),
                ));
            };
            normalize_arithmetic(case).to_json()
        }
        Some(crate::conformance::CONTRACT_STATUS_DOMAIN_V1) => {
            if status["class"].as_str() != Some("contract") {
                return Err(consistency_error(
                    "contract statuses must declare class contract".to_owned(),
                ));
            }
            if code == u64::from(crate::conformance::CONTRACT_REQUIRES_FALSE_CODE) {
                normalize_contract(ContractPhase::Requires).to_json()
            } else if code == u64::from(crate::conformance::CONTRACT_ENSURES_FALSE_CODE) {
                normalize_contract(ContractPhase::Ensures).to_json()
            } else {
                return Err(consistency_error(
                    "contract status code is outside the closed v1 table".to_owned(),
                ));
            }
        }
        Some(crate::byte_ops::RANGE_STATUS_DOMAIN) => {
            if ![
                crate::byte_ops::RANGE_START_AFTER_END_CODE,
                crate::byte_ops::RANGE_END_OUT_OF_BOUNDS_CODE,
            ]
            .into_iter()
            .any(|known| code == u64::from(known))
            {
                return Err(consistency_error(
                    "byte-range status code is outside the closed v1 table".to_owned(),
                ));
            }
            normalize_byte_range(u32::try_from(code).expect("finite byte-range code")).to_json()
        }
        Some(crate::string_ops::CONVERT_STATUS_DOMAIN) => {
            string_operations::rebuild_conversion_status(code)?
        }
        _ => owned_box::rebuild_collection_status(status["domain_id"].as_str(), code)?,
    };
    if rebuilt
        != format!(
            "{{\"schema\":{},\"domain_id\":{},\"code\":{},\"class\":{},\"retryable\":false}}",
            quote_json(crate::conformance::NORMALIZED_STATUS_SCHEMA_V1),
            quote_json(status["domain_id"].as_str().unwrap_or_default()),
            code,
            quote_json(status["class"].as_str().unwrap_or_default()),
        )
    {
        return Err(consistency_error(
            "embedded status does not equal its compiler-owned reconstruction".to_owned(),
        ));
    }
    Ok(())
}

/// Verify one envelope and additionally bind the current bytes of
/// `source_path` to the embedded source digest, failing closed on drift.
pub fn verify_envelope_against_source(
    envelope: &str,
    source_path: &Path,
) -> Result<(), Diagnostic> {
    verify_envelope(envelope)?;
    let current = std::fs::read(source_path).map_err(|error| {
        consistency_error(format!("cannot read {}: {error}", source_path.display()))
    })?;
    let bound = bound_source_digest(envelope)?;
    if bound != domain_digest(SOURCE_DIGEST_DOMAIN, &current) {
        return Err(consistency_error(
            "interpret source digest does not match the current source bytes; \
             the source drifted after the interpretation was generated"
                .to_owned(),
        ));
    }
    Ok(())
}

fn bound_source_digest(envelope: &str) -> Result<String, Diagnostic> {
    let value: serde_json::Value = serde_json::from_str(envelope)
        .map_err(|error| consistency_error(format!("envelope is not valid JSON: {error}")))?;
    let Some(digest) = value["payload"]["source"]["sha256"].as_str() else {
        return Err(consistency_error(
            "payload source sha256 must be a string".to_owned(),
        ));
    };
    Ok(digest.to_owned())
}

/// The closed v1 arithmetic status table, mirrored for replay.
fn status_case_from_code(code: u32) -> Option<StatusCase> {
    Some(match code {
        1 => StatusCase::AddOverflow,
        2 => StatusCase::SubOverflow,
        3 => StatusCase::MulOverflow,
        4 => StatusCase::DivisionByZero,
        5 => StatusCase::DivisionOverflow,
        6 => StatusCase::RemainderByZero,
        7 => StatusCase::RemainderOverflow,
        8 => StatusCase::NegationOverflow,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resumable Effects v1 (#204): the ordinary lane still refuses a
    /// suspending function outright; only `interpreter::resumable` runs one.
    #[test]
    fn admission_refuses_a_yields_declaring_function() {
        let source = r#"
module test.interpreter_admission_yield;
@id("app.ask")
fn ask(seed: i64) -> i64
    yields i64 -> i64
{
    let answer = yield seed + 1;
    answer * 2
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
        let program = crate::parse(
            source,
            std::path::Path::new("interpreter-admission-yield.spx"),
        )
        .unwrap();
        let ask = program
            .functions
            .iter()
            .find(|function| function.name == "ask")
            .unwrap();
        assert_eq!(admission(ask), Some(REASON_DECLARES_YIELDS));
    }

    #[test]
    fn projected_owned_move_tombstones_only_the_exact_field_without_cloning() {
        let root = ValueId::intrinsic_parameter("test.packet", 0);
        let left = hir::DeclarationId::new("test.packet.left");
        let right = hir::DeclarationId::new("test.packet.right");
        let left_value = OwnedBytesValue {
            allocation: 1,
            bytes: Arc::<[u8]>::from([1u8, 2u8].as_slice()).into(),
        };
        let right_value = OwnedBytesValue {
            allocation: 2,
            bytes: Arc::<[u8]>::from([3u8].as_slice()).into(),
        };
        let mut environment = Environment::from(vec![(
            root.clone(),
            Value::Record(Arc::new(OwnedRecordValue {
                record: hir::DeclarationId::new("test.packet"),
                fields: FieldMap::from([
                    (
                        left.clone(),
                        Value::Bytes(left_value.borrow_alias().unwrap()),
                    ),
                    (
                        right.clone(),
                        Value::Bytes(right_value.borrow_alias().unwrap()),
                    ),
                ]),
            })),
        )]);
        let moved = take_owned_place(
            &mut environment,
            &hir::Place {
                root: root.clone(),
                projections: vec![hir::PlaceProjection::Field(left.clone())],
            },
        )
        .unwrap();
        assert_eq!(moved, Value::Bytes(left_value));
        let Value::Record(record) = environment.get(&root).unwrap() else {
            panic!("parent record must remain present");
        };
        assert!(matches!(record.fields.get(&left), Some(Value::Moved)));
        assert_eq!(record.fields.get(&right), Some(&Value::Bytes(right_value)));
        assert!(take_owned_place(
            &mut environment,
            &hir::Place {
                root,
                projections: vec![hir::PlaceProjection::Field(left)],
            },
        )
        .is_none());
    }

    fn resolved(source: &str) -> hir::ResolvedProgram {
        let path = Path::new("resolved-evaluation.spx");
        let program = parse(source, path).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            !diagnostics.iter().any(|item| item.severity.is_error()),
            "source must verify before the resolved evaluator is called: {diagnostics:?}"
        );
        hir::resolve(&program).unwrap()
    }

    #[test]
    fn resolved_zero_arg_evaluation_returns_deterministic_i64_and_fuel_facts() {
        let program = resolved(
            "module test.resolved_return;\n\n@id(\"math.add\")\nfn add(left: i64, right: i64) -> i64 { left + right }\n\n@id(\"app.main\")\nfn main() -> i64 { add(19, 23) }\n",
        );
        let first = evaluate_resolved_zero_arg_i64(&program, "app.main", 1_000).unwrap();
        let second = evaluate_resolved_zero_arg_i64(&program, "app.main", 1_000).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.outcome, ResolvedEvaluationOutcome::ReturnedI64(42));
        assert!(first.steps_used > 0);
        assert_eq!(first.max_steps, 1_000);
    }

    #[test]
    fn resolved_zero_arg_evaluation_keeps_language_and_capacity_failures_distinct() {
        let failure = resolved(
            "module test.resolved_failure;\n\n@id(\"app.main\")\nfn main() -> i64 { 1 / 0 }\n",
        );
        let failure = evaluate_resolved_zero_arg_i64(&failure, "app.main", 100).unwrap();
        match failure.outcome {
            ResolvedEvaluationOutcome::LanguageFailure(status) => {
                assert_eq!(status, normalize_arithmetic(StatusCase::DivisionByZero));
            }
            other => panic!("expected language failure, found {other:?}"),
        }

        let fuel =
            resolved("module test.resolved_fuel;\n\n@id(\"app.main\")\nfn main() -> i64 { 42 }\n");
        let fuel = evaluate_resolved_zero_arg_i64(&fuel, "app.main", 1).unwrap();
        assert_eq!(fuel.outcome, ResolvedEvaluationOutcome::FuelExhausted);
        assert_eq!(fuel.steps_used, 1);

        let depth = resolved(
            "module test.resolved_depth;\n\n@id(\"test.recurse\")\nfn recurse() -> i64 { recurse() + 1 }\n\n@id(\"app.main\")\nfn main() -> i64 { recurse() }\n",
        );
        let depth = evaluate_resolved_zero_arg_i64(&depth, "app.main", MAX_STEPS_LIMIT).unwrap();
        assert_eq!(depth.outcome, ResolvedEvaluationOutcome::CallDepthExceeded);
        assert!(depth.steps_used < depth.max_steps);
    }

    #[test]
    fn resolved_zero_arg_evaluation_rejects_redirection_signature_and_budget_drift() {
        let program = resolved(
            "module test.resolved_reject;\n\n@id(\"test.other\")\nfn other() -> i64 { 0 }\n\n@id(\"app.main\")\nfn main() -> i64 { other() }\n",
        );
        assert_eq!(
            evaluate_resolved_zero_arg_i64(&program, "test.other", 100).unwrap_err()[0].code,
            "SPX-F102"
        );
        assert_eq!(
            evaluate_resolved_zero_arg_i64(&program, "app.main", 0).unwrap_err()[0].code,
            "SPX-F101"
        );

        let mut wrong_signature = resolved(
            "module test.resolved_signature;\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        wrong_signature
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "app.main")
            .unwrap()
            .return_type = ResolvedType::Bool;
        assert_eq!(
            evaluate_resolved_zero_arg_i64(&wrong_signature, "app.main", 100).unwrap_err()[0].code,
            "SPX-F102"
        );
    }

    #[test]
    fn resolved_zero_arg_evaluation_reports_impossible_post_validation_state_as_guard() {
        let mut program =
            resolved("module test.resolved_guard;\n\n@id(\"app.main\")\nfn main() -> i64 { 42 }\n");
        let entry = program
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "app.main")
            .unwrap();
        entry.body.kind = ResolvedExprKind::Bool(true);
        match evaluate_resolved_zero_arg_i64(&program, "app.main", 100) {
            Ok(outcome) => assert_eq!(
                outcome.outcome,
                ResolvedEvaluationOutcome::GuardError(
                    "zero-argument i64 entry returned a non-i64 value".to_owned()
                )
            ),
            Err(diagnostics) => assert!(
                diagnostics.iter().any(|d| d.code == "SPX-H006"),
                "expected H006 for inconsistent types, got {diagnostics:?}"
            ),
        }
    }

    #[test]
    fn owned_byte_variant_runtime_rejects_hostile_case_and_field_identities() {
        let program = resolved(include_str!("../tests/owned_byte_variant_v1_fixture.spx"));
        for mutate_field in [false, true] {
            let mut hostile = program.clone();
            let body = &mut hostile
                .functions
                .iter_mut()
                .find(|function| function.id.as_str() == "sum.make")
                .expect("fixture make function")
                .body;
            let ResolvedExprKind::Block {
                tail: constructor, ..
            } = &mut body.kind
            else {
                panic!("fixture make body must remain a block")
            };
            let ResolvedExprKind::ConstructVariant { case, fields, .. } = &mut constructor.kind
            else {
                panic!("fixture make body must construct the owned variant")
            };
            if mutate_field {
                fields[0].field = hir::DeclarationId::new("hostile.variant.field");
            } else {
                *case = hir::DeclarationId::new("hostile.variant.case");
            }
            let diagnostics =
                evaluate_resolved_zero_arg_i64(&hostile, "app.main", 10_000).unwrap_err();
            assert_eq!(diagnostics[0].code, "SPX-F102");
            assert!(diagnostics[0].message.contains(REASON_VARIANT_CONSTRUCTION));
        }

        let inspect = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == "sum.inspect")
            .expect("fixture inspect function");
        let parameter = &inspect.params[0];
        let ResolvedType::Nominal { declaration, .. } = &parameter.ty else {
            panic!("fixture inspect parameter must be the owned variant")
        };
        let admitted = admitted_resolved_functions(&program);
        for (case, fields) in [
            (
                hir::DeclarationId::new("hostile.variant.case"),
                FieldMap::new(),
            ),
            (hir::DeclarationId::new("sum.choice.data"), FieldMap::new()),
        ] {
            let mut evaluator = Evaluator {
                admitted: FunctionLookup::Borrowed(&admitted),
                closure_functions: closures::checked_functions(&program).unwrap(),
                declarations: &program.declarations,
                steps: 0,
                budget: 10_000,
                next_byte_allocation: 0,
                allocated_byte_payload: 0,
                partition: None,
                fused: Default::default(),
                box_live_allocations: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                utf8_materialization_budget: Utf8MaterializationBudget::UnlimitedLegacy,
                stdout_transcript: None,
                stderr_transcript: None,
                command_input: None,
                cancellation: PreparedCancellation::Never,
                trace_limit: 0,
                trace_events: Vec::new(),
                dropped_trace_events: 0,
                current_function: None,
                trace_identities: BTreeMap::new(),
                trace_phase: ResolvedTracePhase::Body,
                failure_detail: None,
                resumption: resumable::Resumption::Refused,
                semantic: Default::default(),
                in_contract: false,
                self_tail: Default::default(),
                string_appends: Default::default(),
                map_updates: Default::default(),
                nodes: Default::default(),
                frame_facts: Default::default(),
                checked_allocation: None,
                observer: None,
            };
            let outcome = evaluator.call_frame(
                inspect,
                vec![(
                    parameter.id.clone(),
                    Value::Variant(Arc::new(OwnedVariantValue {
                        ty: parameter.ty.clone(),
                        variant: declaration.clone(),
                        case,
                        fields,
                    })),
                )],
                0,
            );
            assert!(matches!(outcome, Err(Flow::Guard(_))));
        }
    }

    #[test]
    fn two_owned_generic_variant_runtime_rejects_hostile_carrier_and_case() {
        let program = resolved(
            r#"module test.two_owned_generic_variant_hostile;
@id("hostile.either") variant Either<T, U> {
  @id("hostile.either.left") Left {
    @id("hostile.either.left.value") value: T,
  },
  @id("hostile.either.right") Right {
    @id("hostile.either.right.value") value: U,
  },
}
@id("hostile.inspect")
fn inspect(value: borrow Either<Bytes, Bytes>) -> i64 {
  match borrow value {
    Either::Left { value: left_payload } =>
      if byte_len(bytes_as_slice(left_payload)) == 0usize { 1 } else { 2 },
    Either::Right { value: right_payload } =>
      if byte_len(bytes_as_slice(right_payload)) == 0usize { 3 } else { 4 },
  }
}
@id("app.main") fn main() -> i64 { 42 }
"#,
        );
        let inspect = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == "hostile.inspect")
            .unwrap();
        let parameter = &inspect.params[0];
        let ResolvedType::Nominal { declaration, .. } = &parameter.ty else {
            panic!("hostile fixture parameter must be nominal")
        };
        let admitted = admitted_resolved_functions(&program);
        for (ty, case) in [
            (
                parameter.ty.clone(),
                hir::DeclarationId::new("hostile.unknown-case"),
            ),
            (
                ResolvedType::Nominal {
                    declaration: declaration.clone(),
                    arguments: vec![ResolvedType::Bytes, ResolvedType::I64],
                },
                hir::DeclarationId::new("hostile.either.left"),
            ),
        ] {
            let mut evaluator = Evaluator {
                admitted: FunctionLookup::Borrowed(&admitted),
                closure_functions: closures::checked_functions(&program).unwrap(),
                declarations: &program.declarations,
                steps: 0,
                budget: 10_000,
                next_byte_allocation: 0,
                allocated_byte_payload: 0,
                partition: None,
                fused: Default::default(),
                box_live_allocations: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                utf8_materialization_budget: Utf8MaterializationBudget::UnlimitedLegacy,
                stdout_transcript: None,
                stderr_transcript: None,
                command_input: None,
                cancellation: PreparedCancellation::Never,
                trace_limit: 0,
                trace_events: Vec::new(),
                dropped_trace_events: 0,
                current_function: None,
                trace_identities: BTreeMap::new(),
                trace_phase: ResolvedTracePhase::Body,
                failure_detail: None,
                resumption: resumable::Resumption::Refused,
                semantic: Default::default(),
                in_contract: false,
                self_tail: Default::default(),
                string_appends: Default::default(),
                map_updates: Default::default(),
                nodes: Default::default(),
                frame_facts: Default::default(),
                checked_allocation: None,
                observer: None,
            };
            let outcome = evaluator.call_frame(
                inspect,
                vec![(
                    parameter.id.clone(),
                    Value::Variant(Arc::new(OwnedVariantValue {
                        ty,
                        variant: declaration.clone(),
                        case,
                        fields: FieldMap::new(),
                    })),
                )],
                0,
            );
            assert!(matches!(outcome, Err(Flow::Guard(_))));
        }
    }

    #[test]
    fn options_reject_out_of_bounds_values() {
        assert!(InterpreterOptions::new(512, DEFAULT_MAX_STEPS).is_err());
        assert!(
            InterpreterOptions::new(graph::MAX_AGENT_CONTEXT_BYTES + 1, DEFAULT_MAX_STEPS).is_err()
        );
        assert!(InterpreterOptions::new(graph::MIN_AGENT_CONTEXT_BYTES, 1).is_ok());
        let defaults = InterpreterOptions::default();
        assert_eq!(defaults.max_bytes, DEFAULT_MAX_BYTES);
        assert_eq!(defaults.max_steps, DEFAULT_MAX_STEPS);
        assert!(InterpreterOptions::new(65536, 0).is_err());
        assert!(InterpreterOptions::new(65536, MAX_STEPS_LIMIT).is_ok());
    }

    fn literal(text: &str) -> ArgumentValue {
        parse_argument(text).expect(text)
    }

    #[test]
    fn argument_literals_are_canonical() {
        assert_eq!(literal("true"), ArgumentValue::Bool(true));
        assert_eq!(literal("false"), ArgumentValue::Bool(false));
        assert_eq!(literal("0"), ArgumentValue::Int(0));
        assert_eq!(literal("-0"), ArgumentValue::Int(0));
        assert_eq!(
            literal("-9223372036854775808"),
            ArgumentValue::Int(i64::MIN)
        );
        assert_eq!(literal("9223372036854775807"), ArgumentValue::Int(i64::MAX));
        for hostile in [
            "",
            "+1",
            "007",
            "0x10",
            "1_000",
            "trueish",
            "-",
            "9223372036854775808",
            "TRUE",
            " false",
            "false ",
            "\u{0661}\u{0662}",
        ] {
            assert!(parse_argument(hostile).is_err(), "{hostile}");
        }
    }

    #[test]
    fn widened_scalar_literals_are_canonical() {
        // Suffixed integers mirror the language lexer: only `i32` and `u8`.
        assert_eq!(literal("7i32"), ArgumentValue::Int32(7));
        assert_eq!(literal("-2147483648i32"), ArgumentValue::Int32(i32::MIN));
        assert_eq!(literal("2147483647i32"), ArgumentValue::Int32(i32::MAX));
        assert_eq!(literal("200u8"), ArgumentValue::Uint8(200));
        assert_eq!(literal("255u8"), ArgumentValue::Uint8(u8::MAX));
        for hostile in [
            "7i64",
            "7u16",
            "2147483648i32",
            "-2147483649i32",
            "256u8",
            "-1u8",
            "007i32",
            "0u8x",
            "7 i32",
        ] {
            assert!(parse_argument(hostile).is_err(), "{hostile}");
        }

        // Floats follow the language grammar: required fraction, optional
        // exponent, optional `f32`/`f64` suffix, finite values only.
        assert_eq!(literal("1.5"), ArgumentValue::Float64(1.5));
        match literal("-0.0") {
            ArgumentValue::Float64(value) => {
                assert!(value.is_sign_negative());
                assert_eq!(value, 0.0f64);
            }
            other => panic!("-0.0 parsed as {other:?}"),
        }
        assert_eq!(literal("2.5e-3"), ArgumentValue::Float64(2.5e-3));
        assert_eq!(literal("1.0f64"), ArgumentValue::Float64(1.0));
        match literal("0.25f32") {
            ArgumentValue::Float32(value) => assert_eq!(value, 0.25f32),
            other => panic!("0.25f32 parsed as {other:?}"),
        }
        // An f32 literal rounds once in f32 precision.
        match literal("0.1f32") {
            ArgumentValue::Float32(value) => assert_eq!(value.to_bits(), 0.1f32.to_bits()),
            other => panic!("0.1f32 parsed as {other:?}"),
        }
        for hostile in [
            "inf", "-inf", "nan", "1.", ".5", "1e5", "1.5x", "1.5e", "1.5e+", "1.0e9999", "00.5",
            "1.5f32x", "1.5.6",
        ] {
            assert!(parse_argument(hostile).is_err(), "{hostile}");
        }

        // Chars use the language escape vocabulary.
        assert_eq!(literal("'a'"), ArgumentValue::Char('a' as u32));
        assert_eq!(literal("'\\n'"), ArgumentValue::Char('\n' as u32));
        assert_eq!(literal("'\\0'"), ArgumentValue::Char('\0' as u32));
        assert_eq!(literal("'\\\\'"), ArgumentValue::Char('\\' as u32));
        assert_eq!(literal("'\\''"), ArgumentValue::Char('\'' as u32));
        assert_eq!(literal("'\\u{2603}'"), ArgumentValue::Char(0x2603));
        for hostile in [
            "''",
            "'ab'",
            "'a",
            "a'",
            "'\\x41'",
            "'\\u{}'",
            "'\\u{110000}'",
            "'\\u{d800}'",
            "'\\u{1234567}'",
            "'",
            "'\\q'",
        ] {
            assert!(parse_argument(hostile).is_err(), "{hostile}");
        }
    }

    #[test]
    fn widened_scalar_renderings_are_canonical_and_replayable() {
        let cases = [
            (ArgumentValue::Int(-22), ("i64", "-22")),
            (ArgumentValue::Int32(-7), ("i32", "-7i32")),
            (ArgumentValue::Uint8(255), ("u8", "255u8")),
            (ArgumentValue::Bool(true), ("bool", "true")),
        ];
        for (value, (type_text, rendered)) in cases {
            assert_eq!(value.type_text(), type_text);
            assert_eq!(value.render(), rendered);
            assert!(canonical_scalar_value_matches(type_text, &value.render()));
        }
        // Char rendering is the canonical language literal and replays.
        let snowman = ArgumentValue::Char(0x2603);
        assert_eq!(snowman.type_text(), "char");
        assert_eq!(snowman.render(), "'\\u{2603}'");
        assert!(canonical_scalar_value_matches("char", "'\\u{2603}'"));
        assert!(canonical_scalar_value_matches("char", "'a'"));
        assert!(!canonical_scalar_value_matches("char", "'\\u{61}'"));
        // Float rendering is the exact big-endian bit pattern.
        assert_eq!(
            ArgumentValue::Float64(-2.5).render(),
            format!("{:016x}", (-2.5f64).to_bits())
        );
        assert_eq!(
            ArgumentValue::Float32(2.0).render(),
            format!("{:08x}", 2.0f32.to_bits())
        );
        assert!(canonical_scalar_value_matches(
            "f64",
            &ArgumentValue::Float64(f64::INFINITY).render()
        ));
        assert!(canonical_scalar_value_matches(
            "f32",
            &ArgumentValue::Float32(f32::NAN).render()
        ));
        assert!(!canonical_scalar_value_matches("f32", "4000000"));
        assert!(!canonical_scalar_value_matches("f64", "40000000000000G0"));
    }

    #[test]
    fn arithmetic_status_table_matches_the_compiler_v1_codes() {
        let cases = [
            (StatusCase::AddOverflow, 1),
            (StatusCase::SubOverflow, 2),
            (StatusCase::MulOverflow, 3),
            (StatusCase::DivisionByZero, 4),
            (StatusCase::DivisionOverflow, 5),
            (StatusCase::RemainderByZero, 6),
            (StatusCase::RemainderOverflow, 7),
            (StatusCase::NegationOverflow, 8),
        ];
        for (case, code) in cases {
            assert_eq!(status_case_from_code(code), Some(case));
            assert_eq!(status_case_from_code(case.code()), Some(case));
            assert_eq!(normalize_arithmetic(case).code(), code);
        }
        assert_eq!(status_case_from_code(0), None);
        assert_eq!(status_case_from_code(9), None);
    }

    #[test]
    fn checked_semantics_match_the_native_helpers_exactly() {
        use crate::conformance::StatusClass;
        // i64 boundaries.
        match combine(BinaryOp::Add, Value::Int(i64::MAX), Value::Int(1)) {
            Some(Err(status)) => {
                assert_eq!(status.code(), StatusCase::AddOverflow.code());
                assert_eq!(status.class(), StatusClass::Arithmetic);
            }
            other => panic!("expected overflow status, found {other:?}"),
        }
        assert!(matches!(
            combine(BinaryOp::Div, Value::Int(-5), Value::Int(0)),
            Some(Err(_))
        ));
        assert_eq!(
            combine(BinaryOp::Div, Value::Int(i64::MIN), Value::Int(-1)),
            Some(Err(normalize_arithmetic(StatusCase::DivisionOverflow)))
        );
        assert_eq!(
            combine(BinaryOp::Rem, Value::Int(i64::MIN), Value::Int(-1)),
            Some(Err(normalize_arithmetic(StatusCase::RemainderOverflow)))
        );
        assert_eq!(
            combine(BinaryOp::Div, Value::Int(-7), Value::Int(2)),
            Some(Ok(Value::Int(-3)))
        );
        assert_eq!(
            combine(BinaryOp::Rem, Value::Int(-7), Value::Int(2)),
            Some(Ok(Value::Int(-1)))
        );

        // u8 and i32 range checks select the same stable statuses.
        assert_eq!(
            combine(BinaryOp::Add, Value::Uint8(250), Value::Uint8(10)),
            Some(Err(normalize_arithmetic(StatusCase::AddOverflow)))
        );
        assert_eq!(
            combine(BinaryOp::Mul, Value::Int32(100_000), Value::Int32(100_000)),
            Some(Err(normalize_arithmetic(StatusCase::MulOverflow)))
        );

        // IEEE-754 comparisons stay total; NaN is unordered everywhere.
        let nan = f64::NAN;
        assert_eq!(
            combine(BinaryOp::Lt, Value::Float64(nan), Value::Float64(1.0)),
            Some(Ok(Value::Bool(false)))
        );
        assert_eq!(
            combine(BinaryOp::Ne, Value::Float64(nan), Value::Float64(nan)),
            Some(Ok(Value::Bool(true)))
        );
        assert_eq!(
            combine(BinaryOp::Eq, Value::Float64(0.0), Value::Float64(-0.0)),
            Some(Ok(Value::Bool(true)))
        );

        // Lazy operators never reach typed combination; ill-typed pairs fail.
        assert_eq!(
            combine(BinaryOp::And, Value::Bool(true), Value::Bool(false)),
            None
        );
        assert_eq!(
            combine(BinaryOp::Add, Value::Bool(true), Value::Int(1)),
            None
        );
    }

    #[test]
    fn domain_digest_is_domain_separated() {
        assert_ne!(
            domain_digest(SOURCE_DIGEST_DOMAIN, b"abc"),
            domain_digest(PAYLOAD_DIGEST_DOMAIN, b"abc")
        );
        assert_eq!(
            domain_digest(SOURCE_DIGEST_DOMAIN, b"abc"),
            domain_digest(SOURCE_DIGEST_DOMAIN, b"abc")
        );
    }

    #[test]
    fn borrowed_str_clones_preserve_invocation_root_and_shared_evidence() {
        let root = ValueId::intrinsic_parameter("test.borrowed.root", 0);
        let original = Value::BorrowedStr(BorrowedStrValue {
            invocation_root: root.clone().into(),
            bytes: Arc::<[u8]>::from("aé\0z".as_bytes()).into(),
        });
        let Value::BorrowedStr(value) = &original else {
            unreachable!("constructed borrowed string value")
        };
        let forwarded = Value::BorrowedStr(value.clone());
        let (Value::BorrowedStr(original), Value::BorrowedStr(forwarded)) = (original, forwarded)
        else {
            panic!("borrowed values retain their distinct runtime form")
        };
        assert_eq!(
            original.invocation_root,
            BorrowedRoot::Invocation(root.clone())
        );
        assert_eq!(forwarded.invocation_root, BorrowedRoot::Invocation(root));
        let (Utf8Backing::Invocation(left), Utf8Backing::Invocation(right)) =
            (&original.bytes, &forwarded.bytes)
        else {
            panic!("foreign input keeps its invocation backing")
        };
        assert!(Arc::ptr_eq(left, right));
    }

    #[test]
    fn owned_utf8_budget_is_cumulative_atomic_and_exact_at_both_fixed_caps() {
        let mut bytes = Utf8MaterializationBudget::fixed();
        bytes
            .charge(MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES as usize)
            .unwrap();
        assert_eq!(bytes.usage(), (1, MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES));
        assert!(matches!(
            bytes.charge(1),
            Err(Flow::Utf8MaterializationLimitExceeded {
                attempted_materializations: 2,
                attempted_bytes,
            }) if attempted_bytes == MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES + 1
        ));
        assert_eq!(
            bytes.usage(),
            (1, MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES),
            "a rejected precharge must not mutate either cumulative counter"
        );

        let mut allocations = Utf8MaterializationBudget::fixed();
        for _ in 0..MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS {
            allocations.charge(0).unwrap();
        }
        assert_eq!(allocations.usage(), (MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS, 0));
        assert!(matches!(
            allocations.charge(0),
            Err(Flow::Utf8MaterializationLimitExceeded {
                attempted_materializations,
                attempted_bytes: 0,
            }) if attempted_materializations == MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS + 1
        ));
        assert_eq!(allocations.usage(), (MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS, 0));
    }

    #[test]
    fn owned_utf8_intrinsics_precharge_before_result_allocation_and_legacy_is_unlimited() {
        let concat = resolved(
            "module test.utf8_concat;\n\n@id(\"text.concat\")\nfn concat() -> string { string_concat(\"a\", \"b\") }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let entry = concat
            .functions
            .iter()
            .find(|function| function.id.as_str() == "text.concat")
            .unwrap();
        let admitted = concat
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        let (outcome, _, _, usage) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &concat,
            100,
            false,
            Utf8MaterializationBudget::Fixed {
                used_materializations: 0,
                used_bytes: MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES - 3,
            },
        );
        assert!(matches!(
            outcome,
            Err(Flow::Utf8MaterializationLimitExceeded {
                attempted_materializations: 3,
                attempted_bytes,
            }) if attempted_bytes == MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES + 1
        ));
        assert_eq!(
            usage,
            (2, MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES - 1),
            "the rejected concat result must not mutate the accepted literal charges"
        );

        let from_char = resolved(
            "module test.utf8_char;\n\n@id(\"text.char\")\nfn text() -> string { string_from_char('\\u{1f600}') }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let entry = from_char
            .functions
            .iter()
            .find(|function| function.id.as_str() == "text.char")
            .unwrap();
        let admitted = from_char
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        let (outcome, _, _, usage) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &from_char,
            100,
            false,
            Utf8MaterializationBudget::Fixed {
                used_materializations: 0,
                used_bytes: MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES - 3,
            },
        );
        assert!(matches!(
            outcome,
            Err(Flow::Utf8MaterializationLimitExceeded {
                attempted_materializations: 1,
                attempted_bytes,
            }) if attempted_bytes == MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES + 1
        ));
        assert_eq!(usage, (0, MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES - 3));

        let mut legacy = Utf8MaterializationBudget::UnlimitedLegacy;
        for _ in 0..=MAX_OWNED_UTF8_LOGICAL_ALLOCATIONS {
            legacy.charge(usize::MAX).unwrap();
        }
        assert_eq!(legacy.usage(), (0, 0));
    }

    #[test]
    fn owned_utf8_primitive_replays_descriptor_parameter_and_result_facts() {
        const SHA: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
        let original = resolved(
            "module test.utf8_descriptor;\n\n@id(\"api.value\")\nfn value(input: i64) -> i64 { input }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let descriptor = crate::project::derive_public_api_descriptor(
            &original,
            &["api.value".to_owned()],
            crate::project::PublicApiSubject {
                project_schema: crate::project::PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
                project_revision: SHA,
                workspace_revision: SHA,
                project_graph_digest: SHA,
            },
        )
        .unwrap();
        let export = &descriptor.exports()[0];

        let parameter_drift = resolved(
            "module test.utf8_descriptor;\n\n@id(\"api.value\")\nfn value(changed: i64) -> i64 { changed }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let diagnostics = evaluate_resolved_owned_utf8_api(
            &parameter_drift,
            export,
            &[PublicApiArgument::I64(1)],
            100,
        )
        .unwrap_err();
        assert_eq!(diagnostics[0].code, "SPX-F102");
        assert!(diagnostics[0].message.contains("parameter 0 disagrees"));

        let result_drift = resolved(
            "module test.utf8_descriptor;\n\n@id(\"api.value\")\nfn value(input: i64) -> bool { input == 0 }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let diagnostics = evaluate_resolved_owned_utf8_api(
            &result_drift,
            export,
            &[PublicApiArgument::I64(1)],
            100,
        )
        .unwrap_err();
        assert_eq!(diagnostics[0].code, "SPX-F102");
        assert!(diagnostics[0].message.contains("result disagrees"));

        let closure_drift = resolved(
            "module test.utf8_descriptor;\n\n@id(\"api.value\")\nfn value(input: i64) -> i64 { if string_is_empty(\"\") { input } else { input } }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let diagnostics = evaluate_resolved_owned_utf8_api(
            &closure_drift,
            export,
            &[PublicApiArgument::I64(1)],
            100,
        )
        .unwrap_err();
        assert_eq!(diagnostics[0].code, "SPX-F102");
        assert!(diagnostics[0].message.contains("failed replay"));
    }

    #[test]
    fn owned_utf8_literal_place_clone_call_transfer_and_host_copy_are_exact() {
        let place = resolved(
            "module test.utf8_place;\n\n@id(\"text.place\")\nfn text() -> string { let value = \"x\"; value }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let entry = place
            .functions
            .iter()
            .find(|function| function.id.as_str() == "text.place")
            .unwrap();
        let admitted = place
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        let (outcome, _, _, usage) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &place,
            100,
            false,
            Utf8MaterializationBudget::fixed(),
        );
        assert_eq!(outcome.unwrap(), Value::String("x".to_owned()));
        assert_eq!(
            usage,
            (2, 2),
            "literal and preserving place clone charge once each"
        );

        let transfer = resolved(
            "module test.utf8_transfer;\n\nfn helper() -> string { \"x\" }\n\n@id(\"text.transfer\")\nfn text() -> string { helper() }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
        );
        let entry = transfer
            .functions
            .iter()
            .find(|function| function.id.as_str() == "text.transfer")
            .unwrap();
        let admitted = transfer
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect::<BTreeMap<_, _>>();
        for _ in 0..2 {
            let (outcome, _, _, usage) = evaluate_resolved_entry_with_utf8_budget(
                entry,
                &[],
                &admitted,
                &transfer,
                100,
                false,
                Utf8MaterializationBudget::fixed(),
            );
            assert_eq!(outcome.unwrap(), Value::String("x".to_owned()));
            assert_eq!(
                usage,
                (1, 1),
                "callee result transfer and repeated invocations must not clone or retain quota"
            );
        }

        let exact = "x".repeat(crate::project::MAX_PUBLIC_API_OWNED_OUTPUT_BYTES);
        let mut events = Vec::new();
        let output = copy_out_owned_utf8_api(
            Value::String(exact.clone()),
            &ResolvedType::String,
            &mut events,
        )
        .unwrap();
        assert_eq!(output, OwnedUtf8ApiValue::Utf8(exact));
        assert_eq!(events, [OwnedUtf8SettlementEvent::CopyOutAndSettleUtf8]);

        let oversize = "x".repeat(crate::project::MAX_PUBLIC_API_OWNED_OUTPUT_BYTES + 1);
        let mut events = Vec::new();
        assert_eq!(
            copy_out_owned_utf8_api(Value::String(oversize), &ResolvedType::String, &mut events,),
            Err("owned UTF-8 API String result exceeds the public output bound")
        );
        assert!(events.is_empty(), "rejected host copy-out cannot settle");
    }

    #[test]
    fn owned_utf8_primitive_reports_exact_attempted_and_committed_byte_quota() {
        const SHA: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
        fn program(length: usize) -> hir::ResolvedProgram {
            let literal = "x".repeat(length);
            resolved(&format!(
                "module test.utf8_quota;\n\n@id(\"api.text\")\nfn text() -> string {{ \"{literal}\" }}\n\n@id(\"app.main\")\nfn main() -> i64 {{ 0 }}\n"
            ))
        }
        fn export(program: &hir::ResolvedProgram) -> crate::project::PublicApiDescriptor {
            crate::project::derive_public_api_descriptor(
                program,
                &["api.text".to_owned()],
                crate::project::PublicApiSubject {
                    project_schema: crate::project::PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
                    project_revision: SHA,
                    workspace_revision: SHA,
                    project_graph_digest: SHA,
                },
            )
            .unwrap()
        }

        let exact = program(MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES as usize);
        let descriptor = export(&exact);
        let evaluation = evaluate_resolved_owned_utf8_api(
            &exact,
            &descriptor.exports()[0],
            &[],
            MAX_STEPS_LIMIT,
        )
        .unwrap();
        assert!(matches!(
            evaluation.outcome,
            OwnedUtf8ApiEvaluationOutcome::Returned(OwnedUtf8ApiValue::Utf8(ref value))
                if value.len() as u64 == MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES
        ));
        assert_eq!(evaluation.utf8_materializations_used, 1);
        assert_eq!(
            evaluation.utf8_bytes_used,
            MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES
        );
        assert_eq!(
            evaluation.settlement_events,
            [OwnedUtf8SettlementEvent::CopyOutAndSettleUtf8]
        );

        let oversize = program((MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES + 1) as usize);
        let descriptor = export(&oversize);
        let evaluation = evaluate_resolved_owned_utf8_api(
            &oversize,
            &descriptor.exports()[0],
            &[],
            MAX_STEPS_LIMIT,
        )
        .unwrap();
        assert_eq!(
            evaluation.outcome,
            OwnedUtf8ApiEvaluationOutcome::Utf8MaterializationLimitExceeded {
                attempted_materializations: 1,
                attempted_bytes: MAX_OWNED_UTF8_LOGICAL_ALLOCATION_BYTES + 1,
            }
        );
        assert_eq!(evaluation.utf8_materializations_used, 0);
        assert_eq!(evaluation.utf8_bytes_used, 0);
        assert!(evaluation.settlement_events.is_empty());
    }
}
