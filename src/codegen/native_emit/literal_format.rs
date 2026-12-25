//! Source-bound literal-format lowering. All dynamic values enter ordinary
//! CallArgument epochs before any rendering, then one private worker owns the
//! String values and its partial accumulator through every failure exit. The
//! profiles that report a failed request join all pieces with one instead.
use super::{
    backend_error, c_string, is_direct_plan_owned, string_append, CEmitter, COutput, CValue,
};
use crate::codegen::native_bytes::NativeBytesProducer as _;
use crate::diagnostic::Diagnostic;
use crate::hir::{OwnershipMode, ResolvedExpr, ResolvedProgram, ResolvedType};

pub(super) fn emit_runtime(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    strings: super::StringRuntimeSelection,
) {
    if strings.length_delimited && program_uses(program, strings.include_instances) {
        output.push_str(STATUS_C);
        if joins_at_once(strings) {
            if !string_append::emits_digits(program, strings) {
                output.push_str(string_append::DIGITS_RUNTIME_C);
            }
            output.push_str(PIECES_C);
        } else {
            output.push_str(WORKER_C);
        }
    }
}

/// The other profiles account for each request of the worker.
const fn joins_at_once(strings: super::StringRuntimeSelection) -> bool {
    strings.allocation_status && strings.appends_in_place()
}

pub(super) fn program_uses(program: &ResolvedProgram, include_instances: bool) -> bool {
    crate::literal_format::functions_use(super::string_runtime_functions(
        program,
        include_instances,
    ))
}

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_literal_format(
        &mut self,
        expression: &ResolvedExpr,
        template: &str,
        args: &[ResolvedExpr],
    ) -> Result<CValue, Diagnostic> {
        self.require_type(
            &expression.ty,
            &ResolvedType::String,
            "literal format result",
        )?;
        if !self.output_profile.string_runtime().length_delimited {
            return Err(backend_error(
                "literal format requires length-delimited native String",
            ));
        }
        let (pieces, fields) = crate::literal_format::scan_for_rendering(template)
            .map_err(|reason| backend_error(reason.message()))?;
        if fields != args.len() {
            return Err(backend_error(
                "literal format field count changed after validation",
            ));
        }
        if joins_at_once(self.output_profile.string_runtime()) {
            return self.emit_joined_format(expression, pieces, args);
        }
        let mut values = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            let value = self.emit_expr(arg)?;
            self.require_type(&value.ty, &arg.ty, "literal format argument")?;
            values.push(if arg.ty == ResolvedType::String {
                self.stage_bytes_call_argument(
                    &expression.id,
                    index,
                    arg,
                    OwnershipMode::Own,
                    value,
                )?
            } else {
                let snapshot = self.temporary(&value.ty)?;
                self.line(&format!("{snapshot} = {};", value.code));
                CValue {
                    code: snapshot,
                    ty: value.ty,
                }
            });
        }
        let plan = self
            .bytes_plan
            .ok_or_else(|| backend_error("literal format lacks cleanup plan"))?;
        plan.authenticate_literal_format_commit(&expression.id, args)?;
        let result = plan
            .value(&crate::cleanup_plan::StorageId::Temporary(
                expression.id.clone(),
            ))?
            .to_owned();
        let result_destination = plan
            .result_at(&expression.id)
            .ok_or_else(|| backend_error("literal format result lacks canonical transfer"))?
            .to_owned();
        let flags = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                if value.ty == ResolvedType::String {
                    plan.call_argument(&expression.id, index as u32)
                        .map(|(_, flag, _)| Some(flag.to_owned()))
                } else {
                    Ok(None)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let serial = self.next_local;
        self.next_local += 1;
        let prefix = format!("spx_fmt_{serial}");
        let failure = format!("{prefix}_failure");
        let done = format!("{prefix}_done");
        for (index, value) in values.iter().enumerate() {
            if let Some(flag) = &flags[index] {
                self.line(&format!("char *{prefix}_owner_{index} = {};", value.code));
                self.line(&format!("{flag} = false;"));
            }
        }
        self.line(&format!(
            "char *{prefix}_acc = NULL, *{prefix}_part = NULL, *{prefix}_next = NULL;"
        ));
        self.line(&format!(
            "spx_status = spx_format_copy_v1(spx_ctx, \"\", UINT64_C(0), &{prefix}_acc);"
        ));
        self.line(&format!(
            "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
        ));
        let mut field = 0;
        for piece in pieces {
            match piece {
                crate::literal_format::Piece::Literal(text) => {
                    self.line(&format!("spx_status = spx_format_copy_v1(spx_ctx, \"{}\", UINT64_C({}), &{prefix}_part);", c_string(&text), text.len()));
                    self.line(&format!(
                        "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
                    ));
                }
                crate::literal_format::Piece::Field => {
                    let value = &values[field];
                    match value.ty {
                        ResolvedType::String => {
                            self.line(&format!("{prefix}_part = {prefix}_owner_{field};"));
                            self.line(&format!("{prefix}_owner_{field} = NULL;"));
                        }
                        ResolvedType::I64 | ResolvedType::U8 => {
                            self.line(&format!("spx_status = spx_format_i64_v1(spx_ctx, (int64_t)({}), &{prefix}_part);", value.code));
                            self.line(&format!(
                                "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
                            ));
                        }
                        ResolvedType::Usize => {
                            self.line(&format!("spx_status = spx_format_u64_v1(spx_ctx, (uint64_t)({}), &{prefix}_part);", value.code));
                            self.line(&format!(
                                "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
                            ));
                        }
                        ResolvedType::Bool => {
                            self.line(&format!("spx_status = spx_format_copy_v1(spx_ctx, ({}) ? \"true\" : \"false\", ({}) ? UINT64_C(4) : UINT64_C(5), &{prefix}_part);", value.code, value.code));
                            self.line(&format!(
                                "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
                            ));
                        }
                        _ => {
                            return Err(backend_error(
                                "literal format argument has unsupported type",
                            ))
                        }
                    }
                    field += 1;
                }
            }
            self.line(&format!("spx_status = spx_format_join_v1(spx_ctx, {prefix}_acc, {prefix}_part, &{prefix}_next);"));
            self.line(&format!(
                "if (spx_status != SPX_STATUS_SUCCESS) goto {failure};"
            ));
            self.line(&format!(
                "spx_string_drop({prefix}_acc); spx_string_drop({prefix}_part);"
            ));
            self.line(&format!(
                "{prefix}_acc = {prefix}_next; {prefix}_part = NULL; {prefix}_next = NULL;"
            ));
        }
        self.line(&format!("{result} = {prefix}_acc; {prefix}_acc = NULL;"));
        self.line(&format!("goto {done};"));
        self.line(&format!("{failure}:"));
        self.line(&format!("if ({prefix}_acc) spx_string_drop({prefix}_acc);"));
        self.line(&format!(
            "if ({prefix}_part) spx_string_drop({prefix}_part);"
        ));
        self.line(&format!(
            "if ({prefix}_next) spx_string_drop({prefix}_next);"
        ));
        for (index, value) in values.iter().enumerate() {
            if value.ty == ResolvedType::String {
                self.line(&format!(
                    "if ({prefix}_owner_{index}) spx_string_drop({prefix}_owner_{index});"
                ));
            }
        }
        if self.output_profile == super::NativeOutputProfile::CheckedAllocation {
            // The worker has settled its committed inputs and all partial
            // outputs before selecting either canonical non-result exit.
            let physical = self.checked_allocation_failure_jump(
                &expression.id,
                crate::cleanup_plan::AllocationOperation::LiteralFormat,
            )?;
            let semantic = self.operation_failure_jump()?;
            self.line("if (spx_checked_native_physical_v1(spx_ctx, spx_status)) {");
            self.indent += 1;
            for line in physical.lines() {
                self.line(line);
            }
            self.indent -= 1;
            self.line("} else {");
            self.indent += 1;
            for line in semantic.lines() {
                self.line(line);
            }
            self.indent -= 1;
            self.line("}");
        } else {
            let jump = self.operation_failure_jump()?;
            for line in jump.lines() {
                self.line(line);
            }
        }
        self.line(&format!("{done}:;"));
        if is_direct_plan_owned(self.program, &ResolvedType::String) {
            self.apply_owned_plan_at_value(
                &expression.id,
                &CValue {
                    code: result,
                    ty: ResolvedType::String,
                },
            )?;
            Ok(CValue {
                code: result_destination,
                ty: ResolvedType::String,
            })
        } else {
            Ok(CValue {
                code: result,
                ty: ResolvedType::String,
            })
        }
    }
    /// Evaluate the arguments in order, then join all pieces with one request.
    fn emit_joined_format(
        &mut self,
        expression: &ResolvedExpr,
        pieces: Vec<crate::literal_format::Piece<'_>>,
        args: &[ResolvedExpr],
    ) -> Result<CValue, Diagnostic> {
        let mut fields = Vec::with_capacity(args.len());
        // Texts that only this format reads.
        let mut owners = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            if arg.ty == ResolvedType::String {
                if let Some(bytes) = self.emit_formatted_piece(arg, &args[index + 1..])? {
                    fields.push(bytes);
                    continue;
                }
            }
            let value = self.emit_expr(arg)?;
            self.require_type(&value.ty, &arg.ty, "literal format argument")?;
            let digits = match value.ty {
                ResolvedType::String => {
                    let mode = OwnershipMode::Own;
                    let value =
                        self.stage_bytes_call_argument(&expression.id, index, arg, mode, value)?;
                    let size = format!("spx_string_length_v10({})", value.code);
                    fields.push((value.code.clone(), size));
                    owners.push((index, value.code));
                    continue;
                }
                ResolvedType::Bool => {
                    let shown = self.temporary(&value.ty)?;
                    self.line(&format!("{shown} = {};", value.code));
                    fields.push((
                        format!("{shown} ? \"true\" : \"false\""),
                        format!("{shown} ? UINT64_C(4) : UINT64_C(5)"),
                    ));
                    continue;
                }
                ResolvedType::I64 | ResolvedType::U8 => "i64",
                ResolvedType::Usize => "usize",
                _ => {
                    return Err(backend_error(
                        "literal format argument has unsupported type",
                    ))
                }
            };
            let text = format!("spx_internal_{}", self.next_local);
            let start = format!("spx_internal_{}", self.next_local + 1);
            self.next_local += 2;
            self.line(&format!("char {text}[20];"));
            self.line(&format!(
                "const uint64_t {start} = spx_append_{digits}_v1({text}, {});",
                value.code
            ));
            fields.push((
                format!("{text} + {start}"),
                format!("UINT64_C(20) - {start}"),
            ));
        }
        let plan = self
            .bytes_plan
            .ok_or_else(|| backend_error("literal format lacks cleanup plan"))?;
        plan.authenticate_literal_format_commit(&expression.id, args)?;
        let result = plan
            .value(&crate::cleanup_plan::StorageId::Temporary(
                expression.id.clone(),
            ))?
            .to_owned();
        let destination = plan
            .result_at(&expression.id)
            .ok_or_else(|| backend_error("literal format result lacks canonical transfer"))?
            .to_owned();
        let flags = owners
            .iter()
            .map(|(index, _)| {
                plan.call_argument(&expression.id, *index as u32)
                    .map(|(_, flag, _)| flag.to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut fields = fields.into_iter();
        let mut listed = Vec::with_capacity(pieces.len());
        for piece in pieces {
            listed.push(match piece {
                crate::literal_format::Piece::Literal(text) => (
                    format!("\"{}\"", c_string(&text)),
                    format!("UINT64_C({})", text.len()),
                ),
                crate::literal_format::Piece::Field => fields
                    .next()
                    .ok_or_else(|| backend_error("literal format field has no argument"))?,
            });
        }
        let mut name = "NULL".to_owned();
        if !listed.is_empty() {
            name = format!("spx_internal_{}", self.next_local);
            self.next_local += 1;
            self.line(&format!("const struct spx_format_piece_v1 {name}[] = {{"));
            for (data, size) in &listed {
                self.line(&format!("    {{ {data}, {size} }},"));
            }
            self.line("};");
        }
        self.line(&format!(
            "spx_status = spx_format_pieces_v1(spx_ctx, {name}, UINT64_C({}), &{result});",
            listed.len()
        ));
        // The call took its texts, also where it failed.
        for ((_, owner), flag) in owners.iter().zip(&flags) {
            self.line(&format!("{flag} = false;"));
            self.line(&format!("spx_string_drop({owner});"));
        }
        self.emit_operation_failure_check()?;
        let mut value = CValue {
            code: result,
            ty: ResolvedType::String,
        };
        if is_direct_plan_owned(self.program, &ResolvedType::String) {
            self.apply_owned_plan_at_value(&expression.id, &value)?;
            value.code = destination;
        }
        Ok(value)
    }
}

const STATUS_C: &str = r#"#include <inttypes.h>
#define SPX_FORMAT_STATUS_DOMAIN_V1 "semaprax.string-format.v1"
static __attribute__((unused)) spx_status_token spx_format_failure_v1(struct spx_context *ctx) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx, SPX_FORMAT_STATUS_DOMAIN_V1, UINT32_C(1),
            SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token))
        spx_runtime_invariant_failure("literal format status could not be recorded");
    return token;
}
"#;

const WORKER_C: &str = r#"static __attribute__((unused)) spx_status_token spx_format_copy_v1(
    struct spx_context *ctx, const char *source, uint64_t length, char **out
) {
    if (length > (uint64_t)SIZE_MAX - (uint64_t)offsetof(struct spx_string_v10, data) - UINT64_C(1))
        return spx_format_failure_v1(ctx);
    struct spx_string_v10 *value = (struct spx_string_v10 *)malloc(
        offsetof(struct spx_string_v10, data) + (size_t)length + 1u);
    if (!value) return spx_format_failure_v1(ctx);
    value->len = length;
    if (length) memcpy(value->data, source, (size_t)length);
    value->data[length] = '\0';
    *out = value->data;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_format_join_v1(
    struct spx_context *ctx, const char *left, const char *right, char **out
) {
    uint64_t l = spx_string_length_v10(left), r = spx_string_length_v10(right);
    if (r > UINT64_MAX - l) return spx_format_failure_v1(ctx);
    uint64_t length = l + r;
    if (length > UINT64_C(16777216)) return spx_format_failure_v1(ctx);
    if (length > (uint64_t)SIZE_MAX - (uint64_t)offsetof(struct spx_string_v10, data) - UINT64_C(1))
        return spx_format_failure_v1(ctx);
    struct spx_string_v10 *value = (struct spx_string_v10 *)malloc(
        offsetof(struct spx_string_v10, data) + (size_t)length + 1u);
    if (!value) return spx_format_failure_v1(ctx);
    value->len = length;
    if (l) memcpy(value->data, left, (size_t)l);
    if (r) memcpy(value->data + l, right, (size_t)r);
    value->data[length] = '\0';
    *out = value->data;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_format_i64_v1(struct spx_context *ctx, int64_t value, char **out) {
    char text[32]; int n = snprintf(text, sizeof(text), "%" PRId64, value);
    if (n < 0 || n >= (int)sizeof(text)) return spx_format_failure_v1(ctx);
    return spx_format_copy_v1(ctx, text, (uint64_t)n, out);
}
static __attribute__((unused)) spx_status_token spx_format_u64_v1(struct spx_context *ctx, uint64_t value, char **out) {
    char text[32]; int n = snprintf(text, sizeof(text), "%" PRIu64, value);
    if (n < 0 || n >= (int)sizeof(text)) return spx_format_failure_v1(ctx);
    return spx_format_copy_v1(ctx, text, (uint64_t)n, out);
}
"#;

const PIECES_C: &str = r#"struct spx_format_piece_v1 { const char *data; uint64_t size; };
/* A new text of all pieces, which stay with the caller. */
static __attribute__((unused)) spx_status_token spx_format_pieces_v1(
    struct spx_context *ctx, const struct spx_format_piece_v1 *pieces, uint64_t count, char **out
) {
    uint64_t length = UINT64_C(0);
    for (uint64_t k = UINT64_C(0); k < count; ++k) {
        if (pieces[k].size > UINT64_C(16777216) - length) return spx_format_failure_v1(ctx);
        length += pieces[k].size;
    }
    struct spx_string_v10 *value = (struct spx_string_v10 *)malloc(
        offsetof(struct spx_string_v10, data) + (size_t)length + 1u);
    if (!value) return spx_format_failure_v1(ctx);
    value->len = length;
    char *at = value->data;
    for (uint64_t k = UINT64_C(0); k < count; ++k) {
        if (pieces[k].size != UINT64_C(0)) memcpy(at, pieces[k].data, (size_t)pieces[k].size);
        at += pieces[k].size;
    }
    *at = '\0';
    *out = value->data;
    return SPX_STATUS_SUCCESS;
}
"#;
