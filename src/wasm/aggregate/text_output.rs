//! Staged program output of the standalone Text Toolkit module.
//!
//! The module never reaches a console. Each write hands its bytes to the one
//! import `output_write`, which stages them in the digest-bound runtime. The
//! runtime returns them with a successful call and forgets them otherwise.

use super::*;
use crate::command_io_ops::{STDERR_WRITE_EFFECT, STDOUT_WRITE_EFFECT};
use crate::hir::ResolvedHostCommandOperation as Op;

pub(in crate::wasm) const IMPORT_NAME: &str = "output_write";
/// The same import of the default Web package.
pub(in crate::wasm) const WEB_IMPORT_NAME: &str = "spx_output_write_v1";
/// Private wire status of a write over the budget: the runtime reports it as
/// `semaprax.command-output.v1` code 1.
pub(in crate::wasm) const OVER_BUDGET_STATUS: i32 = 72;

const STDERR: i32 = 1;
/// The slice is a fixed array in guest memory, not a String token.
const MEMORY: i32 = 2;
/// The cleanup plan has a failure exit for the write. Not passed to the import.
const APPEND: i32 = 4;

/// One write: its import flags without `MEMORY`, and the bytes it writes.
fn write(expression: &ResolvedExpr) -> Option<(i32, &ResolvedExpr)> {
    let (flags, args) = match &expression.kind {
        ResolvedExprKind::Call { callee, args, .. }
            if crate::host_io_ops::by_id(callee.as_str()).is_some() =>
        {
            (0, args)
        }
        ResolvedExprKind::HostCommandCall(call) => {
            let flags = match call.operation {
                Op::StderrWrite => STDERR,
                Op::StdoutAppend => APPEND,
                Op::StderrAppend => APPEND | STDERR,
                _ => return None,
            };
            (flags, &call.args)
        }
        _ => return None,
    };
    match args.as_slice() {
        [bytes] => Some((flags, bytes)),
        _ => None,
    }
}

/// The bytes operand when `expression` writes output.
pub(in crate::wasm) fn written_bytes(expression: &ResolvedExpr) -> Option<&ResolvedExpr> {
    write(expression).map(|(_, bytes)| bytes)
}

/// Whether `expression` writes to stderr, and the bytes operand, when it writes
/// output.
pub(in crate::wasm) fn stream(expression: &ResolvedExpr) -> Option<(bool, &ResolvedExpr)> {
    write(expression).map(|(flags, bytes)| (flags & STDERR != 0, bytes))
}

pub(in crate::wasm) fn is_effect(effect: &str) -> bool {
    effect == STDOUT_WRITE_EFFECT || effect == STDERR_WRITE_EFFECT
}

/// Whether a selected function may write. A write always carries its effect.
pub(in crate::wasm) fn selected<'a>(
    functions: impl IntoIterator<Item = &'a ResolvedFunction>,
) -> bool {
    functions
        .into_iter()
        .any(|function| function.effects.iter().any(|effect| is_effect(effect)))
}

/// Whether the default Web package can publish what `program` writes and supply
/// the arguments, standard input, files, environment and time it reads: it has no
/// other effect.
pub(in crate::wasm) fn web_admits(program: &ResolvedProgram) -> bool {
    program
        .permits
        .iter()
        .all(|effect| is_effect(effect) || web_input::is_effect(effect))
}

/// The default Web module of a program that writes output, reads its input or uses
/// only text.
pub(in crate::wasm) fn emit_web(program: &ResolvedProgram) -> Result<Vec<u8>, Diagnostic> {
    emit_web_beside(program, program, &[])
}

/// The same for `rest`, which is `program` without its resources, with the adapters
/// of `plans`.
pub(in crate::wasm) fn emit_web_beside(
    program: &ResolvedProgram,
    rest: &ResolvedProgram,
    plans: &[super::super::owned::OwnedPlan],
) -> Result<Vec<u8>, Diagnostic> {
    conversions::validate_public_profile(program, false)?;
    let static_utf8 = crate::hir::validate_with_static_text(program)?;
    emit_profile_with_scalar_exports(
        rest,
        false,
        false,
        true,
        &[],
        plans,
        Some(static_utf8),
        None,
    )
}

/// The same module for a streaming Project: `semaprax_main` is `command`, and
/// gives the `bool` or `i64` of the command as an `i64`.
pub(in crate::wasm) fn emit_web_command(
    program: &ResolvedProgram,
    command: &DeclarationId,
) -> Result<Vec<u8>, Diagnostic> {
    conversions::validate_public_profile(program, false)?;
    let selected = crate::hir::validate_with_static_text(program)?;
    emit_profile_with_scalar_exports(
        program,
        false,
        false,
        true,
        &[],
        &[],
        Some(selected),
        Some(command),
    )
}

/// The most bytes one call of a default Web package may write: what the engines
/// give a single file, and for a streaming Project the limit of its profile.
pub(in crate::wasm) fn limit(program: &ResolvedProgram) -> usize {
    if crate::stdin_stream_ops::resolved_program_uses(program) {
        crate::command_io_ops::MAX_OUTPUT_BYTES as usize
    } else {
        crate::source_command::OUTPUT_BYTES
    }
}

/// Packages without a staging runtime refuse a program that writes output and
/// name the ones that have it.
pub(in crate::wasm) fn refusal(program: &ResolvedProgram) -> Option<Diagnostic> {
    writes(program).then(|| {
        Diagnostic::io(
            "SPX-W116",
            "this WebAssembly package has no way to publish program output",
        )
        .with_help(
            "a file that permits only `process.stdout.write`, `process.stderr.write`, `process.args.read`, `process.stdin.read`, `process.environment.read`, `clock.read` and `fs.read` prints from `--target web` without `--export`; for the output of one `i64` or `bool` function, build with `--target web --profile text-toolkit-v1 --export <id>`",
        )
    })
}

/// Whether any body of `program` writes output.
pub(in crate::wasm) fn writes(program: &ResolvedProgram) -> bool {
    let mut pending = Vec::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        pending.push(&function.body);
    }
    while let Some(expression) = pending.pop() {
        if write(expression).is_some() {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

/// Where the emitter finds the function that stages a write: the import, or the
/// function of `output_memory.txt` before it.
pub(super) fn import_id() -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::new(crate::host_io_ops::STDOUT_WRITE_ID))
}

pub(super) fn import_type(
    types: &mut Vec<Signature>,
    type_indexes: &mut HashMap<Signature, u32>,
) -> u32 {
    let signature = Signature {
        params: vec![I64, I32],
        results: vec![I32],
    };
    intern_type(signature, types, type_indexes)
}

pub(super) fn insert_index(indexes: &mut HashMap<FunctionExecutionId, u32>, index: u32) {
    indexes.insert(import_id(), index);
}

impl Emitter<'_> {
    /// Whether this module has the staging import.
    pub(super) fn stages_output(&self) -> bool {
        self.function_indexes.contains_key(&import_id())
    }

    /// Stage one write. The import answers zero or a refusal; the value is the
    /// byte count, which the carrier already holds.
    pub(super) fn emit_text_output(
        &mut self,
        expression: &ResolvedExpr,
    ) -> Result<Value, Diagnostic> {
        let (mut flags, bytes) =
            write(expression).ok_or_else(|| error("text output is not one write"))?;
        let import = *self
            .function_indexes
            .get(&import_id())
            .ok_or_else(|| error("text output requires the text-toolkit-v1 profile"))?;
        // The default loader reads every kind of carrier.
        if self.standalone_strings && self.is_array_slice(bytes)? {
            flags |= MEMORY;
        }
        let value = self.emit_expr(bytes)?;
        self.require_scalar(&value, &ResolvedType::SliceU8, "text output argument")?;
        require_type(&expression.ty, &ResolvedType::Usize, "text output result")?;
        self.apply_call_commit(&expression.id)?;
        self.get_scalar(&value);
        self.output.push(0x41);
        write_i64(self.output, i64::from(flags & !APPEND));
        self.output.push(0x10);
        write_u32(self.output, import);
        if self.checks_host_memory() {
            self.output.push(0x22); // local.tee
            write_u32(self.output, self.plan.status);
            self.output.push(0x41);
            write_i64(self.output, i64::from(host_memory::STATUS));
            self.output.push(0x46); // i32.eq
            self.fail_without_memory_if(&expression.id)?;
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
        }
        if flags & APPEND == 0 {
            self.fail_unplanned_if(OVER_BUDGET_STATUS, &expression.id)?;
        } else {
            self.output.push(0x22); // local.tee
            write_u32(self.output, self.plan.status);
            self.output.extend([0x04, 0x40, 0x20]);
            write_u32(self.output, self.plan.status);
            self.output.push(0x41);
            write_i64(self.output, i64::from(OVER_BUDGET_STATUS));
            self.output.push(0x47); // i32.ne
            self.trap_if();
            self.emit_failure_cleanup(&expression.id, StatusLane::OperationFailure)?;
            self.output.push(0x0c);
            write_u32(
                self.output,
                self.control_depth + self.status_exit_extra_depth,
            );
            self.output.push(0x0b);
        }
        let local = self.plan.expr_scalar(expression)?;
        self.get_scalar(&value);
        self.output.extend([0xa7, 0xad, 0x21]); // the low 32 bits are the length
        write_u32(self.output, local);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::Usize,
        })
    }

    /// As `refuse_if`, for a module that otherwise has no capacity exit.
    pub(super) fn fail_unplanned_if(
        &mut self,
        status: i32,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        self.unplanned_failure = true;
        self.refuse_if(status, site)
    }

    /// Whether texts or `Bytes` of this module can be longer than a buffer.
    pub(super) fn holds_long_texts(&self) -> bool {
        use crate::string_ops::StringOp;
        !self.standalone_strings
            && (self.takes_web_input()
                || [StringOp::Concat, StringOp::FileReadText]
                    .map(|operation| FunctionExecutionId::Monomorphic(operation.resolved_id()))
                    .iter()
                    .any(|operation| self.function_indexes.contains_key(operation)))
    }

    /// A text of the default package, and its standard input, can be longer than a
    /// buffer. A copy of the bytes is refused as in the other engines. Programs
    /// without the text runtime and without input have none so long.
    pub(super) fn text_copy_bound(
        &mut self,
        view: &Value,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        if !self.holds_long_texts() {
            return Ok(());
        }
        self.get_scalar(view);
        self.output.extend([0xa7, 0x41]); // the low 32 bits are the length
        write_i64(
            self.output,
            crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES as i64,
        );
        self.output.push(0x4b); // i32.gt_u
        self.fail_unplanned_if(STATUS_BYTE_BUFFER_CAPACITY_EXCEEDED, site)
    }

    /// Extends the condition of the frame's capacity exit with the other
    /// unplanned failures of this module. After a planned failure exit, no
    /// canonical flag is still set.
    pub(super) fn or_status_over_output_budget(&mut self) {
        let budget = self.stages_output().then_some(OVER_BUDGET_STATUS);
        let copy = (!self.standalone_strings).then_some(STATUS_BYTE_BUFFER_CAPACITY_EXCEEDED);
        let memory = self.checks_host_memory().then_some(host_memory::STATUS);
        for status in budget.into_iter().chain(copy).chain(memory) {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.output.push(0x41);
            write_i64(self.output, i64::from(status));
            self.output.extend([0x46, 0x72]); // i32.eq, i32.or
        }
    }

    /// Array slices carry a guest address and text slices a String token. Only
    /// authenticated HIR tells them apart.
    fn is_array_slice(&self, bytes: &ResolvedExpr) -> Result<bool, Diagnostic> {
        match &bytes.kind {
            ResolvedExprKind::BorrowPlace { operation, .. } => match operation.as_str() {
                crate::byte_ops::ARRAY_AS_SLICE_ID => Ok(true),
                crate::byte_ops::STR_AS_BYTES_ID => Ok(false),
                _ => Err(error("text output has an unsupported view")),
            },
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                use crate::hir::ByteSliceRootKind as Root;
                match self
                    .program
                    .declarations
                    .byte_slice_provenance(&place.root)
                    .map(|provenance| provenance.root_kind)
                {
                    Some(Root::FixedArray) => Ok(true),
                    Some(Root::OwnedString | Root::BorrowedStr) => Ok(false),
                    _ => Err(error("text output view lacks an authenticated root")),
                }
            }
            _ => Err(error("text output view lacks a retained place root")),
        }
    }
}
