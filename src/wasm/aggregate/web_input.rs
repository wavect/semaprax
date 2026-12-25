//! Arguments and standard input of the default Web package.
//!
//! The host holds the bytes that `input_runtime.js` checked, and each operation
//! is one import. A failure is the zero that no carrier is: the module gives it a
//! private wire status, which the runtime reports as `semaprax.command-input.v1`.

use super::*;
use crate::command_io_ops::{ARGS_LEN_ID, ARG_UTF8_ID, STDIN_READ_ID};
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Op};

/// The imports, in index order.
pub(in crate::wasm) const IMPORT_NAMES: [&str; 3] =
    ["spx_args_len_v1", "spx_arg_utf8_v1", "spx_stdin_read_v1"];
const DECLARATIONS: [&str; 3] = [ARGS_LEN_ID, ARG_UTF8_ID, STDIN_READ_ID];
/// Private wire statuses of `arg_utf8` past the last argument and of a second
/// `stdin_read`.
pub(in crate::wasm) const NO_ARGUMENT_STATUS: i32 = 73;
pub(in crate::wasm) const SECOND_READ_STATUS: i32 = 74;

/// Which import `operation` is.
pub(super) fn position(operation: Op) -> Option<usize> {
    match operation {
        Op::ArgsLen => Some(0),
        Op::ArgUtf8 => Some(1),
        Op::StdinRead => Some(2),
        _ => None,
    }
}

pub(in crate::wasm) fn is_effect(effect: &str) -> bool {
    effect == crate::command_io_ops::ARGS_READ_EFFECT
        || effect == crate::command_io_ops::STDIN_READ_EFFECT
}

/// Whether any body of `program` reads arguments or standard input.
pub(in crate::wasm) fn uses(program: &ResolvedProgram) -> bool {
    executable_functions(program).iter().any(|(function, _)| {
        let mut pending = vec![&function.body];
        pending.extend(function.requires.iter().chain(&function.ensures));
        while let Some(expression) = pending.pop() {
            if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
                if position(call.operation).is_some() {
                    return true;
                }
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
        false
    })
}

/// Refuses host operations of a module that nobody supplies them to.
pub(in crate::wasm) fn refusal() -> Diagnostic {
    Diagnostic::io(
        "SPX-W114",
        "command I/O operations require the Language Command I/O v1 WebAssembly lane",
    )
    .with_help(
        "a single file builds for `--target web` without `--export` if it permits only `process.args.read`, `process.stdin.read`, `process.stdout.write` and `process.stderr.write`; run any other with `semaprax run`",
    )
}

pub(super) fn import_types(
    types: &mut Vec<Signature>,
    type_indexes: &mut HashMap<Signature, u32>,
) -> [u32; 3] {
    [Vec::new(), vec![I64], Vec::new()].map(|params| {
        let signature = Signature {
            params,
            results: vec![I64],
        };
        intern_type(signature, types, type_indexes)
    })
}

fn import_id(position: usize) -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::new(DECLARATIONS[position]))
}

/// `first` is the index of the first import.
pub(super) fn insert_indexes(indexes: &mut HashMap<FunctionExecutionId, u32>, first: u32) {
    for (position, index) in (0..IMPORT_NAMES.len()).zip(first..) {
        indexes.insert(import_id(position), index);
    }
}

impl Emitter<'_> {
    /// Whether this module takes its input from the default Web package.
    pub(super) fn takes_web_input(&self) -> bool {
        self.function_indexes.contains_key(&import_id(0))
    }

    pub(super) fn emit_web_input(
        &mut self,
        expression: &ResolvedExpr,
        call: &ResolvedHostCommandCall,
    ) -> Result<Value, Diagnostic> {
        let position =
            position(call.operation).ok_or_else(|| error("operation reads no Web input"))?;
        let import = *self
            .function_indexes
            .get(&import_id(position))
            .ok_or_else(|| error("Web input import missing"))?;
        if call.args.len() != crate::command_io_ops::arity(call.operation) {
            return Err(error("Web input operation arity mismatch"));
        }
        let (ty, failure) = match call.operation {
            Op::ArgsLen => (ResolvedType::Usize, None),
            Op::ArgUtf8 => (ResolvedType::Str, Some(NO_ARGUMENT_STATUS)),
            _ => (ResolvedType::Bytes, Some(SECOND_READ_STATUS)),
        };
        require_type(&expression.ty, &ty, "Web input result")?;
        let index = match call.args.as_slice() {
            [index] => {
                let index = self.emit_expr(index)?;
                self.require_scalar(&index, &ResolvedType::Usize, "arg_utf8 index")?;
                Some(index)
            }
            _ => None,
        };
        self.apply_call_commit(&expression.id)?;
        if let Some(index) = &index {
            self.get_scalar(index);
        }
        self.output.push(0x10);
        write_u32(self.output, import);
        let local = self.plan.expr_scalar(expression)?;
        self.output.push(0x21);
        write_u32(self.output, local);
        if let Some(status) = failure {
            self.output.push(0x20);
            write_u32(self.output, local);
            self.output.extend([0x50, 0x04, 0x40, 0x41]); // i64.eqz, if, i32.const
            write_i64(self.output, i64::from(status));
            self.output.push(0x21);
            write_u32(self.output, self.plan.status);
            self.emit_failure_cleanup(&expression.id, StatusLane::OperationFailure)?;
            self.output.push(0x0c);
            write_u32(
                self.output,
                self.control_depth + self.status_exit_extra_depth,
            );
            self.output.push(0x0b);
        }
        Ok(Value::Scalar { local, ty })
    }
}
