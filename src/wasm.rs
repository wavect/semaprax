use crate::ast::{BinaryOp, Program, UnaryOp};
use crate::command_io_ops::CommandOperationProfile;
use crate::diagnostic::{quote_json, Diagnostic};
use crate::graph;
use crate::hir::{
    self, DeclarationId, FunctionExecutionId, IdentityOrigin, ResolvedExpr, ResolvedExprKind,
    ResolvedProgram, ResolvedStatement, ResolvedType, ResolvedTypeDeclarationKind, ValueId,
};
use crate::variant_layout::{VariantLayoutCache, VariantTarget};
use arithmetic::{contains_u8_arithmetic, contains_usize_arithmetic, needs_i32_wide_scratch};
use same_file::Handle;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
mod aggregate;
mod arithmetic;
mod checked_i64;
mod command_io;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod component_status;
mod data_exports;
pub(crate) mod declared_io;
pub(crate) mod environment_io;
mod filesystem_ops;
mod filesystem_v2;
mod filesystem_v3;
mod function_value;
#[cfg(test)]
mod fused_row_host;
/// Versioned `fused-construction-v1` source-only Core-Wasm package adapter.
mod fused_source_package;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod generic_function_component_v9;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod generic_record_component_v7;
mod host_output;
mod http_io;
mod input_web;
pub mod internal_strings;
mod legacy_web_output;
mod line_command_io;
mod live_entries;
pub(crate) use live_entries::live_vec_bound;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod nested_record_component_v6;
mod network_io;
pub(crate) mod numeric_conversions;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod option_propagation_component_v10;
#[doc(hidden)]
pub mod output_parent;
mod owned;
mod owned_data_exports;
mod owned_data_public;
mod owned_vec_web;
pub(crate) mod partition_package;
pub(crate) mod print_calls;
mod printing_web;
pub(crate) mod process_io;
mod public_generic_provider;
mod ranges;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod record_pattern_component_v8;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod result_component_v3;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod scalar_algebra_component_v5;
mod scalar_exports;
/// Selected `FusedConstructionV1` executor; default admission stays closed.
mod selected_fused;
/// Ordinary shared-owner Bytes consumer closure; producer admission closed.
mod shared_owner;
#[allow(
    unused_imports,
    reason = "consumed by the crate-private fused_source facade"
)]
pub(crate) use fused_source_package::{emit_fused_source_package, publish_fused_source_package};
pub(crate) mod stream_command;
mod string_ops_v2_use;
use string_ops_v2_use::{program_uses_numeric_text, program_uses_string_ops_v2};
mod borrowed_equality;
/// Call-depth admission for the legacy scalar-core emitter (#293 P2-2).
mod scalar_call_admission;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
mod source_result_component_v4;
mod text_exports;
mod vec_ops;
/// Legacy Web import-inventory admission (refuses before output creation).
mod web_import_inventory;
/// Core Wasm call-depth admission (issue #293 P2-1): the sticky exported
/// marker a refused build sets.
pub(crate) use aggregate::call_admission::CALL_DEPTH_EXCEEDED_EXPORT;
/// Agent Stage Semantic Work v1 selection for one private stage build.
pub(crate) use aggregate::semantic_work::{
    with_semantic_metering, WasmSemanticMetering, EVENT_COUNT_EXPORT, EVENT_EXPORT_PREFIX,
    EVENT_OVERFLOW_EXPORT, EXHAUSTED_EXPORT, FUEL_USED_EXPORT, SEMANTIC_EVENT_CAPACITY,
    SEMANTIC_FUEL_STATUS,
};
pub(crate) use vec_ops::program_uses_vec;
pub(crate) use web_import_inventory::names as import_names;
mod box_ops;
pub(crate) use box_ops::program_uses_box;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use generic_function_component_v9::{
    emit_private_generic_function_core_v9,
    CANONICAL_EXPORTS as GENERIC_FUNCTION_COMPONENT_CANONICAL_EXPORTS_V9,
    SOURCE_V9 as GENERIC_FUNCTION_COMPONENT_SOURCE_V9,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use generic_record_component_v7::{
    emit_private_generic_record_core_v7,
    CANONICAL_EXPORTS as GENERIC_RECORD_COMPONENT_CANONICAL_EXPORTS_V7,
    SOURCE_V7 as GENERIC_RECORD_COMPONENT_SOURCE_V7,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use nested_record_component_v6::{
    emit_private_nested_record_core_v6,
    CANONICAL_EXPORT as NESTED_RECORD_COMPONENT_CANONICAL_EXPORT_V6,
    SOURCE_V6 as NESTED_RECORD_COMPONENT_SOURCE_V6,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use option_propagation_component_v10::{
    emit_private_option_propagation_core_v10,
    CANONICAL_EXPORT as OPTION_PROPAGATION_COMPONENT_CANONICAL_EXPORT_V10,
    SOURCE_V10 as OPTION_PROPAGATION_SOURCE_V10,
    STATUS_OUT_EXPORT as OPTION_PROPAGATION_COMPONENT_STATUS_OUT_EXPORT_V10,
};
pub use owned_data_public::{
    emit_resolved_module_with_flat_owned_record_exports,
    emit_resolved_module_with_nested_owned_record_exports,
    emit_resolved_module_with_owned_data_exports,
};
pub(crate) use public_generic_provider::{
    emit_component as emit_public_generic_wasm_component_v1,
    replay_component as replay_public_generic_wasm_component_v1,
};
pub use public_generic_provider::{
    BindingDigestSlotV1, PublicGenericWasmComponentArtifactV1, PublicGenericWasmProviderArtifactV1,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use record_pattern_component_v8::{
    emit_private_record_pattern_core_v8,
    CANONICAL_EXPORTS as RECORD_PATTERN_COMPONENT_CANONICAL_EXPORTS_V8,
    SOURCE_V8 as RECORD_PATTERN_COMPONENT_SOURCE_V8,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use result_component_v3::{
    emit_private_result_core_v3, CANONICAL_EXPORT as RESULT_COMPONENT_CANONICAL_EXPORT_V3,
    STATUS_OUT_EXPORT as RESULT_COMPONENT_STATUS_OUT_EXPORT_V3,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use scalar_algebra_component_v5::{
    emit_private_scalar_algebra_core_v5,
    CANONICAL_EXPORTS as SCALAR_ALGEBRA_COMPONENT_CANONICAL_EXPORTS_V5,
    SOURCE_V5 as SCALAR_ALGEBRA_COMPONENT_SOURCE_V5,
};
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) use source_result_component_v4::{
    emit_private_source_result_core_v4,
    CANONICAL_EXPORT as SOURCE_RESULT_COMPONENT_CANONICAL_EXPORT_V4,
    STATUS_OUT_EXPORT as SOURCE_RESULT_COMPONENT_STATUS_OUT_EXPORT_V4,
};
const I32: u8 = 0x7f;
const I64: u8 = 0x7e;
const F32: u8 = 0x7d;
const F64: u8 = 0x7c;
const SCALAR_IMPORT_COUNT: u32 = 7;
#[cfg(any(test, feature = "unstable-wit-component-harness"))]
pub(crate) fn require_component_source(
    program: &Program,
    source: &str,
    path: &str,
    mismatch: impl FnOnce() -> Diagnostic,
) -> Result<(), Diagnostic> {
    let expected = crate::parse(source, Path::new(path))?;
    if crate::format::canonical(program) != crate::format::canonical(&expected) {
        return Err(mismatch());
    }
    Ok(())
}

/// Host imports backing owned strings, appended after the scalar imports:
/// `spx_string_new`, `spx_string_eq`, `spx_string_clone`.
const STRING_IMPORT_COUNT: u32 = 3;
/// Linear-memory base offset for string literal bytes.
const STRING_DATA_BASE: u32 = 1024;
/// Fixed import indexes on the scalar-only string path (no owned adapters).
const STRING_IMPORT_BASE_NEW: u32 = 7;
const STRING_IMPORT_BASE_EQ: u32 = 8;
const STRING_IMPORT_BASE_CLONE: u32 = 9;
/// Host imports backing compiler-owned string operations, appended after the
/// base string imports only when a program reaches the operations so existing
/// modules keep their exact bytes: `spx_string_len`, `spx_string_concat`.
const STRING_OPS_IMPORT_COUNT: u32 = 2;
const STRING_OPS_IMPORT_BASE_LEN: u32 = 10;
const STRING_OPS_IMPORT_BASE_CONCAT: u32 = 11;
/// Host imports backing breadth-v2 compiler-owned string operations, emitted
/// as one group only when a program reaches a v2 operation: first-wave-only
/// modules keep their exact bytes, and the group's base index follows the
/// first wave so every admitted combination stays deterministic:
/// `spx_string_starts_with`, `spx_string_contains`, `spx_string_len_chars`,
/// `spx_string_from_char`.
const STRING_OPS_V2_IMPORT_COUNT: u32 = 4;
/// Optional numeric-to-text imports. Keeping these after all earlier groups
/// preserves every pre-existing module byte-for-byte.
const STRING_NUMERIC_TEXT_IMPORT_COUNT: u32 = 2;

/// Deterministic literal table shared by the data segment and expression
/// lowering; identical contents always map to one offset.
#[derive(Default)]
struct StringData {
    offsets: HashMap<String, u32>,
    bytes: Vec<u8>,
}

impl StringData {
    fn end(&self, additional: usize) -> Result<u32, Diagnostic> {
        self.bytes
            .len()
            .checked_add(additional)
            .and_then(|len| u32::try_from(len).ok())
            .and_then(|len| STRING_DATA_BASE.checked_add(len))
            .ok_or_else(|| Diagnostic::io("SPX-W116", "string literal table exceeds memory32"))
    }

    fn intern(&mut self, value: &str) -> Result<(), Diagnostic> {
        if self.offsets.contains_key(value) {
            return Ok(());
        }
        // Check the exclusive end before allocating or recording an offset.
        self.end(value.len())?;
        let offset = self.end(0)?;
        self.offsets.insert(value.to_owned(), offset);
        self.bytes.extend_from_slice(value.as_bytes());
        Ok(())
    }
}

#[test]
fn raw_literal_table_refuses_unrepresentable_ends_before_allocation() {
    let mut table = StringData::default();
    table.intern("é").unwrap();
    table.intern("é").unwrap();
    assert_eq!(table.end(0).unwrap(), STRING_DATA_BASE + 2);
    let available = (u32::MAX - STRING_DATA_BASE - 2) as usize;
    assert_eq!(table.end(available).unwrap(), u32::MAX);
    for extra in [available + 1, usize::MAX] {
        assert_eq!(table.end(extra).unwrap_err().code, "SPX-W116");
    }
}

/// Whether any resolved function admits an owned string in a signature,
/// body, or contract.
fn program_uses_strings(program: &ResolvedProgram) -> bool {
    // Keep the ordinary raw emitter's existing traversal unchanged. Web
    // publication separately checks materialized generic functions as well.
    functions_use_strings(program.functions.iter())
        || hir::owned_text_record::program_uses_strings(program)
}
/// The aggregate lowering also has the bodies of generic instances, whose text
/// needs the same imports, memory and literals.
fn aggregate_uses_strings(program: &ResolvedProgram) -> bool {
    program_uses_strings(program)
        || functions_use_strings(program.function_instances.iter().map(|item| &item.function))
}
fn functions_use_strings<'a>(
    functions: impl IntoIterator<Item = &'a hir::ResolvedFunction>,
) -> bool {
    let mut pending: Vec<&ResolvedExpr> = Vec::new();
    for function in functions {
        if matches!(function.return_type, ResolvedType::String)
            || function
                .params
                .iter()
                .any(|param| matches!(param.ty, ResolvedType::String))
        {
            return true;
        }
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if matches!(expression.ty, ResolvedType::String)
            || matches!(expression.kind, ResolvedExprKind::String(_))
        {
            return true;
        }
        match &expression.kind {
            ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ResolvedExprKind::Closure { captures, .. } => {
                pending.extend(captures.iter().map(|capture| &capture.value))
            }
            ResolvedExprKind::Call { args, .. }
            | ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args.iter()),
            ResolvedExprKind::Invoke { callable, args } => {
                pending.push(callable);
                pending.extend(args.iter());
            }
            ResolvedExprKind::NativeRustImportCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::HostCommandCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => pending.extend([source.as_ref(), start.as_ref(), end.as_ref()]),
            ResolvedExprKind::Unary { value, .. }
            | ResolvedExprKind::Try { operand: value, .. }
            | ResolvedExprKind::TryOption { operand: value, .. }
            | ResolvedExprKind::Project { base: value, .. }
            | ResolvedExprKind::Upcast { source: value }
            | ResolvedExprKind::Yield { request: value } => pending.push(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(left);
                pending.push(right);
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                for statement in statements {
                    for index in 0..statement.child_count() {
                        if let Some(child) = statement.child(index) {
                            pending.push(child);
                        }
                    }
                }
                pending.push(tail);
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(condition);
                pending.push(then_branch);
                pending.push(else_branch);
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. } => {
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard.as_ref());
                    }
                    pending.push(&arm.value);
                }
            }
            ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                pending.push(base);
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Place(_)
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::FunctionReference { .. } => {}
        }
    }
    false
}
/// Whether a cleanup releases `Bytes` or text. A function can own them through
/// a parameter that no expression names.
fn cleanup_releases_bytes(program: &ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|item| &item.function))
        .filter(|function| {
            // Few functions pass this, and an exit list can be very long.
            function.params.iter().any(|param| {
                crate::hir::resolved_type_contains_owned_bytes(program, &param.ty)
                    || crate::hir::variant_owns_string(program, &param.ty)
            })
        })
        .flat_map(|function| &function.cleanup_plan.exits)
        .flat_map(|exit| &exit.finalize_in_order)
        .any(|action| {
            matches!(
                action.lifecycle_id.as_str(),
                crate::cleanup::BYTES_DROP_LIFECYCLE_ID
                    | crate::cleanup::STRING_DROP_LIFECYCLE_ID
                    | crate::cleanup::VARIANT_DROP_LIFECYCLE_ID
            )
        })
}

fn program_uses_byte_data(program: &ResolvedProgram) -> bool {
    if crate::iterator_ops::resolved_program_uses_owned_iterator(program)
        || cleanup_releases_bytes(program)
    {
        return true;
    }
    let mut pending = Vec::new();
    for function in &program.functions {
        if matches!(
            function.return_type,
            ResolvedType::SliceU8 | ResolvedType::Bytes | ResolvedType::ArrayU8(_)
        ) || function.params.iter().any(|param| {
            matches!(
                param.ty,
                ResolvedType::SliceU8 | ResolvedType::Bytes | ResolvedType::ArrayU8(_)
            )
        }) {
            return true;
        }
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        // A record or variant value with a direct `Bytes` leaf needs the byte
        // runtime for its cleanup even when no expression is itself `Bytes`:
        // scope exit drops the payload through the `spx_bytes_drop` import.
        if matches!(
            expression.ty,
            ResolvedType::SliceU8 | ResolvedType::Bytes | ResolvedType::ArrayU8(_)
        ) || matches!(
            expression.kind,
            ResolvedExprKind::BorrowedUtf8Literal(_)
                | ResolvedExprKind::ArrayU8(_)
                | ResolvedExprKind::RepeatArrayU8 { .. }
                | ResolvedExprKind::BorrowPlace { .. }
        ) || crate::hir::yield_aggregate::has_bytes_leaf(&program.declarations, &expression.ty)
        {
            return true;
        }
        if let ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if crate::byte_ops::by_id(callee.as_str()).is_some()
                || matches!(
                    crate::str_ops::by_id(callee.as_str()),
                    Some(crate::str_ops::StrOp::ByteAt | crate::str_ops::StrOp::CharAt)
                )
            {
                return true;
            }
        }
        match &expression.kind {
            ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ResolvedExprKind::Closure { captures, .. } => {
                pending.extend(captures.iter().map(|capture| &capture.value))
            }
            ResolvedExprKind::Call { args, .. }
            | ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args),
            ResolvedExprKind::Invoke { callable, args } => {
                pending.push(callable);
                pending.extend(args);
            }
            ResolvedExprKind::NativeRustImportCall(call) => pending.extend(&call.args),
            ResolvedExprKind::HostCommandCall(call) => pending.extend(&call.args),
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => pending.extend([source.as_ref(), start.as_ref(), end.as_ref()]),
            ResolvedExprKind::Unary { value, .. }
            | ResolvedExprKind::Try { operand: value, .. }
            | ResolvedExprKind::TryOption { operand: value, .. }
            | ResolvedExprKind::Project { base: value, .. }
            | ResolvedExprKind::Upcast { source: value }
            | ResolvedExprKind::Yield { request: value } => pending.push(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(left);
                pending.push(right);
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                for statement in statements {
                    for index in 0..statement.child_count() {
                        if let Some(child) = statement.child(index) {
                            pending.push(child);
                        }
                    }
                }
                pending.push(tail);
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(condition);
                pending.push(then_branch);
                pending.push(else_branch);
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. } => {
                pending.extend(fields.iter().map(|field| &field.value))
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard);
                    }
                    pending.push(&arm.value);
                }
            }
            ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                pending.push(base);
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Place(_)
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::FunctionReference { .. } => {}
        }
    }
    false
}

/// Whether any resolved function body or contract calls a compiler-owned
/// string operation intrinsic.
fn program_uses_string_ops(program: &ResolvedProgram) -> bool {
    let mut pending: Vec<&ResolvedExpr> = Vec::new();
    for function in &program.functions {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if crate::string_ops::by_id(callee.as_str())
                .is_some_and(crate::string_ops::StringOp::touches_string)
            {
                return true;
            }
        }
        match &expression.kind {
            ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ResolvedExprKind::Closure { captures, .. } => {
                pending.extend(captures.iter().map(|capture| &capture.value))
            }
            ResolvedExprKind::Call { args, .. }
            | ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args.iter()),
            ResolvedExprKind::Invoke { callable, args } => {
                pending.push(callable);
                pending.extend(args.iter());
            }
            ResolvedExprKind::NativeRustImportCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::HostCommandCall(call) => pending.extend(call.args.iter()),
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => pending.extend([source.as_ref(), start.as_ref(), end.as_ref()]),
            ResolvedExprKind::Unary { value, .. }
            | ResolvedExprKind::Try { operand: value, .. }
            | ResolvedExprKind::TryOption { operand: value, .. }
            | ResolvedExprKind::Project { base: value, .. }
            | ResolvedExprKind::Upcast { source: value }
            | ResolvedExprKind::Yield { request: value } => pending.push(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(left);
                pending.push(right);
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                for statement in statements {
                    for index in 0..statement.child_count() {
                        if let Some(child) = statement.child(index) {
                            pending.push(child);
                        }
                    }
                }
                pending.push(tail);
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(condition);
                pending.push(then_branch);
                pending.push(else_branch);
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. } => {
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard.as_ref());
                    }
                    pending.push(&arm.value);
                }
            }
            ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                pending.push(base);
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Place(_)
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::FunctionReference { .. } => {}
        }
    }
    false
}

/// Collect every distinct literal in deterministic pre-order with offsets.
fn collect_string_data(program: &ResolvedProgram) -> Result<StringData, Diagnostic> {
    let mut data = StringData::default();
    let mut pending: Vec<&ResolvedExpr> = Vec::new();
    for function in &program.functions {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::String(value) = &expression.kind {
            data.intern(value)?;
        }
        // Reuse the same traversal shape as `program_uses_strings`, pushing
        // children in reverse so pre-order stays deterministic.
        match &expression.kind {
            ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
            ResolvedExprKind::Closure { captures, .. } => {
                for capture in captures.iter().rev() {
                    pending.push(&capture.value);
                }
            }
            ResolvedExprKind::Invoke { callable, args } => {
                for arg in args.iter().rev() {
                    pending.push(arg);
                }
                pending.push(callable);
            }
            ResolvedExprKind::Call { args, .. }
            | ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => {
                for arg in args.iter().rev() {
                    pending.push(arg);
                }
            }
            ResolvedExprKind::NativeRustImportCall(call) => {
                for arg in call.args.iter().rev() {
                    pending.push(arg);
                }
            }
            ResolvedExprKind::HostCommandCall(call) => {
                for arg in call.args.iter().rev() {
                    pending.push(arg);
                }
            }
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => {
                pending.push(end);
                pending.push(start);
                pending.push(source);
            }
            ResolvedExprKind::Unary { value, .. }
            | ResolvedExprKind::Try { operand: value, .. }
            | ResolvedExprKind::TryOption { operand: value, .. }
            | ResolvedExprKind::Project { base: value, .. }
            | ResolvedExprKind::Upcast { source: value }
            | ResolvedExprKind::Yield { request: value } => pending.push(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                pending.push(tail);
                for statement in statements.iter().rev() {
                    for index in (0..statement.child_count()).rev() {
                        if let Some(child) = statement.child(index) {
                            pending.push(child);
                        }
                    }
                }
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(else_branch);
                pending.push(then_branch);
                pending.push(condition);
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. } => {
                for field in fields.iter().rev() {
                    pending.push(&field.value);
                }
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                for arm in arms.iter().rev() {
                    if let Some(guard) = &arm.guard {
                        pending.push(guard.as_ref());
                    }
                    pending.push(&arm.value);
                }
                pending.push(scrutinee);
            }
            ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                for field in fields.iter().rev() {
                    pending.push(&field.value);
                }
                pending.push(base);
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Place(_)
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::FunctionReference { .. } => {}
        }
    }
    Ok(data)
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Signature {
    pub(super) params: Vec<u8>,
    pub(super) results: Vec<u8>,
}

#[derive(Default)]
struct LocalLayout<'a> {
    declarations: Vec<ResolvedType>,
    lets: HashMap<ValueId, u32>,
    /// Two reserved i64 scratch slots used by inline checked i32 arithmetic.
    wide_scratch: [u32; 2],
    /// Checked u8 arithmetic stages operands and results in two trailing
    /// scratch locals so the failure trap never taints live stack values.
    u8_scratch: Option<(u32, u32)>,
    /// Portable usize arithmetic stages two semantic-u64 operands without
    /// reinterpreting them as host- or pointer-width integers.
    usize_scratch: Option<(u32, u32)>,
    /// Checked i64 arithmetic computes its result inside the module.
    i64_scratch: Option<checked_i64::Scratch>,
    /// Refutable Match v1: one staging local per scalar match expression,
    /// keyed by expression identity. The scrutinee evaluates once here and
    /// every arm test re-reads it.
    match_scratch: HashMap<String, u32>,
    function_scratch: HashMap<String, u32>,
    function_tables: HashMap<DeclarationId, u32>,
    function_types: HashMap<String, u32>,
    /// Interned string literal offsets for the whole program, when strings
    /// are admitted at all.
    string_data: Option<&'a StringData>,
    /// Base import index of the breadth-v2 string operation group; only v2
    /// call sites consult it, so first-wave modules are unaffected.
    string_ops_v2_base: u32,
    /// Base import index of the numeric-text operation group.
    string_numeric_text_base: u32,
    /// Module-local helper indexes used only by the additive borrowed-text
    /// profile. Legacy modules leave this absent and retain exact bytes.
    text_intrinsics: Option<TextIntrinsicIndexes>,
    /// The print statements of a module without texts.
    prints: Option<&'a print_calls::Prints>,
}

#[derive(Clone, Copy)]
struct TextIntrinsicIndexes {
    starts_with: u32,
    contains: u32,
    equality: Option<u32>,
}

trait ByteOutput: std::ops::Deref<Target = [u8]> {
    fn push(&mut self, value: u8);
    fn extend_bytes(&mut self, values: &[u8]);
}

impl ByteOutput for Vec<u8> {
    fn push(&mut self, value: u8) {
        Vec::push(self, value);
    }
    fn extend_bytes(&mut self, values: &[u8]) {
        self.extend_from_slice(values);
    }
}

impl ByteOutput for crate::bounded_output::CappedVec {
    fn push(&mut self, value: u8) {
        self.push(value);
    }
    fn extend_bytes(&mut self, values: &[u8]) {
        self.extend_from_slice(values);
    }
}
pub fn emit_module(program: &Program) -> Result<Vec<u8>, Diagnostic> {
    reject_native_rust_imports(program)?;
    // SPX-AI-021 bounded owning closures: same pre-resolution substitution the
    // interpreter and native backend apply.
    let desugared = hir::closure::desugar_owning_closures(program);
    let resolved = hir::resolve(desugared.as_ref().unwrap_or(program)).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    emit_resolved_module(&resolved)
}

/// Test-only raw module for target-level transcript evidence. Production
/// consumers must use the trusted Project facade, which owns failure wiping.
#[cfg(test)]
pub(crate) fn emit_module_with_stdout_transcript(program: &Program) -> Result<Vec<u8>, Diagnostic> {
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    emit_resolved_module_with_stdout_transcript(&resolved)
}

/// Emit the bounded Public Scalar Export Profile v1 for the selected stable IDs.
///
/// Unlike the legacy web module, this profile exports only the selected scalar
/// adapters and deliberately omits `semaprax_main`.
pub fn emit_module_with_scalar_exports(
    program: &Program,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    emit_resolved_module_with_scalar_exports(&resolved, export_ids)
}

/// Emit the bounded Public Borrowed Text Export Profile v1 for selected
/// stable identities. Each borrowed `str` parameter expands to an exact
/// `(i32 pointer, i32 byte_length)` pair at the raw boundary; internally it
/// remains one packed i64 view.
pub fn emit_module_with_text_exports(
    program: &Program,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    emit_resolved_module_with_text_exports(&resolved, export_ids)
}

/// Emit the bounded Public Useful Data Export v1 profile for selected stable
/// identities. Every public parameter is an exact `borrow Slice<u8>` root and
/// expands to `(i32 scratch_offset, i32 byte_length)` at the raw boundary.
pub fn emit_module_with_byte_exports(
    program: &Program,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    emit_resolved_module_with_byte_exports(&resolved, export_ids)
}

/// Emit a WebAssembly core module from verified, identity-resolved HIR.
///
/// Most callers should use [`emit_module`], which resolves and verifies parsed
/// source first. This entry point exists for semantic consumers that already
/// hold HIR and keeps all backend lowering independent of source-level names.
pub fn emit_resolved_module(program: &ResolvedProgram) -> Result<Vec<u8>, Diagnostic> {
    emit_resolved_module_internal(program, &[], &[])
}

/// The bytes of [`emit_resolved_module`] for a program that another target
/// already validated completely. The receipt borrows the program, so it cannot
/// have changed since.
pub(crate) fn emit_validated_module(
    validated: &crate::call_index::OrdinaryValidatedProgram<'_>,
) -> Result<Vec<u8>, Diagnostic> {
    let static_text = validated.static_text();
    emit_for_runtime(validated.program(), &[], &[], false, static_text)
}

/// Emit the closed Core Wasm artifact for one already replayed
/// public-generic provider endpoint. This is intentionally separate from
/// legacy Web/public-export profiles: it neither relaxes their admission nor
/// changes their calling conventions.
pub fn emit_public_generic_wasm_provider_v1(
    program: &ResolvedProgram,
    endpoint: &crate::public_generic_abi::compiler_endpoint::AdmittedPublicGenericEndpointV1,
) -> Result<PublicGenericWasmProviderArtifactV1, Diagnostic> {
    public_generic_provider::emit(program, endpoint)
}

/// Test-only raw target projection; not a public semantic runtime API.
#[cfg(test)]
pub(crate) fn emit_resolved_module_with_stdout_transcript(
    program: &ResolvedProgram,
) -> Result<Vec<u8>, Diagnostic> {
    crate::host_io_ops::validate_stdout_profile_authority(program)?;
    aggregate::emit_stdout_transcript(program)
}

/// Emit the bounded Public Scalar Export Profile v1 from resolved HIR.
pub fn emit_resolved_module_with_scalar_exports(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    if hir::validate_with_static_text(program)? {
        return Err(crate::build_refusal::no_fixed_text(program));
    }
    aggregate::map_collections::validate_scalar_route(program)?;
    let plans = scalar_exports::prepare(program, export_ids)?;
    emit_resolved_module_internal(program, &plans, &[])
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PackageScalarExportFact {
    pub(crate) stable_id: String,
    pub(crate) wasm_export: String,
    pub(crate) parameters: Vec<&'static str>,
    pub(crate) result: &'static str,
}
pub(crate) fn emit_resolved_package_scalar_exports(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<(Vec<u8>, Vec<PackageScalarExportFact>), Diagnostic> {
    aggregate::map_collections::validate_scalar_route(program)?;
    let plans = scalar_exports::prepare(program, export_ids)?;
    let facts = plans
        .iter()
        .map(|plan| PackageScalarExportFact {
            stable_id: plan.stable_id.clone(),
            wasm_export: plan.wasm_export.clone(),
            parameters: plan.params.iter().map(|ty| ty.text()).collect(),
            result: plan.result.text(),
        })
        .collect();
    let wasm = emit_resolved_module_internal(program, &plans, &[])?;
    Ok((wasm, facts))
}

/// Emit Public Borrowed Text Export Profile v1 from resolved HIR.
pub fn emit_resolved_module_with_text_exports(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    if hir::validate_with_static_text(program)? {
        return Err(crate::build_refusal::no_fixed_text(program));
    }
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let plans = text_exports::prepare(program, export_ids)?;
    emit_resolved_module_internal(program, &[], &plans)
}

/// Emit Public Useful Data Export v1 from already validated resolved HIR.
/// The aggregate byte backend emits only selected raw adapters and the exact
/// public scratch metadata; internal functions remain unexported.
pub fn emit_resolved_module_with_byte_exports(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    if aggregate::program_uses_owned_buffer(program) {
        return Err(Diagnostic::io(
            "SPX-W115",
            "Owned Bounded Byte Buffer v1 is internal-only and has no public WebAssembly adapter",
        ));
    }
    let plans = data_exports::prepare(program, export_ids)?;
    aggregate::emit_byte_exports(program, &plans)
}

pub(crate) use aggregate::owned_arena_capacity;

/// Emit selected Useful Data wrappers plus success-only stdout transcript
/// exports from already validated resolved HIR.
pub(crate) fn emit_resolved_module_with_byte_exports_and_stdout_transcript(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let plans = data_exports::prepare_with_stdout_transcript(program, export_ids)?;
    aggregate::emit_byte_exports_with_stdout_transcript(program, &plans)
}

/// Emit the closed Useful Data Command v2 Wasm boundary. Unlike the frozen
/// v1 helper above, this authenticates the exact two-slice/bool command shape
/// through the target-neutral command plan shared with native projection.
pub(crate) fn emit_resolved_useful_data_command_v2(
    program: &ResolvedProgram,
    command_id: &str,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let plans = data_exports::prepare_command_v2(program, command_id)?;
    aggregate::emit_useful_data_command_v2(program, &plans)
}

/// Emit the additive Project-v6 Language Command I/O v1 boundary.
pub(crate) fn emit_resolved_language_command_io_v1(
    program: &ResolvedProgram,
    command_id: &str,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let plan = command_io::prepare(program, command_id, CommandOperationProfile::LanguageV1)?;
    aggregate::emit_language_command_io(program, &plan)
}

/// Emit the closed Language Network I/O v1 command module selected by a
/// Project profile. The resulting module still requires an explicit provider
/// for every network import.
pub(crate) fn emit_resolved_language_network_io_v1(
    program: &ResolvedProgram,
    command_id: &str,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    network_io::emit_resolved_language_network_io_v1(program, command_id)
}

/// Emit the closed HTTPS Client I/O v1 command module selected by Project
/// v13. The resulting module requires an explicit host implementation of the
/// single bounded HTTPS import.
pub(crate) fn emit_resolved_https_command_io_v1(
    program: &ResolvedProgram,
    command_id: &str,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    http_io::emit_resolved_https_command_io_v1(program, command_id)
}

pub use filesystem_ops::emit_resolved_filesystem_ops_v1;
pub use filesystem_v2::emit_resolved_filesystem_ops_v2;
pub use filesystem_v3::emit_resolved_filesystem_ops_v3;

/// Emit the additive Project-v7 line-command boundary. Admission remains in
/// the shared command profile; the backend adds range descriptors and the
/// independent command-output status marker only when those operations are
/// actually reachable, preserving Project-v6 bytes otherwise.
pub(crate) fn emit_resolved_line_command_io_v1(
    program: &ResolvedProgram,
    command_id: &str,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let plan = command_io::prepare(program, command_id, CommandOperationProfile::LineV1)?;
    aggregate::emit_language_command_io(program, &plan)
}
/// Emit a raw Line v1 command with invocation-local operation budgets.
/// The host must check the ordinary command status before exposing results.
/// The extra budget marker classifies a denied operation or unmet minimum.
pub fn emit_line_command_budget(
    program: &ResolvedProgram,
    command_id: &str,
    limits: &crate::hosted_interpreter::CommandEffectLimits,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let mut plan = command_io::prepare(program, command_id, CommandOperationProfile::LineV1)?;
    plan.set_invocation_limits(limits)?;
    aggregate::emit_language_command_io(program, &plan)
}

/// Emit a budgeted Line v1 command with settlement-time transcript rules.
/// The host must check both command and budget status before exposing output.
pub fn emit_line_command_policy(
    program: &ResolvedProgram,
    command_id: &str,
    limits: &crate::hosted_interpreter::CommandEffectLimits,
    policy: &crate::hosted_interpreter::HostedPublicationPolicy,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let mut plan = command_io::prepare(program, command_id, CommandOperationProfile::LineV1)?;
    plan.set_invocation_limits(limits)?;
    plan.publication_policy = Some(*policy);
    aggregate::emit_language_command_io(program, &plan)
}

pub(crate) use command_io::emit_declared_test;
pub use command_io::emit_line_command_frames;
pub use network_io::emit_language_network_io_v1;
fn emit_resolved_module_internal(
    program: &ResolvedProgram,
    scalar_exports: &[scalar_exports::ScalarExportPlan],
    text_exports: &[text_exports::TextExportPlan],
) -> Result<Vec<u8>, Diagnostic> {
    emit_for_runtime(program, scalar_exports, text_exports, false, None)
}

/// `checked` is the answer of a complete validation of this very borrow, or
/// `None` where this function must validate the program itself.
fn emit_for_runtime(
    program: &ResolvedProgram,
    scalar_exports: &[scalar_exports::ScalarExportPlan],
    text_exports: &[text_exports::TextExportPlan],
    web_package: bool,
    checked: Option<bool>,
) -> Result<Vec<u8>, Diagnostic> {
    let validate = || match checked {
        Some(static_utf8) => Ok(static_utf8),
        None => hir::validate_with_static_text(program),
    };
    let _scope = crate::program_scope::enter(program);
    aggregate::string_runtime::refuse_unimplemented_collections(program)?;
    let has_public_profile = !scalar_exports.is_empty() || !text_exports.is_empty();
    aggregate::node_ops::require_web_package(program, web_package && !has_public_profile)?;
    if aggregate::map_collections::uses(program) {
        let static_utf8 = validate()?;
        if static_utf8 && has_public_profile {
            return Err(crate::build_refusal::no_fixed_text(program));
        }
        aggregate::conversions::validate_public_profile(program, has_public_profile)?;
        crate::build_refusal::refuse_rust_imports(program, "SPX-W114", "WebAssembly")?;
        if !text_exports.is_empty() {
            return Err(Diagnostic::io(
                "SPX-W119",
                "map profile does not widen borrowed-text exports",
            ));
        }
        return if scalar_exports.is_empty() {
            aggregate::emit_with_static_text(program, static_utf8, web_package)
        } else {
            aggregate::emit_scalar_exports_with_static_text(program, scalar_exports, static_utf8)
        };
    }
    aggregate::conversions::validate_export_conversions(
        program,
        has_public_profile,
        !scalar_exports.is_empty() && text_exports.is_empty(),
    )?;
    let uses_list = crate::list_ops::resolved_program_uses_list(program);
    if uses_list && (!web_package || has_public_profile || aggregate::list_ops::is_closed(program))
    {
        return aggregate::list_ops::emit_closed_list(program, has_public_profile);
    }
    if !text_exports.is_empty() && aggregate::string_runtime::program_orders_views(program) {
        return Err(Diagnostic::io(
            "SPX-W119",
            "borrowed-text exports compare two `str` views with `==` and `!=` only",
        ));
    }
    if !scalar_exports.is_empty() && !text_exports.is_empty() {
        return Err(Diagnostic::io(
            "SPX-W119",
            "scalar-v1 and borrowed-text-v1 exports cannot share one module",
        ));
    }
    crate::build_refusal::refuse_rust_imports(program, "SPX-W114", "WebAssembly")?;
    let static_utf8 = validate()?;
    if static_utf8 && has_public_profile {
        return Err(crate::build_refusal::no_fixed_text(program));
    }
    // A scalar signature can hide an owned text accumulator. Use the same
    // shadow-stack cleanup and bounded byte arena as other Web text bodies.
    // The legacy core String imports have no implementation in this loader.
    if !scalar_exports.is_empty() && program.functions.iter().any(scalar_exports::builds_text) {
        return aggregate::emit_scalar_exports_with_static_text(
            program,
            scalar_exports,
            static_utf8,
        );
    }
    if hir::closure::requires_runtime_closures(program) {
        if !text_exports.is_empty() {
            return Err(Diagnostic::io(
                "SPX-W115",
                "closure modules do not widen text exports",
            ));
        }
        return if scalar_exports.is_empty() {
            aggregate::emit_with_static_text(program, static_utf8, web_package)
        } else {
            aggregate::emit_scalar_exports_with_static_text(program, scalar_exports, static_utf8)
        };
    }
    let concrete_variants = VariantLayoutCache::build(program, VariantTarget::Wasm32)?;
    let has_authored_aggregate = has_authored_aggregate(program);
    if static_utf8
        || has_authored_aggregate
        || !concrete_variants.is_empty()
        || uses_aggregate_operations(program)
        || uses_list
    {
        if has_public_profile {
            if !scalar_exports.is_empty()
                && text_exports.is_empty()
                && (has_authored_aggregate
                    || !concrete_variants.is_empty()
                    || aggregate::conversions::program_uses_float_conversion(program))
                && concrete_variants
                    .layouts()
                    .all(|layout| scalar_exports::internal_copy_variant(program, &layout.instance))
            {
                return aggregate::emit_scalar_exports_with_static_text(
                    program,
                    scalar_exports,
                    static_utf8,
                );
            }
            return Err(Diagnostic::io(
                "SPX-W115",
                "Public Scalar Export Profile v1 does not admit aggregate or variant lowering",
            ));
        }
        return aggregate::emit_with_static_text(program, static_utf8, web_package);
    }
    let owned_plans = owned::plan(program)?;
    if !has_public_profile && owned_plans.is_empty() && reads_borrowed_text(program) {
        return aggregate::emit_with_static_text(program, static_utf8, web_package);
    }
    if has_public_profile && !owned_plans.is_empty() {
        return Err(Diagnostic::io(
            "SPX-W115",
            "Public Scalar Export Profile v1 does not admit owned-resource adapters",
        ));
    }
    // A resource adapter does not reset the live-frame counter at its entry, so
    // it could not expire the site of an earlier refusal either.
    if crate::depth_site::active() && !owned_plans.is_empty() {
        return Err(Diagnostic::io(
            "SPX-W115",
            "call-depth sites do not admit owned-resource adapters",
        ));
    }
    // Owned strings lower through dedicated host imports; they are admitted
    // only on the scalar core path so import indexes stay deterministic.
    let uses_strings = program_uses_strings(program);
    if uses_strings && (!owned_plans.is_empty() || has_authored_aggregate) {
        return Err(Diagnostic::io(
            "SPX-W116",
            "string values are outside aggregate and resource WebAssembly lowering",
        ));
    }
    emit_scalar_module(
        program,
        scalar_exports,
        text_exports,
        owned_plans,
        uses_strings,
        None,
    )
}

/// The module of a program that [`emit_for_runtime`] or [`print_calls`] found to
/// need no aggregate lowering. `prints` adds the two print imports.
fn emit_scalar_module(
    program: &ResolvedProgram,
    scalar_exports: &[scalar_exports::ScalarExportPlan],
    text_exports: &[text_exports::TextExportPlan],
    owned_plans: Vec<owned::OwnedPlan>,
    uses_strings: bool,
    prints: Option<&print_calls::Prints>,
) -> Result<Vec<u8>, Diagnostic> {
    let has_public_profile = !scalar_exports.is_empty() || !text_exports.is_empty();
    let uses_string_ops = program_uses_string_ops(program);
    let uses_string_ops_v2 = program_uses_string_ops_v2(program);
    let uses_numeric_text = program_uses_numeric_text(program);
    let string_data = if uses_strings {
        collect_string_data(program)?
    } else {
        StringData::default()
    };
    let string_import_base = SCALAR_IMPORT_COUNT;
    let import_count = if owned_plans.is_empty() {
        SCALAR_IMPORT_COUNT
    } else {
        SCALAR_IMPORT_COUNT + owned::IMPORT_NAMES.len() as u32
    } + if uses_strings { STRING_IMPORT_COUNT } else { 0 }
        + if uses_string_ops {
            STRING_OPS_IMPORT_COUNT
        } else {
            0
        }
        + if uses_string_ops_v2 {
            STRING_OPS_V2_IMPORT_COUNT
        } else {
            0
        }
        + if uses_numeric_text {
            STRING_NUMERIC_TEXT_IMPORT_COUNT
        } else {
            0
        }
        + if prints.is_some() {
            print_calls::IMPORT_COUNT
        } else {
            0
        };
    let mut types = Vec::<Signature>::new();
    let mut type_indexes = HashMap::<Signature, u32>::new();
    // The v2 operation group's base index follows the first wave so every
    // admitted subset keeps deterministic, gap-free import indexes.
    let string_ops_v2_base = SCALAR_IMPORT_COUNT
        + if uses_strings { STRING_IMPORT_COUNT } else { 0 }
        + if uses_string_ops {
            STRING_OPS_IMPORT_COUNT
        } else {
            0
        };
    let string_numeric_text_base = string_ops_v2_base
        + if uses_string_ops_v2 {
            STRING_OPS_V2_IMPORT_COUNT
        } else {
            0
        };
    let binary_checked = intern_type(
        Signature {
            params: vec![I64, I64],
            results: vec![I64],
        },
        &mut types,
        &mut type_indexes,
    );
    let unary_checked = intern_type(
        Signature {
            params: vec![I64],
            results: vec![I64],
        },
        &mut types,
        &mut type_indexes,
    );
    let contract_fail = intern_type(
        Signature {
            params: vec![I32],
            results: vec![],
        },
        &mut types,
        &mut type_indexes,
    );
    let print_type = prints.map(|_| {
        intern_type(
            print_calls::Prints::signature(),
            &mut types,
            &mut type_indexes,
        )
    });
    let string_import_types = if uses_strings {
        Some((
            string_import_base,
            [
                // spx_string_new(ptr: i32, len: i32) -> handle: i64
                intern_type(
                    Signature {
                        params: vec![I32, I32],
                        results: vec![I64],
                    },
                    &mut types,
                    &mut type_indexes,
                ),
                // spx_string_eq(a: i64, b: i64) -> bool: i32
                intern_type(
                    Signature {
                        params: vec![I64, I64],
                        results: vec![I32],
                    },
                    &mut types,
                    &mut type_indexes,
                ),
                // spx_string_clone(handle: i64) -> handle: i64
                intern_type(
                    Signature {
                        params: vec![I64],
                        results: vec![I64],
                    },
                    &mut types,
                    &mut type_indexes,
                ),
            ],
        ))
    } else {
        None
    };
    let string_ops_import_types = if uses_string_ops {
        Some([
            // spx_string_len(handle: i64) -> byte length: i64
            intern_type(
                Signature {
                    params: vec![I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
            // spx_string_concat(a: i64, b: i64) -> joined handle: i64
            intern_type(
                Signature {
                    params: vec![I64, I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
        ])
    } else {
        None
    };
    let string_ops_v2_import_types = if uses_string_ops_v2 {
        Some([
            // spx_string_starts_with(value: i64, prefix: i64) -> bool: i32
            intern_type(
                Signature {
                    params: vec![I64, I64],
                    results: vec![I32],
                },
                &mut types,
                &mut type_indexes,
            ),
            // spx_string_contains(value: i64, needle: i64) -> bool: i32
            intern_type(
                Signature {
                    params: vec![I64, I64],
                    results: vec![I32],
                },
                &mut types,
                &mut type_indexes,
            ),
            // spx_string_len_chars(handle: i64) -> scalar count: i64
            intern_type(
                Signature {
                    params: vec![I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
            // spx_string_from_char(scalar: i32) -> handle: i64
            intern_type(
                Signature {
                    params: vec![I32],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
        ])
    } else {
        None
    };
    let string_numeric_text_import_types = if uses_numeric_text {
        Some([
            // spx_string_from_i64(value: i64) -> handle: i64
            intern_type(
                Signature {
                    params: vec![I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
            // spx_string_from_usize(value: semantic u64) -> handle: i64
            intern_type(
                Signature {
                    params: vec![I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
        ])
    } else {
        None
    };

    let owned_import_types = if owned_plans.is_empty() {
        None
    } else {
        Some(owned::import_types(&mut types, &mut type_indexes))
    };

    let executable_functions = program
        .functions
        .iter()
        .map(|function| {
            (
                function,
                FunctionExecutionId::Monomorphic(function.id.clone()),
            )
        })
        .chain(program.function_instances.iter().map(|instance| {
            (
                &instance.function,
                FunctionExecutionId::Generic(instance.id.clone()),
            )
        }))
        .collect::<Vec<_>>();
    let mut function_types = Vec::new();
    for (function, _) in &executable_functions {
        let signature = Signature {
            params: function
                .params
                .iter()
                .map(|param| wasm_type(&param.ty))
                .collect::<Result<Vec<_>, _>>()?,
            results: vec![wasm_type(&function.return_type)?],
        };
        function_types.push(intern_type(signature, &mut types, &mut type_indexes));
    }
    // #293 P2-2: `main`'s reset lives in a wrapper, not its recursive body.
    let main_index = if has_public_profile {
        None
    } else {
        let index = program
            .functions
            .iter()
            .position(|function| function.id == program.entrypoint)
            .ok_or_else(|| Diagnostic::io("SPX-W101", "web target requires a main function"))?;
        let main = &program.functions[index];
        if !main.params.is_empty() || main.return_type != ResolvedType::I64 {
            return Err(Diagnostic::io(
                "SPX-W101",
                "resolved web entry point must have type `fn main() -> i64`",
            ));
        }
        Some(index)
    };
    let scalar_export_types = scalar_exports
        .iter()
        .map(|plan| {
            intern_type(
                Signature {
                    params: plan.params.iter().map(|ty| ty.wasm_type()).collect(),
                    results: vec![plan.result.wasm_type()],
                },
                &mut types,
                &mut type_indexes,
            )
        })
        .collect::<Vec<_>>();
    let text_validator_type = (!text_exports.is_empty()).then(|| {
        intern_type(
            Signature {
                params: vec![I32, I32],
                results: vec![I32],
            },
            &mut types,
            &mut type_indexes,
        )
    });
    let text_binary_type = (!text_exports.is_empty()).then(|| {
        intern_type(
            Signature {
                params: vec![I64, I64],
                results: vec![I32],
            },
            &mut types,
            &mut type_indexes,
        )
    });
    let text_export_types = text_exports
        .iter()
        .map(|plan| {
            intern_type(
                Signature {
                    params: plan.raw_params(),
                    results: vec![plan.result.internal_wasm_type()],
                },
                &mut types,
                &mut type_indexes,
            )
        })
        .collect::<Vec<_>>();
    let owned_function_types = owned_plans
        .iter()
        .map(|plan| {
            let (params, results) = plan.signature();
            intern_type(Signature { params, results }, &mut types, &mut type_indexes)
        })
        .collect::<Vec<_>>();

    let (function_targets, function_invocation_signatures) = function_value::table_plan(program);
    let mut function_table_indexes = HashMap::new();
    let mut function_type_indexes = HashMap::new();
    for signature in &function_invocation_signatures {
        let ResolvedType::Function { parameters, result } = signature else {
            unreachable!()
        };
        let type_index = intern_type(
            Signature {
                params: parameters
                    .iter()
                    .map(wasm_type)
                    .collect::<Result<Vec<_>, _>>()?,
                results: vec![wasm_type(result)?],
            },
            &mut types,
            &mut type_indexes,
        );
        function_type_indexes.insert(signature.identity_key(), type_index);
    }
    for (index, target) in function_targets.iter().enumerate() {
        let signature = hir::function_value::signature(target).ok_or_else(|| {
            Diagnostic::io("SPX-W101", "function table contains an ineligible target")
        })?;
        let ResolvedType::Function { parameters, result } = &signature else {
            unreachable!()
        };
        let type_index = intern_type(
            Signature {
                params: parameters
                    .iter()
                    .map(wasm_type)
                    .collect::<Result<Vec<_>, _>>()?,
                results: vec![wasm_type(result)?],
            },
            &mut types,
            &mut type_indexes,
        );
        function_table_indexes.insert(target.id.clone(), index as u32);
        function_type_indexes
            .entry(signature.identity_key())
            .or_insert(type_index);
    }

    let function_indexes: HashMap<_, _> = executable_functions
        .iter()
        .enumerate()
        .map(|(index, (_, execution))| (execution.clone(), import_count + index as u32))
        .collect();
    let text_helper_base = import_count
        + executable_functions.len() as u32
        + owned_plans.len() as u32
        + scalar_exports.len() as u32;
    let text_equality = !text_exports.is_empty() && borrowed_equality::uses(program)?;
    let text_helper_count = if text_exports.is_empty() {
        0
    } else {
        3 + usize::from(text_equality)
    };
    let text_intrinsics = (!text_exports.is_empty()).then_some(TextIntrinsicIndexes {
        starts_with: text_helper_base + 1,
        contains: text_helper_base + 2,
        equality: text_equality.then_some(text_helper_base + 3),
    });

    let mut module = crate::bounded_output::CappedVec::from_slice(b"\0asm\x01\0\0\0");
    let mut type_section = crate::bounded_output::CappedVec::new();
    write_u32(&mut type_section, types.len() as u32);
    for signature in &types {
        type_section.push(0x60);
        write_bytes(&mut type_section, &signature.params);
        write_bytes(&mut type_section, &signature.results);
    }
    section(&mut module, 1, type_section);

    let mut imports = crate::bounded_output::CappedVec::new();
    write_u32(&mut imports, import_count);
    for name in ["spx_add", "spx_sub", "spx_mul", "spx_div", "spx_rem"] {
        function_import(&mut imports, "env", name, binary_checked);
    }
    function_import(&mut imports, "env", "spx_neg", unary_checked);
    function_import(&mut imports, "env", "spx_contract_fail", contract_fail);
    if let Some(print_type) = print_type {
        for name in print_calls::IMPORT_NAMES {
            function_import(&mut imports, "env", name, print_type);
        }
    }
    if let Some((base, [string_new, string_eq, string_clone])) = string_import_types {
        let _ = base;
        function_import(&mut imports, "env", "spx_string_new", string_new);
        function_import(&mut imports, "env", "spx_string_eq", string_eq);
        function_import(&mut imports, "env", "spx_string_clone", string_clone);
    }
    if let Some([string_len, string_concat]) = string_ops_import_types {
        function_import(&mut imports, "env", "spx_string_len", string_len);
        function_import(&mut imports, "env", "spx_string_concat", string_concat);
    }
    if let Some([starts_with, contains, len_chars, from_char]) = string_ops_v2_import_types {
        function_import(&mut imports, "env", "spx_string_starts_with", starts_with);
        function_import(&mut imports, "env", "spx_string_contains", contains);
        function_import(&mut imports, "env", "spx_string_len_chars", len_chars);
        function_import(&mut imports, "env", "spx_string_from_char", from_char);
    }
    if let Some([from_i64, from_usize]) = string_numeric_text_import_types {
        function_import(&mut imports, "env", "spx_string_from_i64", from_i64);
        function_import(&mut imports, "env", "spx_string_from_usize", from_usize);
    }
    if let Some(type_indexes) = owned_import_types {
        for (name, type_index) in owned::IMPORT_NAMES.into_iter().zip(type_indexes) {
            function_import(&mut imports, "env", name, type_index);
        }
    }
    section(&mut module, 2, imports);

    let mut functions = crate::bounded_output::CappedVec::new();
    write_u32(
        &mut functions,
        (function_types.len()
            + owned_function_types.len()
            + scalar_export_types.len()
            + text_helper_count
            + text_export_types.len()
            + usize::from(main_index.is_some())) as u32,
    );
    for type_index in &function_types {
        write_u32(&mut functions, *type_index);
    }
    for type_index in owned_function_types {
        write_u32(&mut functions, type_index);
    }
    for type_index in scalar_export_types {
        write_u32(&mut functions, type_index);
    }
    if let (Some(validator), Some(binary)) = (text_validator_type, text_binary_type) {
        write_u32(&mut functions, validator);
        write_u32(&mut functions, binary);
        write_u32(&mut functions, binary);
        if text_equality {
            write_u32(&mut functions, binary);
        }
    }
    for type_index in text_export_types {
        write_u32(&mut functions, type_index);
    }
    // The `main` entry wrapper (#293 P2-2) shares `main`'s own type.
    if let Some(index) = main_index {
        write_u32(&mut functions, function_types[index]);
    }
    section(&mut module, 3, functions);

    if !function_invocation_signatures.is_empty() {
        let mut tables = crate::bounded_output::CappedVec::new();
        write_u32(&mut tables, 1);
        tables.push(0x70);
        tables.push(0x01);
        write_u32(&mut tables, function_targets.len() as u32);
        write_u32(&mut tables, function_targets.len() as u32);
        section(&mut module, 4, tables);
    }

    if !owned_plans.is_empty() || uses_strings || !text_exports.is_empty() {
        let mut memories = crate::bounded_output::CappedVec::new();
        write_u32(&mut memories, 1);
        if text_exports.is_empty() {
            // Active data must fit at instantiation, before a host can grow memory.
            memories.push(0x00);
            write_u32(&mut memories, string_data.end(0)?.div_ceil(65_536));
        } else {
            let pages = text_exports::FIXED_MEMORY_PAGES;
            memories.extend([0x01, pages, pages]); // fixed scratch plus private KMP table
        }
        section(&mut module, 5, memories);
    }

    // Counter global (#293 P2-2), appended after any text-export globals.
    let depth_global_index = if text_exports.is_empty() { 0 } else { 3 };
    {
        let mut globals = crate::bounded_output::CappedVec::new();
        write_u32(
            &mut globals,
            u32::from(!text_exports.is_empty()) * 3 + scalar_call_admission::global_count(),
        );
        if !text_exports.is_empty() {
            // Mutable exact invocation status.
            globals.extend_bytes(&[I32, 0x01, 0x41, 0x00, 0x0b]);
            // Immutable scratch base and capacity metadata.
            globals.extend_bytes(&[I32, 0x00, 0x41]);
            write_i32(&mut globals, text_exports::SCRATCH_BASE as i32);
            globals.push(0x0b);
            globals.extend_bytes(&[I32, 0x00, 0x41]);
            write_i32(&mut globals, text_exports::SCRATCH_CAPACITY as i32);
            globals.push(0x0b);
        }
        scalar_call_admission::append_globals(&mut globals);
        section(&mut module, 6, globals);
    }

    // String literal bytes live in one deterministic data segment so host
    // shims can materialize handles with `spx_string_new(ptr, len)`.

    let mut exports = crate::bounded_output::CappedVec::new();
    let legacy_export_count = if !has_public_profile {
        1 + owned_plans.len() as u32 + u32::from(!owned_plans.is_empty() || uses_strings)
    } else {
        0
    };
    write_u32(
        &mut exports,
        legacy_export_count
            + scalar_exports.len() as u32
            + text_exports.len() as u32
            + if text_exports.is_empty() { 0 } else { 4 }
            + scalar_call_admission::site_count(),
    );
    let adapter_base = import_count + executable_functions.len() as u32;
    // `main` (#293 P2-2) and the first scalar export share this slot: only
    // one of the two families is ever non-empty at a time.
    let scalar_export_base = adapter_base + owned_plans.len() as u32;
    if main_index.is_some() {
        write_name(&mut exports, "semaprax_main");
        exports.push(0x00);
        write_u32(&mut exports, scalar_export_base);
        if !owned_plans.is_empty() || uses_strings {
            write_name(&mut exports, "memory");
            exports.push(0x02);
            write_u32(&mut exports, 0);
        }
    }
    for (ordinal, plan) in owned_plans.iter().enumerate() {
        write_name(&mut exports, &plan.export);
        exports.push(0x00);
        write_u32(&mut exports, adapter_base + ordinal as u32);
    }
    for (ordinal, plan) in scalar_exports.iter().enumerate() {
        write_name(&mut exports, &plan.wasm_export);
        exports.push(0x00);
        write_u32(&mut exports, scalar_export_base + ordinal as u32);
    }
    if !text_exports.is_empty() {
        for (name, kind, index) in [
            (text_exports::MEMORY_EXPORT, 0x02, 0),
            (text_exports::STATUS_GLOBAL_EXPORT, 0x03, 0),
            (text_exports::SCRATCH_BASE_EXPORT, 0x03, 1),
            (text_exports::SCRATCH_CAPACITY_EXPORT, 0x03, 2),
        ] {
            write_name(&mut exports, name);
            exports.push(kind);
            write_u32(&mut exports, index);
        }
        let text_export_base = text_helper_base + text_helper_count as u32;
        for (ordinal, plan) in text_exports.iter().enumerate() {
            write_name(&mut exports, &plan.wasm_export);
            exports.push(0x00);
            write_u32(&mut exports, text_export_base + ordinal as u32);
        }
    }
    scalar_call_admission::append_site_export(&mut exports, depth_global_index);
    section(&mut module, 7, exports);

    let mut code = crate::bounded_output::CappedVec::new();
    write_u32(
        &mut code,
        (executable_functions.len()
            + owned_plans.len()
            + scalar_exports.len()
            + text_helper_count
            + text_exports.len()
            + usize::from(main_index.is_some())) as u32,
    );
    for (position, (function, _)) in executable_functions.iter().enumerate() {
        let mut body = crate::bounded_output::CappedVec::new();
        let result_local = function.params.len() as u32;
        let mut value_indexes: HashMap<_, _> = function
            .params
            .iter()
            .enumerate()
            .map(|(index, param)| (param.id.clone(), index as u32))
            .collect();
        let mut layout = LocalLayout {
            declarations: vec![function.return_type.clone()],
            lets: HashMap::new(),
            wide_scratch: [0; 2],
            u8_scratch: None,
            usize_scratch: None,
            i64_scratch: None,
            match_scratch: HashMap::new(),
            function_scratch: HashMap::new(),
            function_tables: function_table_indexes.clone(),
            function_types: function_type_indexes.clone(),
            string_data: Some(&string_data),
            string_ops_v2_base,
            string_numeric_text_base,
            text_intrinsics,
            prints,
        };
        let collected = function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .try_for_each(|root| collect_locals(root, result_local, &mut layout));
        if crate::backend_blockers::observe(function, collected)?.is_none() {
            continue;
        }
        if function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(needs_i32_wide_scratch)
        {
            let first_scratch = function.params.len() as u32 + layout.declarations.len() as u32;
            layout.wide_scratch = [first_scratch, first_scratch + 1];
            layout.declarations.push(ResolvedType::I64);
            layout.declarations.push(ResolvedType::I64);
        }
        if contains_u8_arithmetic(&function.body)
            || function
                .requires
                .iter()
                .chain(&function.ensures)
                .any(contains_u8_arithmetic)
        {
            let left_index = function.params.len() as u32 + layout.declarations.len() as u32;
            layout.declarations.push(ResolvedType::U8);
            layout.declarations.push(ResolvedType::U8);
            layout.u8_scratch = Some((left_index, left_index + 1));
        }
        if contains_usize_arithmetic(&function.body)
            || function
                .requires
                .iter()
                .chain(&function.ensures)
                .any(contains_usize_arithmetic)
        {
            let left_index = function.params.len() as u32 + layout.declarations.len() as u32;
            layout.declarations.push(ResolvedType::Usize);
            layout.declarations.push(ResolvedType::Usize);
            layout.usize_scratch = Some((left_index, left_index + 1));
        }
        if function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(checked_i64::contains)
        {
            let first = function.params.len() as u32 + layout.declarations.len() as u32;
            layout.declarations.extend([const { ResolvedType::I64 }; 3]);
            layout.i64_scratch = Some([first, first + 1, first + 2]);
        }
        value_indexes.extend(layout.lets.iter().map(|(id, index)| (id.clone(), *index)));
        value_indexes.insert(function.result_id.clone(), result_local);
        write_u32(&mut body, layout.declarations.len() as u32);
        for ty in &layout.declarations {
            write_u32(&mut body, 1);
            body.push(wasm_type(ty)?);
        }
        let units = prints.map_or_else(
            || crate::hir::call_units::call_units(&program.declarations, function),
            |prints| prints.units[position],
        );
        let site = crate::depth_site::ordinal(function);
        scalar_call_admission::emit_admission(&mut body, depth_global_index, units, site);
        let self_tail = hir::self_tail::sites(function);
        if !self_tail.is_empty() {
            body.extend_bytes(&[0x03, 0x40]); // loop: self tail calls restart here
        }
        for contract in &function.requires {
            let emitted = emit_expr(
                &mut body,
                contract,
                &value_indexes,
                &function_indexes,
                &layout,
                None,
            );
            crate::backend_blockers::observe(function, emitted)?;
            emit_contract_guard(&mut body, Some(1));
        }
        let emitted = scalar_control::emit_body(
            &mut body,
            function,
            &value_indexes,
            &function_indexes,
            &layout,
            result_local,
            &self_tail,
        );
        crate::backend_blockers::observe(function, emitted)?;
        if !self_tail.is_empty() {
            body.push(0x0b);
        }
        for contract in &function.ensures {
            let emitted = emit_expr(
                &mut body,
                contract,
                &value_indexes,
                &function_indexes,
                &layout,
                None,
            );
            crate::backend_blockers::observe(function, emitted)?;
            emit_contract_guard(&mut body, Some(2));
        }
        // This function's one normal-return path; see `emit_decrement`.
        scalar_call_admission::emit_decrement(&mut body, depth_global_index, units);
        body.push(0x20);
        write_u32(&mut body, result_local);
        body.push(0x0b);
        write_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    crate::backend_blockers::settle()?;
    for plan in &owned_plans {
        let mut body = crate::bounded_output::CappedVec::new();
        plan.emit_body_into(&mut body, SCALAR_IMPORT_COUNT);
        write_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    for plan in scalar_exports {
        let mut body = crate::bounded_output::CappedVec::new();
        plan.emit_wrapper_body(&mut body, &function_indexes, depth_global_index)?;
        write_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    if !text_exports.is_empty() {
        for emitter in [
            text_exports::emit_utf8_validator_body as fn(&mut crate::bounded_output::CappedVec),
            text_exports::emit_starts_with_body,
            text_exports::emit_contains_body,
        ] {
            let mut body = crate::bounded_output::CappedVec::new();
            emitter(&mut body);
            write_u32(&mut code, body.len() as u32);
            code.extend_from_slice(&body);
        }
        if text_equality {
            let mut body = crate::bounded_output::CappedVec::new();
            borrowed_equality::emit_body(&mut body, text_helper_base + 1);
            write_u32(&mut code, body.len() as u32);
            code.extend_from_slice(&body);
        }
        for plan in text_exports {
            let mut body = crate::bounded_output::CappedVec::new();
            plan.emit_wrapper_body(
                &mut body,
                &function_indexes,
                text_helper_base,
                0,
                depth_global_index,
            )?;
            write_u32(&mut code, body.len() as u32);
            code.extend_from_slice(&body);
        }
    }
    // The `main` entry wrapper (issue #293 P2-2, see `main_index` above).
    if let Some(index) = main_index {
        let mut body = crate::bounded_output::CappedVec::new();
        scalar_call_admission::emit_main_entry_body(
            &mut body,
            depth_global_index,
            import_count + index as u32,
        );
        write_u32(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    if !function_invocation_signatures.is_empty() {
        let mut elements = crate::bounded_output::CappedVec::new();
        write_u32(&mut elements, 1);
        elements.push(0x00);
        elements.extend_bytes(&[0x41, 0x00, 0x0b]);
        write_u32(&mut elements, function_targets.len() as u32);
        for target in &function_targets {
            write_u32(
                &mut elements,
                *function_indexes
                    .get(&FunctionExecutionId::Monomorphic(target.id.clone()))
                    .ok_or_else(|| {
                        Diagnostic::io("SPX-W104", "function table target is not executable")
                    })?,
            );
        }
        section(&mut module, 9, elements);
    }
    section(&mut module, 10, code);
    // String literal bytes live in one deterministic data segment so host
    // shims can materialize handles with `spx_string_new(ptr, len)`.
    if uses_strings {
        let mut data = crate::bounded_output::CappedVec::new();
        write_u32(&mut data, 1);
        data.push(0x00); // active segment, memory 0
        data.push(0x41); // i32.const
        write_i32(&mut data, STRING_DATA_BASE as i32);
        data.push(0x0b); // end of init expression
        write_u32(&mut data, string_data.bytes.len() as u32);
        data.extend_bytes(&string_data.bytes);
        section(&mut module, 11, data);
    }
    Ok(module.into_vec())
}

fn has_authored_aggregate(program: &ResolvedProgram) -> bool {
    program.types.iter().any(|declaration| {
        matches!(
            &declaration.kind,
            ResolvedTypeDeclarationKind::Record { .. }
                | ResolvedTypeDeclarationKind::Class { .. }
                | ResolvedTypeDeclarationKind::Variant { .. }
        ) && !program
            .declarations
            .declaration(&declaration.id)
            .is_some_and(|item| item.identity_origin == IdentityOrigin::CompilerOwned)
    })
}

/// Without public text exports the scalar lowering has no `str` operations.
fn reads_borrowed_text(program: &ResolvedProgram) -> bool {
    let instances = program.function_instances.iter().map(|item| &item.function);
    !aggregate_uses_strings(program)
        && (program.functions.iter().chain(instances))
            .flat_map(|function| &function.params)
            .any(|param| param.ty == ResolvedType::Str)
}

/// Operations that only the aggregate lowering has.
fn uses_aggregate_operations(program: &ResolvedProgram) -> bool {
    program_uses_byte_data(program)
        || program_uses_vec(program)
        || program_uses_box(program)
        || aggregate::conversions::program_uses_float_conversion(program)
        || aggregate::text_toolkit::program_uses_toolkit(program)
        || aggregate::string_runtime::program_orders_views(program)
}

/// Whether Strings of `program` take the scalar lowering, whose unversioned
/// String imports no Web loader supplies. A Web package lowers such a program
/// like one with aggregates instead.
fn uses_scalar_strings(program: &ResolvedProgram) -> Result<bool, Diagnostic> {
    let instances = program.function_instances.iter().map(|item| &item.function);
    Ok(
        functions_use_strings(program.functions.iter().chain(instances))
            && !needs_aggregate_lowering(program)?,
    )
}

/// Whether [`emit_for_runtime`] has no scalar lowering for `program`.
fn needs_aggregate_lowering(program: &ResolvedProgram) -> Result<bool, Diagnostic> {
    Ok(has_authored_aggregate(program)
        || uses_aggregate_operations(program)
        || aggregate::map_collections::uses(program)
        || crate::list_ops::resolved_program_uses_list(program)
        || hir::closure::requires_runtime_closures(program)
        || !VariantLayoutCache::build(program, VariantTarget::Wasm32)?.is_empty()
        || hir::validate_with_static_text(program)?)
}

pub fn build_web(program: &Program, output: &Path) -> Result<(), Diagnostic> {
    build_web_part(program, program, output)
}

/// [`build_web`] for `program`, the part of `whole` that its `main` needs. The
/// manifest names the revision of `whole`, which is the source of the package.
pub fn build_web_part(program: &Program, whole: &Program, output: &Path) -> Result<(), Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    let writes_output = aggregate::text_output::writes(&resolved);
    if let Some(calls) = printed_module(&resolved) {
        let runtime = numeric_conversions::runtime(&calls.program);
        let runtime = live_entries::raise(runtime, &calls.program, false);
        let limit = aggregate::text_output::limit(false);
        let runtime = print_calls::splice(&printing_web::splice(&runtime, limit));
        let page = printing_web::page(browser_html());
        return publish_web(whole, output, &calls.module, runtime, &page, "", "");
    }
    let PageModule {
        owned_plans,
        rest,
        wasm_bytes,
        uses_owned_vec,
    } = page_module(&resolved)?;
    let needs = aggregate::web_input::Needs::of(&resolved);
    let lowered = rest.as_ref().unwrap_or(&resolved);
    let joined = rest.is_some() && !owned_plans.is_empty();
    let runtime = web_runtime(
        &resolved,
        lowered,
        &wasm_bytes,
        uses_owned_vec,
        joined,
        false,
    );
    let mut page = browser_html().to_owned();
    if writes_output {
        page = printing_web::page(&page);
    }
    if needs.clock {
        page = input_web::page(&page);
    }
    let runtime_exports = owned_plans
        .iter()
        .map(owned::OwnedPlan::runtime_json)
        .collect::<Vec<_>>()
        .join(",");
    let owned_manifest = owned_plans
        .iter()
        .map(|plan| plan.manifest_json(&resolved.functions[plan.function_index]))
        .collect::<Vec<_>>()
        .join(",");
    publish_web(
        whole,
        output,
        &wasm_bytes,
        runtime,
        &page,
        &runtime_exports,
        &owned_manifest,
    )
}

/// The module of a program that prints without texts, where it has one.
fn printed_module(program: &ResolvedProgram) -> Option<print_calls::PrintCalls> {
    aggregate::text_output::writes(program)
        .then(|| print_calls::prepare(program))
        .flatten()
}

/// The module of any other default Web package, with what its loader needs.
struct PageModule {
    owned_plans: Vec<owned::OwnedPlan>,
    /// The program without its resources, where the module was emitted from that.
    rest: Option<ResolvedProgram>,
    wasm_bytes: Vec<u8>,
    uses_owned_vec: bool,
}

fn page_module(resolved: &ResolvedProgram) -> Result<PageModule, Diagnostic> {
    let writes_output = aggregate::text_output::writes(resolved);
    let owned_plans = owned::plan(resolved)?;
    let hosted = aggregate::text_output::web_admits(resolved);
    if writes_output && !hosted {
        return Err(aggregate::text_output::refusal(resolved).expect("the program writes output"));
    }
    let needs = aggregate::web_input::Needs::of(resolved);
    let reads_input = needs.has_imports();
    if reads_input && !hosted {
        return Err(needs.refusal());
    }
    let only_text = !writes_output && !reads_input && uses_scalar_strings(resolved)?;
    let resources = resolved
        .types
        .iter()
        .any(|item| matches!(item.kind, ResolvedTypeDeclarationKind::Resource { .. }));
    // A program that the scalar lowering has with its adapters keeps that module.
    let rest = if resources
        && (writes_output
            || reads_input
            || needs.files
            || only_text
            || reads_borrowed_text(resolved)
            || needs_aggregate_lowering(resolved)?)
    {
        owned::without_resources(resolved, &owned_plans)
    } else {
        None
    };
    let wasm_bytes = if let Some(rest) = &rest {
        aggregate::text_output::emit_web_beside(resolved, rest, &owned_plans)?
    } else if writes_output || reads_input || only_text {
        aggregate::text_output::emit_web(resolved)?
    } else {
        emit_for_runtime(resolved, &[], &[], true, None)?
    };
    let uses_owned_vec = web_import_inventory::admit(&wasm_bytes, !owned_plans.is_empty())?;
    Ok(PageModule {
        owned_plans,
        rest,
        wasm_bytes,
        uses_owned_vec,
    })
}

/// The module that [`build_web_part`], or with `exports`
/// [`build_web_part_with_scalar_exports`], would publish. Nothing is written.
pub(crate) fn web_package_module(
    program: &Program,
    exports: &[String],
) -> Result<Vec<u8>, Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    if !exports.is_empty() {
        return scalar_export_module(&resolved, exports).map(|(_, bytes)| bytes);
    }
    if let Some(calls) = printed_module(&resolved) {
        return Ok(calls.module);
    }
    // The refusals of that attempt do not stop the package.
    crate::backend_blockers::restart();
    page_module(&resolved).map(|module| module.wasm_bytes)
}

fn scalar_export_module(
    resolved: &ResolvedProgram,
    export_ids: &[String],
) -> Result<(Vec<scalar_exports::ScalarExportPlan>, Vec<u8>), Diagnostic> {
    scalar_exports::prepare(resolved, export_ids)
        .and_then(|plans| {
            let bytes = emit_resolved_module_internal(resolved, &plans, &[])?;
            Ok((plans, bytes))
        })
        .map_err(|error| aggregate::text_output::refusal(resolved).unwrap_or(error))
}

/// The loader text of a default Web module whose imports `web_import_inventory`
/// admitted: what the module uses, the output it writes and the input it reads.
/// `lowered` is what the module was emitted from: `program` without its
/// resources where `joined` puts their adapters beside the rest.
/// The `command` of a Project has the limits of its profile.
fn web_runtime(
    program: &ResolvedProgram,
    lowered: &ResolvedProgram,
    wasm_bytes: &[u8],
    uses_owned_vec: bool,
    joined: bool,
    command: bool,
) -> String {
    let writes_output = aggregate::text_output::writes(program);
    let needs = aggregate::web_input::Needs::of(program);
    let mut runtime = numeric_conversions::runtime(lowered);
    if uses_owned_vec {
        runtime = owned_vec_web::splice(&runtime);
    }
    if web_import_inventory::uses_owners(wasm_bytes) {
        runtime = owned_vec_web::splice_owners(
            &runtime,
            crate::box_ops::MAX_LIVE_ALLOCATIONS,
            vec_ops::RECORD_ELEMENT_MAX_CAPACITY,
        );
    }
    if web_import_inventory::uses_box(wasm_bytes) {
        runtime = owned_vec_web::splice_box(&runtime);
    }
    runtime = live_entries::raise(runtime, lowered, uses_owned_vec);
    if writes_output {
        runtime = printing_web::splice(&runtime, aggregate::text_output::limit(command));
    } else if !program.permits.is_empty() {
        runtime = printing_web::silent(&runtime);
    }
    if needs.has_imports() || needs.files {
        runtime = input_web::splice(&runtime, needs, writes_output, command);
    }
    if joined {
        runtime = owned::join(&runtime);
    }
    aggregate::read_windows::splice(runtime, lowered)
}

/// Write the default Web package of one module and its runtime text.
fn publish_web(
    program: &Program,
    output: &Path,
    wasm_bytes: &[u8],
    runtime: String,
    page: &str,
    runtime_exports: &str,
    owned_manifest: &str,
) -> Result<(), Diagnostic> {
    let runtime = runtime
        .replace(
            "__SEMAPRAX_OWNED_EXPORTS__",
            &format!("Object.freeze({{{runtime_exports}}})"),
        )
        .replace(
            "__SEMAPRAX_WASM_SHA256__",
            &format!(
                "{:x}",
                crate::digest_hex::LowerHex(Sha256::digest(wasm_bytes))
            ),
        );
    let manifest = format!(
        "{{\"schema\":\"semaprax.web.v3\",\"module\":{},\"graph_revision\":{},\"wasm\":\"app.wasm\",\"entry\":\"semaprax_main\",\"capabilities\":{},\"owned_abi\":{{\"schema\":\"semaprax.wasm-owned.v1\",\"functions\":[{}]}}}}\n",
        quote_json(&program.module),
        quote_json(&graph::revision(program)),
        json_strings(&program.permits),
        owned_manifest,
    );
    legacy_web_output::publish(
        output,
        &[
            ("app.wasm", wasm_bytes, "SPX-I302", "WebAssembly module"),
            (
                "semaprax.js",
                runtime.as_bytes(),
                "SPX-I303",
                "browser runtime",
            ),
            ("index.html", page.as_bytes(), "SPX-I304", "web entry page"),
            (
                "package.json",
                b"{\"private\":true,\"type\":\"module\"}\n",
                "SPX-I306",
                "web package metadata",
            ),
            (
                "semaprax.manifest.json",
                manifest.as_bytes(),
                "SPX-I305",
                "web manifest",
            ),
        ],
    )
}

/// [`build_web`] with every `i64` operation as a call of its host import, the
/// module shape that the Kernel-0 file proof covers.
pub fn build_web_through_host(program: &Program, output: &Path) -> Result<(), Diagnostic> {
    checked_i64::through_host(|| build_web(program, output))
}

/// [`build_web_with_scalar_exports`] in the form of [`build_web_through_host`].
pub fn build_web_with_scalar_exports_through_host(
    program: &Program,
    output: &Path,
    exports: &[String],
) -> Result<(), Diagnostic> {
    checked_i64::through_host(|| build_web_with_scalar_exports(program, output, exports))
}

/// Build a fresh, exact-inventory Public Scalar Export Profile v1 package.
///
/// The destination must not exist. All profile admission and artifact
/// rendering completes before the destination directory is created.
pub fn build_web_with_scalar_exports(
    program: &Program,
    output: &Path,
    export_ids: &[String],
) -> Result<(), Diagnostic> {
    build_web_part_with_scalar_exports(program, program, output, export_ids)
}

/// [`build_web_with_scalar_exports`] for a part of `whole`, as in
/// [`build_web_part`].
pub fn build_web_part_with_scalar_exports(
    program: &Program,
    whole: &Program,
    output: &Path,
    export_ids: &[String],
) -> Result<(), Diagnostic> {
    reject_native_rust_imports(program)?;
    let resolved = hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| Diagnostic::io("SPX-W100", "HIR resolution failed"))
    })?;
    let (plans, wasm_bytes) = scalar_export_module(&resolved, export_ids)?;
    let wasm_sha256 = format!(
        "{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(&wasm_bytes))
    );
    let runtime = scalar_profile_runtime(&wasm_sha256, &resolved);
    let bindings = scalar_bindings(&plans, &wasm_sha256);
    let declarations = scalar_declarations(&plans, &resolved);
    let package = "{\"private\":true,\"type\":\"module\",\"exports\":\"./semaprax.bindings.js\",\"types\":\"./semaprax.bindings.d.ts\"}\n";
    let index = scalar_browser_html();
    let manifest_artifacts: [(&str, &[u8]); 5] = [
        ("index.html", index.as_bytes()),
        ("package.json", package.as_bytes()),
        ("semaprax.bindings.d.ts", declarations.as_bytes()),
        ("semaprax.bindings.js", bindings.as_bytes()),
        ("semaprax.js", runtime.as_bytes()),
    ];
    let manifest = scalar_manifest(whole, &plans, &wasm_sha256, &manifest_artifacts);

    let artifacts: [(&str, &[u8]); 7] = [
        ("app.wasm", &wasm_bytes),
        ("semaprax.js", runtime.as_bytes()),
        ("semaprax.bindings.js", bindings.as_bytes()),
        ("semaprax.bindings.d.ts", declarations.as_bytes()),
        ("semaprax.scalar-exports.json", manifest.as_bytes()),
        ("package.json", package.as_bytes()),
        ("index.html", index.as_bytes()),
    ];
    publish_scalar_package(output, &artifacts)
}

/// Build a Project-v1 scalar Web package from one already linked HIR closure.
///
/// This is deliberately a separate package schema from the frozen single-file
/// `semaprax.web.v4` contract. Both native and Web project targets borrow the
/// same linked program used by native-lowering equivalence evidence; this
/// function performs no parsing or HIR resolution.
pub(crate) struct PreparedProjectWeb {
    wasm_bytes: Vec<u8>,
    runtime: String,
    bindings: String,
    declarations: String,
    manifest: String,
}

/// The closed schema for one pathless, deterministic Project Web build.
pub const PROJECT_WEB_BUILD_SCHEMA: &str = "semaprax.project-web-build.v1";
const PROJECT_WEB_BUILD_DIGEST_DOMAIN: &[u8] = b"semaprax.project-web-build.payload.v1\0";

/// Hard ceiling for an inline Project Web build envelope. Callers may select
/// a smaller limit, but cannot widen this process-wide admission boundary.
pub const MAX_PROJECT_WEB_BUILD_BYTES: usize = 16 * 1024 * 1024;

const PROJECT_WEB_PACKAGE: &str = "{\"private\":true,\"type\":\"module\",\"exports\":\"./semaprax.bindings.js\",\"types\":\"./semaprax.bindings.d.ts\"}\n";
const PROJECT_WEB_ARTIFACT_PATHS: [&str; 7] = [
    "app.wasm",
    "semaprax.js",
    "semaprax.bindings.js",
    "semaprax.bindings.d.ts",
    "semaprax.scalar-exports.json",
    "package.json",
    "index.html",
];

#[derive(Clone, Copy)]
struct ProjectWebIdentity<'a> {
    project_name: &'a str,
    project_revision: &'a str,
    workspace_revision: &'a str,
    project_graph_digest: &'a str,
    entry_module: &'a str,
}

/// One self-contained Web package returned without filesystem or process
/// authority. The envelope is canonical JSON and every artifact is encoded as
/// lowercase hexadecimal bytes in the fixed publication order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectWebBuild {
    envelope: String,
    payload_digest: String,
    artifact_bytes: usize,
    max_bytes: usize,
}

impl ProjectWebBuild {
    pub fn envelope(&self) -> &str {
        &self.envelope
    }
    pub fn payload_digest(&self) -> &str {
        &self.payload_digest
    }
    pub fn artifact_bytes(&self) -> usize {
        self.artifact_bytes
    }
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Independently decode and replay the closed carrier, including exact
    /// artifact order, byte counts, SHA-256 values, cumulative limits, payload
    /// digest, and canonical JSON rendering.
    pub fn verify(&self) -> Result<(), Diagnostic> {
        verify_project_web_build(self)
    }

    /// Admit an externally transported envelope only after the same exact
    /// replay used for compiler-produced carriers. The caller supplies the
    /// trusted upper bound; a serialized envelope cannot widen it.
    pub fn verify_envelope(envelope: &str, max_bytes: usize) -> Result<Self, Diagnostic> {
        if max_bytes == 0 || max_bytes > MAX_PROJECT_WEB_BUILD_BYTES || envelope.len() > max_bytes {
            return Err(project_web_build_error(
                "Project Web build exceeds the verifier's closed envelope limit",
            ));
        }
        let value: serde_json::Value = serde_json::from_str(envelope)
            .map_err(|_| project_web_build_error("Project Web build envelope is not valid JSON"))?;
        let object = value.as_object().ok_or_else(|| {
            project_web_build_error("Project Web build envelope must be one JSON object")
        })?;
        let payload_digest = object
            .get("payload_digest")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| project_web_build_error("Project Web build payload_digest is invalid"))?
            .to_owned();
        let artifact_bytes = object
            .get("artifact_bytes")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| {
                project_web_build_error("Project Web build artifact_bytes is invalid")
            })?;
        let build = Self {
            envelope: envelope.to_owned(),
            payload_digest,
            artifact_bytes,
            max_bytes,
        };
        build.verify()?;
        Ok(build)
    }
}

impl PreparedProjectWeb {
    pub(crate) fn publish(self, output: &Path) -> Result<(), Diagnostic> {
        self.publish_package(PROJECT_WEB_PACKAGE, output)
    }

    /// Publish the same package with a `package.json` that npm can install.
    pub(crate) fn publish_npm(mut self, package: &str, output: &Path) -> Result<(), Diagnostic> {
        let row = |package: &str| {
            format!(
                "{{\"path\":\"package.json\",\"sha256\":\"{:x}\"}}",
                crate::digest_hex::LowerHex(Sha256::digest(package.as_bytes()))
            )
        };
        self.manifest = self
            .manifest
            .replace(&row(PROJECT_WEB_PACKAGE), &row(package));
        self.publish_package(package, output)
    }

    fn publish_package(self, package: &str, output: &Path) -> Result<(), Diagnostic> {
        let index = scalar_browser_html();
        let artifacts: [(&str, &[u8]); 7] = [
            ("app.wasm", &self.wasm_bytes),
            ("semaprax.js", self.runtime.as_bytes()),
            ("semaprax.bindings.js", self.bindings.as_bytes()),
            ("semaprax.bindings.d.ts", self.declarations.as_bytes()),
            ("semaprax.scalar-exports.json", self.manifest.as_bytes()),
            ("package.json", package.as_bytes()),
            ("index.html", index.as_bytes()),
        ];
        publish_scalar_package(output, &artifacts)
    }
    pub(crate) fn into_inline(
        self,
        project_name: &str,
        project_revision: &str,
        workspace_revision: &str,
        project_graph_digest: &str,
        entry_module: &str,
        max_bytes: usize,
    ) -> Result<ProjectWebBuild, Diagnostic> {
        let artifacts: [(&str, &[u8]); 7] = [
            ("app.wasm", &self.wasm_bytes),
            ("semaprax.js", self.runtime.as_bytes()),
            ("semaprax.bindings.js", self.bindings.as_bytes()),
            ("semaprax.bindings.d.ts", self.declarations.as_bytes()),
            ("semaprax.scalar-exports.json", self.manifest.as_bytes()),
            ("package.json", PROJECT_WEB_PACKAGE.as_bytes()),
            ("index.html", scalar_browser_html().as_bytes()),
        ];
        build_project_web_carrier(
            ProjectWebIdentity {
                project_name,
                project_revision,
                workspace_revision,
                project_graph_digest,
                entry_module,
            },
            max_bytes,
            &artifacts,
        )
    }
}
fn project_web_build_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-W117", message)
}
fn build_project_web_carrier(
    identity: ProjectWebIdentity<'_>,
    max_bytes: usize,
    artifacts: &[(&str, &[u8])],
) -> Result<ProjectWebBuild, Diagnostic> {
    if max_bytes == 0 || max_bytes > MAX_PROJECT_WEB_BUILD_BYTES {
        return Err(project_web_build_error(format!(
            "Project Web build max_bytes must be between 1 and {MAX_PROJECT_WEB_BUILD_BYTES}"
        )));
    }
    if artifacts.len() != PROJECT_WEB_ARTIFACT_PATHS.len()
        || artifacts
            .iter()
            .zip(PROJECT_WEB_ARTIFACT_PATHS)
            .any(|((actual, _), expected)| *actual != expected)
    {
        return Err(project_web_build_error(
            "Project Web build artifact inventory is not the closed seven-artifact package",
        ));
    }

    let mut artifact_bytes = 0usize;
    for (_, bytes) in artifacts {
        artifact_bytes = artifact_bytes.checked_add(bytes.len()).ok_or_else(|| {
            project_web_build_error("Project Web build cumulative artifact bytes overflowed")
        })?;
        if artifact_bytes > max_bytes {
            return Err(project_web_build_error(format!(
                "Project Web build cumulative artifact bytes exceed max_bytes {max_bytes}"
            )));
        }
    }

    let payload = render_project_web_build_payload(identity, max_bytes, artifact_bytes, artifacts)?;
    let payload_digest = project_web_payload_digest(payload.as_bytes());
    let mut envelope = payload;
    debug_assert!(envelope.ends_with('}'));
    envelope.pop();
    write!(
        envelope,
        ",\"payload_digest\":{}}}",
        quote_json(&payload_digest)
    )
    .expect("writing canonical Project Web build JSON to String cannot fail");
    if envelope.len() > max_bytes {
        return Err(project_web_build_error(format!(
            "Project Web build envelope bytes exceed max_bytes {max_bytes}"
        )));
    }
    let build = ProjectWebBuild {
        envelope,
        payload_digest,
        artifact_bytes,
        max_bytes,
    };
    verify_project_web_build(&build)?;
    Ok(build)
}
fn render_project_web_build_payload(
    identity: ProjectWebIdentity<'_>,
    max_bytes: usize,
    artifact_bytes: usize,
    artifacts: &[(&str, &[u8])],
) -> Result<String, Diagnostic> {
    let mut payload = format!(
        "{{\"schema\":{},\"project_schema\":\"semaprax.project.v1\",\"project\":{},\"project_revision\":{},\"workspace_revision\":{},\"project_graph_digest\":{},\"entry_module\":{},\"encoding\":\"hex-lower\",\"limits\":{{\"max_bytes\":{max_bytes}}},\"artifact_count\":7,\"artifact_bytes\":{artifact_bytes},\"artifacts\":[",
        quote_json(PROJECT_WEB_BUILD_SCHEMA),
        quote_json(identity.project_name),
        quote_json(identity.project_revision),
        quote_json(identity.workspace_revision),
        quote_json(identity.project_graph_digest),
        quote_json(identity.entry_module),
    );
    if payload.len() > max_bytes {
        return Err(project_web_build_error(format!(
            "Project Web build envelope bytes exceed max_bytes {max_bytes}"
        )));
    }
    for (index, (path, bytes)) in artifacts.iter().enumerate() {
        if index != 0 {
            payload.push(',');
        }
        let sha256 = format!(
            "sha256:{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(bytes))
        );
        write!(
            payload,
            "{{\"path\":{},\"bytes\":{},\"sha256\":{},\"content_hex\":\"",
            quote_json(path),
            bytes.len(),
            quote_json(&sha256),
        )
        .expect("writing canonical Project Web artifact JSON to String cannot fail");
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in *bytes {
            payload.push(char::from(HEX[usize::from(byte >> 4)]));
            payload.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        payload.push_str("\"}");
        if payload.len() > max_bytes {
            return Err(project_web_build_error(format!(
                "Project Web build envelope bytes exceed max_bytes {max_bytes}"
            )));
        }
    }
    payload.push_str("],\"nonclaims\":[\"no_filesystem_authority\",\"no_process_authority\",\"no_publication_or_cache\",\"transport_integrity_not_compiler_provenance\"]}");
    if payload.len() > max_bytes {
        return Err(project_web_build_error(format!(
            "Project Web build envelope bytes exceed max_bytes {max_bytes}"
        )));
    }
    Ok(payload)
}
fn verify_project_web_build(build: &ProjectWebBuild) -> Result<(), Diagnostic> {
    if build.max_bytes == 0
        || build.max_bytes > MAX_PROJECT_WEB_BUILD_BYTES
        || build.envelope.len() > build.max_bytes
    {
        return Err(project_web_build_error(
            "Project Web build exceeds its closed envelope limit",
        ));
    }
    let value: serde_json::Value = serde_json::from_str(&build.envelope)
        .map_err(|_| project_web_build_error("Project Web build envelope is not valid JSON"))?;
    let object = value.as_object().ok_or_else(|| {
        project_web_build_error("Project Web build envelope must be one JSON object")
    })?;
    const KEYS: [&str; 14] = [
        "schema",
        "project_schema",
        "project",
        "project_revision",
        "workspace_revision",
        "project_graph_digest",
        "entry_module",
        "encoding",
        "limits",
        "artifact_count",
        "artifact_bytes",
        "artifacts",
        "nonclaims",
        "payload_digest",
    ];
    if object.len() != KEYS.len() || KEYS.iter().any(|key| !object.contains_key(*key)) {
        return Err(project_web_build_error(
            "Project Web build envelope has a foreign or missing field",
        ));
    }
    let string = |key: &str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| project_web_build_error(format!("Project Web build {key} is invalid")))
    };
    if string("schema")? != PROJECT_WEB_BUILD_SCHEMA
        || string("project_schema")? != "semaprax.project.v1"
        || string("encoding")? != "hex-lower"
    {
        return Err(project_web_build_error(
            "Project Web build schema or encoding is invalid",
        ));
    }
    let limits = object
        .get("limits")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| project_web_build_error("Project Web build limits are invalid"))?;
    if limits.len() != 1 {
        return Err(project_web_build_error(
            "Project Web build limits are not closed",
        ));
    }
    let declared_max = limits
        .get("max_bytes")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| project_web_build_error("Project Web build max_bytes is invalid"))?;
    if declared_max != build.max_bytes {
        return Err(project_web_build_error(
            "Project Web build max_bytes disagrees with its carrier",
        ));
    }
    if object
        .get("artifact_count")
        .and_then(serde_json::Value::as_u64)
        != Some(7)
    {
        return Err(project_web_build_error(
            "Project Web build artifact_count is not seven",
        ));
    }
    let rows = object
        .get("artifacts")
        .and_then(serde_json::Value::as_array)
        .filter(|rows| rows.len() == PROJECT_WEB_ARTIFACT_PATHS.len())
        .ok_or_else(|| {
            project_web_build_error("Project Web build artifact inventory is invalid")
        })?;
    let mut decoded = Vec::with_capacity(rows.len());
    let mut replayed_artifact_bytes = 0usize;
    for (row, expected_path) in rows.iter().zip(PROJECT_WEB_ARTIFACT_PATHS) {
        let row = row.as_object().ok_or_else(|| {
            project_web_build_error("Project Web build artifact must be one JSON object")
        })?;
        if row.len() != 4
            || ["path", "bytes", "sha256", "content_hex"]
                .iter()
                .any(|key| !row.contains_key(*key))
        {
            return Err(project_web_build_error(
                "Project Web build artifact has a foreign or missing field",
            ));
        }
        if row.get("path").and_then(serde_json::Value::as_str) != Some(expected_path) {
            return Err(project_web_build_error(
                "Project Web build artifact order or path is invalid",
            ));
        }
        let declared_bytes = row
            .get("bytes")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| project_web_build_error("Project Web build byte count is invalid"))?;
        let content = row
            .get("content_hex")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| project_web_build_error("Project Web build content_hex is invalid"))?;
        let bytes = decode_lower_hex(content)?;
        if bytes.len() != declared_bytes {
            return Err(project_web_build_error(
                "Project Web build artifact byte count disagrees with content",
            ));
        }
        let expected_sha256 = format!(
            "sha256:{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(&bytes))
        );
        if row.get("sha256").and_then(serde_json::Value::as_str) != Some(expected_sha256.as_str()) {
            return Err(project_web_build_error(
                "Project Web build artifact SHA-256 disagrees with content",
            ));
        }
        replayed_artifact_bytes = replayed_artifact_bytes
            .checked_add(bytes.len())
            .ok_or_else(|| project_web_build_error("Project Web build byte count overflowed"))?;
        if replayed_artifact_bytes > build.max_bytes {
            return Err(project_web_build_error(
                "Project Web build cumulative artifact bytes exceed max_bytes",
            ));
        }
        decoded.push(bytes);
    }
    let declared_artifact_bytes = object
        .get("artifact_bytes")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| project_web_build_error("Project Web build artifact_bytes is invalid"))?;
    if declared_artifact_bytes != replayed_artifact_bytes
        || declared_artifact_bytes != build.artifact_bytes
    {
        return Err(project_web_build_error(
            "Project Web build cumulative artifact bytes disagree",
        ));
    }
    verify_embedded_project_web_manifest(
        &decoded,
        string("project")?,
        string("project_revision")?,
        string("workspace_revision")?,
        string("project_graph_digest")?,
        string("entry_module")?,
    )?;
    let nonclaims = object
        .get("nonclaims")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| project_web_build_error("Project Web build nonclaims are invalid"))?;
    let expected_nonclaims = [
        "no_filesystem_authority",
        "no_process_authority",
        "no_publication_or_cache",
        "transport_integrity_not_compiler_provenance",
    ];
    if nonclaims.len() != expected_nonclaims.len()
        || nonclaims
            .iter()
            .zip(expected_nonclaims)
            .any(|(actual, expected)| actual.as_str() != Some(expected))
    {
        return Err(project_web_build_error(
            "Project Web build nonclaims are not the closed vocabulary",
        ));
    }
    let artifact_refs = PROJECT_WEB_ARTIFACT_PATHS
        .iter()
        .copied()
        .zip(decoded.iter().map(Vec::as_slice))
        .collect::<Vec<_>>();
    let payload = render_project_web_build_payload(
        ProjectWebIdentity {
            project_name: string("project")?,
            project_revision: string("project_revision")?,
            workspace_revision: string("workspace_revision")?,
            project_graph_digest: string("project_graph_digest")?,
            entry_module: string("entry_module")?,
        },
        build.max_bytes,
        build.artifact_bytes,
        &artifact_refs,
    )?;
    let replayed_digest = project_web_payload_digest(payload.as_bytes());
    if string("payload_digest")? != replayed_digest || build.payload_digest != replayed_digest {
        return Err(project_web_build_error(
            "Project Web build payload digest disagrees with exact replay",
        ));
    }
    let mut canonical = payload;
    canonical.pop();
    write!(
        canonical,
        ",\"payload_digest\":{}}}",
        quote_json(&replayed_digest)
    )
    .expect("writing canonical Project Web build JSON to String cannot fail");
    if canonical != build.envelope {
        return Err(project_web_build_error(
            "Project Web build envelope is not canonical exact replay",
        ));
    }
    Ok(())
}
fn project_web_payload_digest(payload: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(PROJECT_WEB_BUILD_DIGEST_DOMAIN);
    digest.update((payload.len() as u64).to_le_bytes());
    digest.update(payload);
    format!(
        "sha256:{:x}",
        crate::digest_hex::LowerHex(digest.finalize())
    )
}
fn verify_embedded_project_web_manifest(
    artifacts: &[Vec<u8>],
    project: &str,
    project_revision: &str,
    workspace_revision: &str,
    project_graph_digest: &str,
    entry_module: &str,
) -> Result<(), Diagnostic> {
    let manifest_bytes = artifacts
        .get(4)
        .ok_or_else(|| project_web_build_error("Project Web build embedded manifest is absent"))?;
    let manifest_source = std::str::from_utf8(manifest_bytes)
        .map_err(|_| project_web_build_error("Project Web build embedded manifest is not UTF-8"))?;
    if !manifest_source.ends_with('\n') {
        return Err(project_web_build_error(
            "Project Web build embedded manifest is not canonical newline-terminated JSON",
        ));
    }
    let manifest: serde_json::Value = serde_json::from_str(manifest_source).map_err(|_| {
        project_web_build_error("Project Web build embedded manifest is not valid JSON")
    })?;
    let object = manifest.as_object().ok_or_else(|| {
        project_web_build_error("Project Web build embedded manifest must be one JSON object")
    })?;
    const MANIFEST_KEYS: [&str; 10] = [
        "schema",
        "project_schema",
        "project",
        "project_revision",
        "workspace_revision",
        "project_graph_digest",
        "entry_module",
        "capabilities",
        "artifacts",
        "scalar_abi",
    ];
    if object.len() != MANIFEST_KEYS.len()
        || MANIFEST_KEYS.iter().any(|key| !object.contains_key(*key))
    {
        return Err(project_web_build_error(
            "Project Web build embedded manifest has a foreign or missing field",
        ));
    }
    let string = |key: &str| object.get(key).and_then(serde_json::Value::as_str);
    if string("schema") != Some("semaprax.web-project.v1")
        || string("project_schema") != Some("semaprax.project.v1")
        || string("project") != Some(project)
        || string("project_revision") != Some(project_revision)
        || string("workspace_revision") != Some(workspace_revision)
        || string("project_graph_digest") != Some(project_graph_digest)
        || string("entry_module") != Some(entry_module)
        || object
            .get("capabilities")
            .and_then(serde_json::Value::as_array)
            .is_none_or(|capabilities| !capabilities.is_empty())
    {
        return Err(project_web_build_error(
            "Project Web build embedded manifest disagrees with carrier identity",
        ));
    }

    const MANIFEST_ARTIFACTS: [(&str, usize); 6] = [
        ("app.wasm", 0),
        ("index.html", 6),
        ("package.json", 5),
        ("semaprax.bindings.d.ts", 3),
        ("semaprax.bindings.js", 2),
        ("semaprax.js", 1),
    ];
    let manifest_artifacts = object
        .get("artifacts")
        .and_then(serde_json::Value::as_array)
        .filter(|rows| rows.len() == MANIFEST_ARTIFACTS.len())
        .ok_or_else(|| {
            project_web_build_error("Project Web build embedded artifact inventory is invalid")
        })?;
    for (row, (expected_path, artifact_index)) in manifest_artifacts.iter().zip(MANIFEST_ARTIFACTS)
    {
        let row = row.as_object().ok_or_else(|| {
            project_web_build_error("Project Web build embedded artifact row is invalid")
        })?;
        if row.len() != 2
            || row.get("path").and_then(serde_json::Value::as_str) != Some(expected_path)
        {
            return Err(project_web_build_error(
                "Project Web build embedded artifact order or path is invalid",
            ));
        }
        let bytes = artifacts.get(artifact_index).ok_or_else(|| {
            project_web_build_error("Project Web build embedded artifact target is absent")
        })?;
        let digest = format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(bytes)));
        if row.get("sha256").and_then(serde_json::Value::as_str) != Some(digest.as_str()) {
            return Err(project_web_build_error(
                "Project Web build embedded artifact SHA-256 disagrees with decoded bytes",
            ));
        }
    }

    let scalar_abi = object
        .get("scalar_abi")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| project_web_build_error("Project Web build scalar ABI is invalid"))?;
    if scalar_abi.len() != 2
        || scalar_abi.get("schema").and_then(serde_json::Value::as_str)
            != Some("semaprax.wasm-scalar.v1")
    {
        return Err(project_web_build_error(
            "Project Web build scalar ABI schema is invalid",
        ));
    }
    let functions = scalar_abi
        .get("functions")
        .and_then(serde_json::Value::as_array)
        .filter(|functions| (1..=32).contains(&functions.len()))
        .ok_or_else(|| project_web_build_error("Project Web build scalar ABI functions invalid"))?;
    let mut previous_id: Option<&str> = None;
    for function in functions {
        let function = function.as_object().ok_or_else(|| {
            project_web_build_error("Project Web build scalar ABI function is invalid")
        })?;
        if function.len() != 4
            || ["stable_id", "wasm_export", "parameters", "result"]
                .iter()
                .any(|key| !function.contains_key(*key))
        {
            return Err(project_web_build_error(
                "Project Web build scalar ABI function is not closed",
            ));
        }
        let stable_id = function
            .get("stable_id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
                    })
            })
            .ok_or_else(|| project_web_build_error("Project Web build scalar stable ID invalid"))?;
        if previous_id.is_some_and(|previous| previous.as_bytes() >= stable_id.as_bytes()) {
            return Err(project_web_build_error(
                "Project Web build scalar stable IDs are not canonical",
            ));
        }
        previous_id = Some(stable_id);
        let expected_symbol = scalar_exports::raw_symbol(stable_id);
        if function
            .get("wasm_export")
            .and_then(serde_json::Value::as_str)
            != Some(expected_symbol.as_str())
        {
            return Err(project_web_build_error(
                "Project Web build scalar export symbol disagrees with stable ID",
            ));
        }
        let parameters = function
            .get("parameters")
            .and_then(serde_json::Value::as_array)
            .filter(|parameters| parameters.len() <= 8)
            .ok_or_else(|| {
                project_web_build_error("Project Web build scalar parameters are invalid")
            })?;
        let result_text = function.get("result").and_then(serde_json::Value::as_str);
        if parameters
            .iter()
            .any(|ty| !scalar_exports::is_admitted_abi_text(ty.as_str()))
            || !scalar_exports::is_admitted_abi_text(result_text)
        {
            return Err(project_web_build_error(
                "Project Web build scalar type is outside the closed ABI",
            ));
        }
    }
    let canonical_functions = functions
        .iter()
        .map(|function| {
            let function = function
                .as_object()
                .expect("scalar ABI function object was admitted above");
            let stable_id = function["stable_id"]
                .as_str()
                .expect("scalar stable ID was admitted above");
            let wasm_export = function["wasm_export"]
                .as_str()
                .expect("scalar export symbol was admitted above");
            let parameters = function["parameters"]
                .as_array()
                .expect("scalar parameters were admitted above")
                .iter()
                .map(|ty| quote_json(ty.as_str().expect("scalar type was admitted above")))
                .collect::<Vec<_>>()
                .join(",");
            let result = function["result"]
                .as_str()
                .expect("scalar result was admitted above");
            format!(
                "{{\"stable_id\":{},\"wasm_export\":{},\"parameters\":[{}],\"result\":{}}}",
                quote_json(stable_id),
                quote_json(wasm_export),
                parameters,
                quote_json(result),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let canonical_artifacts = MANIFEST_ARTIFACTS
        .iter()
        .map(|(path, artifact_index)| {
            format!(
                "{{\"path\":{},\"sha256\":\"{:x}\"}}",
                quote_json(path),
                crate::digest_hex::LowerHex(Sha256::digest(&artifacts[*artifact_index])),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let canonical_manifest = format!(
        "{{\"schema\":\"semaprax.web-project.v1\",\"project_schema\":\"semaprax.project.v1\",\"project\":{},\"project_revision\":{},\"workspace_revision\":{},\"project_graph_digest\":{},\"entry_module\":{},\"capabilities\":[],\"artifacts\":[{}],\"scalar_abi\":{{\"schema\":\"semaprax.wasm-scalar.v1\",\"functions\":[{}]}}}}\n",
        quote_json(project),
        quote_json(project_revision),
        quote_json(workspace_revision),
        quote_json(project_graph_digest),
        quote_json(entry_module),
        canonical_artifacts,
        canonical_functions,
    );
    if manifest_source != canonical_manifest {
        return Err(project_web_build_error(
            "Project Web build embedded manifest is not canonical exact replay",
        ));
    }
    Ok(())
}
fn decode_lower_hex(value: &str) -> Result<Vec<u8>, Diagnostic> {
    use crate::digest_hex::HexError;
    crate::digest_hex::try_decode_bytes(value, usize::MAX).map_err(|error| match error {
        HexError::Length => project_web_build_error("Project Web build content_hex has odd length"),
        HexError::Digit => {
            project_web_build_error("Project Web build content_hex is not lowercase hexadecimal")
        }
    })
}
pub(crate) fn prepare_project_web_with_scalar_exports(
    program: &ResolvedProgram,
    project_name: &str,
    project_revision: &str,
    workspace_revision: &str,
    project_graph_digest: &str,
    entry_module: &str,
    export_ids: &[String],
) -> Result<PreparedProjectWeb, Diagnostic> {
    let plans = scalar_exports::prepare(program, export_ids)?;
    let wasm_bytes = emit_resolved_module_internal(program, &plans, &[])?;
    let wasm_sha256 = format!(
        "{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(&wasm_bytes))
    );
    let runtime = scalar_profile_runtime(&wasm_sha256, program);
    let bindings = scalar_bindings(&plans, &wasm_sha256);
    let declarations = scalar_declarations(&plans, program);
    let package = "{\"private\":true,\"type\":\"module\",\"exports\":\"./semaprax.bindings.js\",\"types\":\"./semaprax.bindings.d.ts\"}\n";
    let index = scalar_browser_html();
    let manifest_artifacts: [(&str, &[u8]); 5] = [
        ("index.html", index.as_bytes()),
        ("package.json", package.as_bytes()),
        ("semaprax.bindings.d.ts", declarations.as_bytes()),
        ("semaprax.bindings.js", bindings.as_bytes()),
        ("semaprax.js", runtime.as_bytes()),
    ];
    let manifest = scalar_project_manifest(
        ProjectWebIdentity {
            project_name,
            project_revision,
            workspace_revision,
            project_graph_digest,
            entry_module,
        },
        &plans,
        &wasm_sha256,
        &manifest_artifacts,
    );
    Ok(PreparedProjectWeb {
        wasm_bytes,
        runtime,
        bindings,
        declarations,
        manifest,
    })
}

/// Emit one already-lowered, yield-free resumable projection through the
/// ordinary public-scalar Core Wasm backend without publishing a package or
/// acquiring filesystem/process authority. The resumable profile owns the
/// projection and authenticates it before reaching this byte-only seam.
pub(crate) fn emit_resumable_scalar_projection(
    program: &ResolvedProgram,
    function_id: &str,
) -> Result<(Vec<u8>, String), Diagnostic> {
    let plans = scalar_exports::prepare(program, &[function_id.to_owned()])?;
    let entry_symbol = plans
        .first()
        .ok_or_else(|| Diagnostic::io("SPX-W116", "resumable scalar export plan is empty"))?
        .wasm_export
        .clone();
    let bytes = emit_resolved_module_internal(program, &plans, &[])?;
    Ok((bytes, entry_symbol))
}
fn publish_scalar_package(output: &Path, artifacts: &[(&str, &[u8])]) -> Result<(), Diagnostic> {
    output.file_name().ok_or_else(|| {
        Diagnostic::io(
            "SPX-I301",
            "Public Scalar Export package output must name one directory",
        )
    })?;
    let parent_path = inspect_package_output_parent(output, "Public Scalar Export output parent")?;
    let parent_identity = Handle::from_path(parent_path).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot identify Public Scalar Export output parent: {error}"),
        )
    })?;
    match fs::symlink_metadata(output) {
        Ok(_) => {
            return Err(Diagnostic::io(
                "SPX-I307",
                format!(
                    "Public Scalar Export package destination already exists: {}",
                    output.display()
                ),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(Diagnostic::io(
                "SPX-I301",
                format!(
                    "cannot inspect Public Scalar Export destination {}: {error}",
                    output.display()
                ),
            ));
        }
    }
    fs::create_dir(output).map_err(|error| {
        let code = if error.kind() == std::io::ErrorKind::AlreadyExists {
            "SPX-I307"
        } else {
            "SPX-I301"
        };
        Diagnostic::io(
            code,
            format!(
                "cannot create fresh Public Scalar Export destination {}: {error}",
                output.display()
            ),
        )
    })?;
    let output_metadata = fs::symlink_metadata(output).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot inspect fresh Public Scalar Export destination: {error}"),
        )
    })?;
    if !is_plain_directory(&output_metadata) {
        return Err(Diagnostic::io(
            "SPX-I301",
            "fresh Public Scalar Export destination is not a real non-reparse directory",
        ));
    }
    let output_identity = Handle::from_path(output).map_err(|error| {
        Diagnostic::io(
            "SPX-I301",
            format!("cannot identify fresh Public Scalar Export destination: {error}"),
        )
    })?;
    if let Err(error) = write_and_authenticate_scalar_artifacts(output, artifacts) {
        cleanup_scalar_package(
            parent_path,
            &parent_identity,
            output,
            &output_identity,
            artifacts,
        );
        return Err(error);
    }
    if let Err(error) =
        authenticate_scalar_destination(parent_path, &parent_identity, output, &output_identity)
    {
        cleanup_scalar_package(
            parent_path,
            &parent_identity,
            output,
            &output_identity,
            artifacts,
        );
        return Err(error);
    }
    if let Err(error) = authenticate_scalar_artifacts(output, artifacts) {
        cleanup_scalar_package(
            parent_path,
            &parent_identity,
            output,
            &output_identity,
            artifacts,
        );
        return Err(error);
    }
    Ok(())
}
fn inspect_package_output_parent<'a>(
    output: &'a Path,
    subject: &str,
) -> Result<&'a Path, Diagnostic> {
    let parent_path = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent_metadata = fs::symlink_metadata(parent_path).map_err(|error| {
        let diagnostic = Diagnostic::io(
            "SPX-I301",
            format!(
                "cannot inspect {subject} {}: {error}",
                output_parent::shown(parent_path)
            ),
        );
        match output_parent::missing_directory_help(parent_path, &error) {
            Some(help) => diagnostic.with_help(help),
            None => diagnostic,
        }
    })?;
    if !is_plain_directory(&parent_metadata) {
        return Err(output_parent::rejected_directory(
            subject,
            parent_path,
            output,
            &parent_metadata,
        ));
    }
    Ok(parent_path)
}
fn is_plain_directory(metadata: &fs::Metadata) -> bool {
    metadata.is_dir() && !metadata.file_type().is_symlink() && !metadata_is_reparse(metadata)
}
fn is_plain_regular_file(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && !metadata.file_type().is_symlink() && !metadata_is_reparse(metadata)
}

#[cfg(windows)]
fn metadata_is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse(_metadata: &fs::Metadata) -> bool {
    false
}
fn write_and_authenticate_scalar_artifacts(
    directory: &Path,
    artifacts: &[(&str, &[u8])],
) -> Result<(), Diagnostic> {
    for (name, bytes) in artifacts {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let mut file = options.open(directory.join(name)).map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot create Public Scalar Export artifact `{name}`: {error}"),
            )
        })?;
        file.write_all(bytes).map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot write Public Scalar Export artifact `{name}`: {error}"),
            )
        })?;
        file.sync_all().map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot sync Public Scalar Export artifact `{name}`: {error}"),
            )
        })?;
    }
    authenticate_scalar_artifacts(directory, artifacts)
}

fn authenticate_scalar_artifacts(
    directory: &Path,
    artifacts: &[(&str, &[u8])],
) -> Result<(), Diagnostic> {
    let mut observed = fs::read_dir(directory)
        .map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot enumerate Public Scalar Export package: {error}"),
            )
        })?
        .map(|entry| {
            let entry = entry.map_err(|error| {
                Diagnostic::io(
                    "SPX-I302",
                    format!("cannot inspect Public Scalar Export package entry: {error}"),
                )
            })?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(|error| {
                Diagnostic::io(
                    "SPX-I302",
                    format!("cannot inspect Public Scalar Export package entry type: {error}"),
                )
            })?;
            if !is_plain_regular_file(&metadata) {
                return Err(Diagnostic::io(
                    "SPX-I302",
                    "Public Scalar Export package contains a non-regular entry",
                ));
            }
            entry.file_name().into_string().map_err(|_| {
                Diagnostic::io(
                    "SPX-I302",
                    "Public Scalar Export package contains a non-Unicode entry",
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    observed.sort();
    let mut expected = artifacts
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect::<Vec<_>>();
    expected.sort();
    if observed != expected {
        return Err(Diagnostic::io(
            "SPX-I302",
            "Public Scalar Export package inventory changed during publication",
        ));
    }
    for (name, bytes) in artifacts {
        let path = directory.join(name);
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot authenticate Public Scalar Export artifact `{name}`: {error}"),
            )
        })?;
        if !is_plain_regular_file(&metadata) {
            return Err(Diagnostic::io(
                "SPX-I302",
                format!("Public Scalar Export artifact `{name}` is not a real regular file"),
            ));
        }
        if fs::read(&path).map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot authenticate Public Scalar Export artifact `{name}`: {error}"),
            )
        })? != *bytes
        {
            return Err(Diagnostic::io(
                "SPX-I302",
                format!("Public Scalar Export artifact `{name}` changed during publication"),
            ));
        }
    }
    Ok(())
}

fn authenticate_scalar_destination(
    parent_path: &Path,
    parent_identity: &Handle,
    output: &Path,
    output_identity: &Handle,
) -> Result<(), Diagnostic> {
    let parent_metadata = fs::symlink_metadata(parent_path).map_err(|error| {
        Diagnostic::io(
            "SPX-I302",
            format!("cannot recheck Public Scalar Export output parent: {error}"),
        )
    })?;
    let output_metadata = fs::symlink_metadata(output).map_err(|error| {
        Diagnostic::io(
            "SPX-I302",
            format!("cannot recheck Public Scalar Export destination: {error}"),
        )
    })?;
    if !is_plain_directory(&parent_metadata) || !is_plain_directory(&output_metadata) {
        return Err(Diagnostic::io(
            "SPX-I302",
            "Public Scalar Export parent or destination became a symlink/reparse object",
        ));
    }
    if *parent_identity
        != Handle::from_path(parent_path).map_err(|error| {
            Diagnostic::io(
                "SPX-I302",
                format!("cannot identify rebound Public Scalar Export parent: {error}"),
            )
        })?
        || *output_identity
            != Handle::from_path(output).map_err(|error| {
                Diagnostic::io(
                    "SPX-I302",
                    format!("cannot identify rebound Public Scalar Export destination: {error}"),
                )
            })?
    {
        return Err(Diagnostic::io(
            "SPX-I302",
            "Public Scalar Export destination identity changed during publication",
        ));
    }
    Ok(())
}

fn cleanup_scalar_package(
    parent_path: &Path,
    parent_identity: &Handle,
    output: &Path,
    output_identity: &Handle,
    artifacts: &[(&str, &[u8])],
) {
    let identities_match = Handle::from_path(parent_path)
        .ok()
        .is_some_and(|identity| identity == *parent_identity)
        && Handle::from_path(output)
            .ok()
            .is_some_and(|identity| identity == *output_identity);
    if !identities_match {
        return;
    }
    for (name, expected) in artifacts {
        let path = output.join(name);
        let removable = fs::symlink_metadata(&path)
            .ok()
            .is_some_and(|metadata| is_plain_regular_file(&metadata))
            && fs::read(&path)
                .ok()
                .is_some_and(|observed| observed == *expected);
        if removable {
            let _ = fs::remove_file(path);
        }
    }
    let _ = fs::remove_dir(output);
}

fn scalar_profile_runtime(wasm_sha256: &str, program: &ResolvedProgram) -> String {
    let runtime = live_entries::raise(numeric_conversions::runtime(program), program, false);
    aggregate::read_windows::splice(runtime, program)
        .replace("__SEMAPRAX_OWNED_EXPORTS__", "Object.freeze({})")
        .replace("__SEMAPRAX_WASM_SHA256__", wasm_sha256)
        .replace(
            &format!("const SPX_WASM_SHA256 = \"{wasm_sha256}\";"),
            &format!(
                "export const wasmSha256 = \"{wasm_sha256}\";\nconst SPX_WASM_SHA256 = wasmSha256;"
            ),
        )
        .replace("export const imports =", "const imports =")
}

fn scalar_bindings(plans: &[scalar_exports::ScalarExportPlan], wasm_sha256: &str) -> String {
    let facts = plans
        .iter()
        .map(|plan| {
            format!(
                "[{},Object.freeze({{raw:{},params:Object.freeze([{}]),result:{}}})]",
                quote_json(&plan.stable_id),
                quote_json(&plan.wasm_export),
                plan.params
                    .iter()
                    .map(|ty| quote_json(ty.text()))
                    .collect::<Vec<_>>()
                    .join(","),
                quote_json(plan.result.text()),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"import {{ instantiateBytes as instantiateRuntimeBytes, semanticStatus, wasmSha256 as runtimeWasmSha256 }} from "./semaprax.js";
const SPX_MIN = -(1n << 63n);
const SPX_MAX = (1n << 63n) - 1n;
const EXPECTED_WASM_SHA256 = "{wasm_sha256}";
if (runtimeWasmSha256 !== EXPECTED_WASM_SHA256) throw new Error("SEMAPRAX scalar binding/runtime digest disagreement");
const ENTRIES = Object.freeze([{facts}]);
const EXPORT_IDS = Object.freeze(ENTRIES.map(([id]) => id));
const FACTS = Object.create(null);
for (const [id, fact] of ENTRIES) Object.defineProperty(FACTS, id, {{ value: fact, enumerable: true }});
Object.freeze(FACTS);
function argument(value, type, index) {{
  if (type === "i64") {{
    if (typeof value !== "bigint" || value < SPX_MIN || value > SPX_MAX) throw new TypeError(`argument ${{index}} must be a signed 64-bit bigint`);
    return value;
  }}
{argument_guards}  if (typeof value !== "boolean") throw new TypeError(`argument ${{index}} must be boolean`);
  return value ? 1 : 0;
}}
function result(value, type) {{
  if (type === "i64") {{
    if (typeof value !== "bigint" || value < SPX_MIN || value > SPX_MAX) throw new TypeError("SEMAPRAX adapter returned invalid i64");
    return value;
  }}
{result_guards}  if (value !== 0 && value !== 1) throw new TypeError("SEMAPRAX adapter returned non-canonical bool");
  return value === 1;
}}
function invoke(instance, id, values) {{
  const fact = FACTS[id];
  if (fact === undefined) throw new RangeError(`unknown SEMAPRAX scalar export: ${{id}}`);
  if (values.length !== fact.params.length) throw new TypeError(`SEMAPRAX scalar export ${{id}} expects ${{fact.params.length}} arguments`);
  const raw = instance.exports[fact.raw];
  if (typeof raw !== "function") throw new Error(`SEMAPRAX scalar adapter missing: ${{fact.raw}}`);
  try {{ return Object.freeze({{ ok: true, value: result(raw(...values.map((value, index) => argument(value, fact.params[index], index))), fact.result) }}); }}
  catch (error) {{
    const status = semanticStatus(error);
    if (status !== null) return Object.freeze({{ ok: false, status }});
    throw error;
  }}
}}
function facade(instance) {{
  const functions = Object.create(null);
  for (const id of EXPORT_IDS) Object.defineProperty(functions, id, {{ value: (...values) => invoke(instance, id, values), enumerable: true }});
  return Object.freeze({{ functions: Object.freeze(functions), call: (id, ...values) => invoke(instance, id, values) }});
}}
export async function instantiateBytes(bytes) {{ const linked = await instantiateRuntimeBytes(bytes); return facade(linked.instance); }}
export async function instantiate(url = new URL("./app.wasm", import.meta.url)) {{ const response = await fetch(url); return instantiateBytes(await response.arrayBuffer()); }}
export const exportIds = EXPORT_IDS;
"#,
        argument_guards = scalar_exports::javascript_argument_guards(plans),
        result_guards = scalar_exports::javascript_result_guards(plans),
    )
}

fn scalar_declarations(
    plans: &[scalar_exports::ScalarExportPlan],
    program: &ResolvedProgram,
) -> String {
    let properties = plans
        .iter()
        .map(|plan| {
            let args = plan
                .params
                .iter()
                .enumerate()
                .map(|(index, ty)| format!("arg{index}: {}", ty.typescript_type()))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "  readonly {}: ({args}) => ScalarResult<{}>;",
                quote_json(&plan.stable_id),
                plan.result.typescript_type(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let declarations = format!(
        "export type ScalarStatus = Readonly<{{ schema: \"semaprax.status.v1\"; domain_id: \"semaprax.arithmetic.v1\"; code: 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 }}> | Readonly<{{ schema: \"semaprax.status.v1\"; domain_id: \"semaprax.contract.v1\"; code: 1 | 2 }}>;\nexport type ScalarResult<T> = Readonly<{{ ok: true; value: T }}> | Readonly<{{ ok: false; status: ScalarStatus }}>;\nexport interface ScalarFunctions {{\n{properties}\n}}\nexport interface ScalarRuntime {{ readonly functions: Readonly<ScalarFunctions>; call<I extends keyof ScalarFunctions>(id: I, ...args: Parameters<ScalarFunctions[I]>): ReturnType<ScalarFunctions[I]>; }}\nexport declare function instantiateBytes(bytes: ArrayBuffer | ArrayBufferView): Promise<ScalarRuntime>;\nexport declare function instantiate(url?: URL | string): Promise<ScalarRuntime>;\nexport declare const exportIds: readonly (keyof ScalarFunctions)[];\n"
    );
    let text = if program.functions.iter().any(scalar_exports::builds_text)
        && !aggregate::map_collections::uses(program)
    {
        declarations.replace(
            "export type ScalarStatus =",
            concat!(
                "export type ScalarStatus = ",
                r#"Readonly<{ schema: "semaprax.status.v1"; domain_id: "semaprax.runtime.v1"; code: 1 | 3 }> | "#,
                r#"Readonly<{ schema: "semaprax.status.v1"; domain_id: "semaprax.allocation.v1"; code: 1 }> |"#,
            ),
        )
    } else {
        declarations
    };
    numeric_conversions::declarations(text, program)
}

fn scalar_manifest(
    program: &Program,
    plans: &[scalar_exports::ScalarExportPlan],
    wasm_sha256: &str,
    artifacts: &[(&str, &[u8])],
) -> String {
    let functions = plans
        .iter()
        .map(|plan| plan.manifest_json())
        .collect::<Vec<_>>()
        .join(",");
    let mut artifact_rows = vec![format!(
        "{{\"path\":\"app.wasm\",\"sha256\":\"{wasm_sha256}\"}}"
    )];
    artifact_rows.extend(artifacts.iter().map(|(path, bytes)| {
        format!(
            "{{\"path\":{},\"sha256\":\"{:x}\"}}",
            quote_json(path),
            crate::digest_hex::LowerHex(Sha256::digest(bytes))
        )
    }));
    format!(
        "{{\"schema\":\"semaprax.web.v4\",\"module\":{},\"graph_revision\":{},\"capabilities\":[],\"artifacts\":[{}],\"scalar_abi\":{{\"schema\":\"semaprax.wasm-scalar.v1\",\"functions\":[{}]}}}}\n",
        quote_json(&program.module),
        quote_json(&graph::revision(program)),
        artifact_rows.join(","),
        functions,
    )
}

fn scalar_project_manifest(
    identity: ProjectWebIdentity<'_>,
    plans: &[scalar_exports::ScalarExportPlan],
    wasm_sha256: &str,
    artifacts: &[(&str, &[u8])],
) -> String {
    let functions = plans
        .iter()
        .map(|plan| plan.manifest_json())
        .collect::<Vec<_>>()
        .join(",");
    let mut artifact_rows = vec![format!(
        "{{\"path\":\"app.wasm\",\"sha256\":\"{wasm_sha256}\"}}"
    )];
    artifact_rows.extend(artifacts.iter().map(|(path, bytes)| {
        format!(
            "{{\"path\":{},\"sha256\":\"{:x}\"}}",
            quote_json(path),
            crate::digest_hex::LowerHex(Sha256::digest(bytes))
        )
    }));
    format!(
        "{{\"schema\":\"semaprax.web-project.v1\",\"project_schema\":\"semaprax.project.v1\",\"project\":{},\"project_revision\":{},\"workspace_revision\":{},\"project_graph_digest\":{},\"entry_module\":{},\"capabilities\":[],\"artifacts\":[{}],\"scalar_abi\":{{\"schema\":\"semaprax.wasm-scalar.v1\",\"functions\":[{}]}}}}\n",
        quote_json(identity.project_name),
        quote_json(identity.project_revision),
        quote_json(identity.workspace_revision),
        quote_json(identity.project_graph_digest),
        quote_json(identity.entry_module),
        artifact_rows.join(","),
        functions,
    )
}

fn scalar_browser_html() -> &'static str {
    r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>SEMAPRAX scalar package</title></head><body><p>Import <code>./semaprax.bindings.js</code> to use this package.</p></body></html>
"#
}

fn reject_native_rust_imports(program: &Program) -> Result<(), Diagnostic> {
    crate::build_refusal::refuse_parsed_rust_imports(program, "SPX-W114", "WebAssembly")
}

use function_value::collect_locals;
mod lexical_lookup;
mod scalar_control;
mod scalar_emit;
mod scalar_emit_match;
use scalar_emit::emit_expr;
fn emit_contract_guard(output: &mut impl ByteOutput, failure_code: Option<i64>) {
    output.push(0x45);
    output.extend_bytes(&[0x04, 0x40]);
    if let Some(code) = failure_code {
        output.push(0x41);
        write_i64(output, code);
    }
    output.push(0x10);
    write_u32(output, 6);
    output.push(0x00);
    output.push(0x0b);
}

fn call_import(output: &mut impl ByteOutput, index: u32) {
    output.push(0x10);
    write_u32(output, index);
}

fn local_get(output: &mut impl ByteOutput, index: u32) {
    output.push(0x20);
    write_u32(output, index);
}

fn local_set(output: &mut impl ByteOutput, index: u32) {
    output.push(0x21);
    write_u32(output, index);
}

/// Raise one typed arithmetic status through the existing scalar import set.
/// The canonical operands deterministically force the selected import to fail;
/// `unreachable` remains only a fail-closed fallback for a hostile raw host
/// that returns instead of honoring the checked-arithmetic import contract.
fn emit_arithmetic_failure_if(output: &mut impl ByteOutput, status: i32) {
    output.extend_bytes(&[0x04, 0x40]);
    let (import, left, right) = match status {
        aggregate::STATUS_ADD_OVERFLOW => (0, i64::MAX, Some(1)),
        aggregate::STATUS_SUB_OVERFLOW => (1, i64::MIN, Some(1)),
        aggregate::STATUS_MUL_OVERFLOW => (2, i64::MAX, Some(2)),
        aggregate::STATUS_DIV_ZERO => (3, 1, Some(0)),
        aggregate::STATUS_DIV_OVERFLOW => (3, i64::MIN, Some(-1)),
        aggregate::STATUS_REM_ZERO => (4, 1, Some(0)),
        aggregate::STATUS_REM_OVERFLOW => (4, i64::MIN, Some(-1)),
        aggregate::STATUS_NEG_OVERFLOW => (5, i64::MIN, None),
        _ => unreachable!("arithmetic failure status is compiler-owned"),
    };
    output.push(0x42);
    write_i64(output, left);
    if let Some(right) = right {
        output.push(0x42);
        write_i64(output, right);
    }
    call_import(output, import);
    output.extend_bytes(&[0x1a, 0x00, 0x0b]);
}

/// Inline checked i32 arithmetic without new host imports. Operands widen to
/// i64 so add/sub/mul compute exactly; the wrapped result must re-extend to
/// the same wide value. Division guards divisor zero and INT32_MIN / -1.
#[allow(clippy::too_many_arguments)]
fn emit_i32_checked_binary(
    output: &mut impl ByteOutput,
    op: BinaryOp,
    left: &ResolvedExpr,
    right: &ResolvedExpr,
    value_indexes: &HashMap<ValueId, u32>,
    function_indexes: &HashMap<FunctionExecutionId, u32>,
    layout: &LocalLayout,
    result: Option<(u32, &str)>,
) -> Result<(), Diagnostic> {
    let [wide, other] = layout.wide_scratch;
    emit_expr(
        output,
        left,
        value_indexes,
        function_indexes,
        layout,
        result,
    )?;
    output.push(0xac);
    emit_expr(
        output,
        right,
        value_indexes,
        function_indexes,
        layout,
        result,
    )?;
    output.push(0xac);
    match op {
        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul => {
            // Keep the widened left operand on the value stack while the
            // complete right subtree is emitted. Nested i32 operations may
            // use the function-wide scratch pair without clobbering it.
            output.push(match op {
                BinaryOp::Add => 0x7c,
                BinaryOp::Sub => 0x7d,
                _ => 0x7e,
            });
            local_set(output, wide);
        }
        BinaryOp::Div | BinaryOp::Rem => {
            // Both operands have now been evaluated left-to-right, so it is
            // safe to stage them in the shared pair for the guard sequence.
            local_set(output, other);
            local_set(output, wide);
            local_get(output, other);
            output.push(0x50);
            emit_arithmetic_failure_if(
                output,
                if op == BinaryOp::Div {
                    aggregate::STATUS_DIV_ZERO
                } else {
                    aggregate::STATUS_REM_ZERO
                },
            );
            if matches!(op, BinaryOp::Div | BinaryOp::Rem) {
                local_get(output, wide);
                output.push(0xa7);
                output.push(0x41);
                write_i64(output, i64::from(i32::MIN));
                output.push(0x46);
                local_get(output, other);
                output.push(0xa7);
                output.push(0x41);
                write_i64(output, -1);
                output.push(0x46);
                output.push(0x71);
                emit_arithmetic_failure_if(
                    output,
                    if op == BinaryOp::Div {
                        aggregate::STATUS_DIV_OVERFLOW
                    } else {
                        aggregate::STATUS_REM_OVERFLOW
                    },
                );
            }
            local_get(output, wide);
            local_get(output, other);
            output.push(if op == BinaryOp::Div { 0x7f } else { 0x81 });
            local_set(output, wide);
        }
        _ => return Err(Diagnostic::io("SPX-W102", "unsupported i32 arithmetic")),
    }
    if matches!(op, BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul) {
        local_get(output, wide);
        output.push(0xa7);
        output.push(0xac);
        local_get(output, wide);
        output.push(0x51);
        output.push(0x45);
        emit_arithmetic_failure_if(
            output,
            match op {
                BinaryOp::Add => aggregate::STATUS_ADD_OVERFLOW,
                BinaryOp::Sub => aggregate::STATUS_SUB_OVERFLOW,
                BinaryOp::Mul => aggregate::STATUS_MUL_OVERFLOW,
                _ => unreachable!("i32 arithmetic operation was matched above"),
            },
        );
    }
    local_get(output, wide);
    output.push(0xa7);
    Ok(())
}
use function_value::wasm_type;

use function_value::intern_type;
fn function_import(output: &mut impl ByteOutput, module: &str, name: &str, type_index: u32) {
    write_name(output, module);
    write_name(output, name);
    output.push(0x00);
    write_u32(output, type_index);
}

fn section(module: &mut impl ByteOutput, id: u8, contents: impl std::ops::Deref<Target = [u8]>) {
    module.push(id);
    write_u32(module, contents.len() as u32);
    module.extend_bytes(&contents);
}

fn write_name(output: &mut impl ByteOutput, value: &str) {
    write_bytes(output, value.as_bytes());
}

fn write_bytes(output: &mut impl ByteOutput, value: &[u8]) {
    write_u32(output, value.len() as u32);
    output.extend_bytes(value);
}

fn write_u32(output: &mut impl ByteOutput, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        output.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn write_i64(output: &mut impl ByteOutput, mut value: i64) {
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        let done = (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0);
        output.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

fn write_i32(output: &mut impl ByteOutput, mut value: i32) {
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        let done = (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0);
        output.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

fn json_strings(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| quote_json(value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn browser_runtime() -> &'static str {
    include_str!("wasm/browser_runtime.js")
}

fn browser_html() -> &'static str {
    r##"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>SEMAPRAX</title>
  </head>
  <body>
    <main>
      <h1>SEMAPRAX</h1>
      <output id="result" aria-live="polite">Loading…</output>
    </main>
    <script type="module">
      import { instantiate, semanticStatus } from "./semaprax.js";
      const result = document.querySelector("#result");
      try {
        const { instance } = await instantiate();
        result.value = instance.exports.semaprax_main().toString();
      } catch (error) {
        console.error(error);
        const status = semanticStatus(error);
        const code = status === null ? "" : ` (${status.domain_id} code ${status.code})`;
        result.value = `Failed: ${error.message}${code}`;
      }
    </script>
  </body>
</html>
"##
}

#[cfg(test)]
mod project_web_build_tests;

#[cfg(test)]
mod stdout_profile_authority_tests;
