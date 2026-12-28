//! Streaming standard input of a Project command in the default Web package.
//!
//! A reader is one owned host handle, like a `Box`: it moves through locals and
//! out slots, and only the cleanup plan ends it. The host fills one buffer; the
//! module sees a chunk as a slice carrier of the host. A failed read is the zero
//! that no handle is, and the module gives it [`READ_FAILED_STATUS`].

use super::*;
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Op};
use crate::stdin_stream_ops::{is_reader, reader, DROP_ID, EOF_ID};

/// An owner whose carrier is one host handle, and whose move clears its source.
pub(super) fn is_handle_owner(ty: &ResolvedType) -> bool {
    crate::cleanup::is_owned_bounded_box_type(ty) || is_reader(ty)
}

/// Private wire status of a failed read: the runtime reports it as
/// `semaprax.command-input.v1` code 3.
pub(in crate::wasm) const READ_FAILED_STATUS: i32 = 76;

impl Emitter<'_> {
    /// Calls the import of one stream operation, which gives an `i64`.
    fn call_stream_import(
        &mut self,
        declaration: &str,
        reader: Option<&Value>,
    ) -> Result<(), Diagnostic> {
        let import = self.web_import(declaration)?;
        if let Some(reader) = reader {
            require_type(value_type(reader), &self::reader(), "stdin reader")?;
            self.get_scalar(reader);
        }
        self.output.push(0x10);
        write_u32(self.output, import);
        Ok(())
    }

    /// `stdin_stream_open` and `stdin_stream_next`.
    pub(super) fn emit_stdin_stream_host(
        &mut self,
        expression: &ResolvedExpr,
        call: &ResolvedHostCommandCall,
    ) -> Result<Value, Diagnostic> {
        require_type(&expression.ty, &reader(), "stdin reader result")?;
        let staged = match (call.operation, call.args.as_slice()) {
            (Op::StdinStreamOpen, []) => None,
            (Op::StdinStreamNext, [argument]) => {
                let value = self.emit_expr(argument)?;
                self.require_scalar(&value, &reader(), "stdin stream reader")?;
                let epoch = crate::cleanup_plan::StorageId::CallArgument {
                    call: expression.id.clone(),
                    parameter_index: 0,
                    value_expression: argument.id.clone(),
                };
                let local = self
                    .plan
                    .cleanup_call_argument_carriers
                    .get(&epoch)
                    .copied()
                    .ok_or_else(|| error("stdin stream reader has no staged argument"))?;
                Some(Value::Scalar {
                    local,
                    ty: reader(),
                })
            }
            _ => return Err(error("stdin stream operation shape mismatch")),
        };
        self.call_stream_import(crate::command_io_ops::id(call.operation), staged.as_ref())?;
        let local = self.plan.expr_scalar(expression)?;
        self.output.push(0x22);
        write_u32(self.output, local);
        self.output.extend([0x50, 0x04, 0x40, 0x41]); // i64.eqz, if, i32.const
        write_i64(self.output, i64::from(READ_FAILED_STATUS));
        self.output.push(0x21);
        write_u32(self.output, self.plan.status);
        // The staged reader is still live here, so this exit of the plan ends it.
        self.emit_failure_cleanup(&expression.id, StatusLane::OperationFailure)?;
        self.output.push(0x0c);
        write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth,
        );
        self.output.push(0x0b);
        self.apply_call_commit(&expression.id)?;
        if let Some(staged) = &staged {
            self.clear_scalar(staged)?;
        }
        Ok(Value::Scalar {
            local,
            ty: reader(),
        })
    }

    /// `stdin_stream_chunk`: a view of the reader's buffer, which the loan rules
    /// keep apart from the next read.
    pub(super) fn emit_stdin_stream_chunk(
        &mut self,
        expression: &ResolvedExpr,
        operation: &DeclarationId,
        place: &crate::hir::Place,
    ) -> Result<Value, Diagnostic> {
        if !place.projections.is_empty() {
            return Err(error("stdin chunk requires the whole reader place"));
        }
        require_type(&expression.ty, &ResolvedType::SliceU8, "stdin chunk result")?;
        let source = self.place_value(place)?;
        self.call_stream_import(operation.as_str(), Some(&source))?;
        let local = self.plan.expr_scalar(expression)?;
        self.output.push(0x21);
        write_u32(self.output, local);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::SliceU8,
        })
    }

    /// `stdin_stream_eof`: 1 at the end of the input, and 0 before it.
    pub(super) fn emit_stdin_stream_eof(
        &mut self,
        expression: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        let [argument] = args else {
            return Err(error("stdin EOF requires one reader argument"));
        };
        require_type(&expression.ty, &ResolvedType::Bool, "stdin EOF result")?;
        let source = self.borrowed_call_argument(argument, false)?;
        self.call_stream_import(EOF_ID, Some(&source))?;
        let local = self.plan.expr_scalar(expression)?;
        self.output.extend([0xa7, 0x21]); // i32.wrap_i64
        write_u32(self.output, local);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::Bool,
        })
    }

    /// Ends the reader that a finalizer of the cleanup plan names.
    pub(super) fn emit_stdin_reader_drop(&mut self, value: &Value) -> Result<(), Diagnostic> {
        self.call_stream_import(DROP_ID, Some(value))?;
        self.output.push(0x1a);
        self.clear_scalar(value)
    }
}
