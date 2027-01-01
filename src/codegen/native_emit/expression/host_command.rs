//! Native lowering of the closed host-command operation family: Language
//! Command I/O v1 (arguments, stdin, two-channel output) and Bounded Language
//! Network I/O v1.
//!
//! `emit_host_command_expr` moved here verbatim from `expression.rs`; the
//! network arm now delegates to `emit_network_command_expr` instead of
//! failing closed.

use crate::codegen::native_bytes::NativeBytesProducer as _;
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExpr, ResolvedExprKind, ResolvedType};

use super::super::{backend_error, CEmitter, COutput, CValue, NativeOutputProfile};

// `format!` resolves to the bounded codegen macro declared before
// `mod native_emit`; it must never fall back to `std::format!` here.
impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_line_charge(&mut self, index: u8) -> Result<(), Diagnostic> {
        if self.line_charge(index) {
            self.emit_operation_failure_check()?;
        }
        Ok(())
    }

    pub(super) fn line_charge(&mut self, index: u8) -> bool {
        let charged = matches!(
            self.output_profile,
            NativeOutputProfile::BudgetedLine(_) | NativeOutputProfile::PolicyLine(..)
        );
        if charged {
            self.line(&format!(
                "spx_status = spx_line_charge_v1(spx_ctx, UINT32_C({index}));"
            ));
        }
        charged
    }

    pub(super) fn emit_host_command_expr(
        &mut self,
        expr: &ResolvedExpr,
    ) -> Result<CValue, Diagnostic> {
        let value = match &expr.kind {
            ResolvedExprKind::HostCommandCall(call) => {
                use hir::ResolvedHostCommandOperation as Operation;

                if !self.output_profile.is_language_command()
                    && self.output_profile != NativeOutputProfile::FilesystemCommandIo
                    && self.output_profile != NativeOutputProfile::FilesystemCommandIoV2
                    && self.output_profile != NativeOutputProfile::FilesystemCommandIoV3
                {
                    return Err(backend_error(format!(
                        "`{}` needs a host that this native build does not have",
                        crate::command_io_ops::name(call.operation)
                    ))
                    .with_help(crate::source_command::PROFILE_HELP));
                }
                if call.expression != expr.id {
                    return Err(backend_error(
                        "command I/O call identity disagrees with its expression",
                    ));
                }
                let expected = crate::command_io_ops::return_type(call.operation);
                self.require_type(&expr.ty, &expected, "command I/O result")?;
                match call.operation {
                    Operation::StdinStreamOpen | Operation::StdinStreamNext => {
                        self.emit_stdin_stream_host(expr, call)?
                    }
                    Operation::ProcessRun | Operation::ProcessRunChecked => {
                        self.emit_process_command_expr(expr, call)?
                    }
                    Operation::EnvLen | Operation::EnvNameUtf8 | Operation::EnvValueUtf8 => {
                        if !matches!(
                            self.output_profile,
                            NativeOutputProfile::EnvironmentCommandIo
                                | NativeOutputProfile::ProcessCommandIo
                                | NativeOutputProfile::DeclaredInputs
                                | NativeOutputProfile::SourceCommand
                        ) {
                            return Err(backend_error(
                                "environment operation requires its additive native profile",
                            ));
                        }
                        let temporary = self.temporary(&expected)?;
                        let helper = match call.operation {
                            Operation::EnvLen => "spx_host_env_len_v1",
                            Operation::EnvNameUtf8 => "spx_host_env_name_utf8_v1",
                            _ => "spx_host_env_value_utf8_v1",
                        };
                        if call.operation == Operation::EnvLen {
                            self.line(&format!("spx_status = {helper}(spx_ctx, &{temporary});"));
                        } else {
                            let [argument] = call.args.as_slice() else {
                                return Err(backend_error(
                                    "environment lookup arity disagrees with HIR",
                                ));
                            };
                            let value = self.emit_expr(argument)?;
                            self.require_type(
                                &value.ty,
                                &ResolvedType::Usize,
                                "environment index",
                            )?;
                            self.line(&format!(
                                "spx_status = {helper}(spx_ctx, {}, &{temporary});",
                                value.code
                            ));
                        }
                        self.emit_operation_failure_check()?;
                        if let Some(plan) = self.bytes_plan {
                            for line in plan.apply_at(&expr.id)?.lines() {
                                self.line(line);
                            }
                        }
                        CValue {
                            code: temporary,
                            ty: expected,
                        }
                    }
                    Operation::NetConnect
                    | Operation::NetSend
                    | Operation::NetRecv
                    | Operation::NetStreamStdout
                    | Operation::NetWait
                    | Operation::NetClose => self.emit_network_command_expr(expr, call)?,
                    Operation::FileRead
                    | Operation::FileWriteNew
                    | Operation::FileStat
                    | Operation::FileList
                    | Operation::FileListChecked
                    | Operation::FileCreateDir
                    | Operation::FileRemove
                    | Operation::FileWriteAtomic
                    | Operation::FileWriteAtomicChecked => {
                        self.emit_filesystem_command_expr(expr, call)?
                    }
                    Operation::HttpsGet | Operation::HttpsPost => {
                        self.emit_https_command_expr(expr, call)?
                    }
                    // Every native entry refuses this earlier; see
                    // `source_command::refuse_https_redirect`.
                    Operation::HttpsGetRedirect => {
                        return Err(backend_error(crate::source_command::HTTPS_REDIRECT_REFUSAL));
                    }
                    Operation::HttpsGetPublic => {
                        return Err(backend_error(crate::source_command::HTTPS_PUBLIC_REFUSAL));
                    }
                    Operation::HostRandomBytes | Operation::HostUuidV4 => {
                        return Err(backend_error(crate::random_ops::NATIVE_REFUSAL));
                    }
                    Operation::NetTlsConnect
                    | Operation::NetListen
                    | Operation::NetAccept
                    | Operation::NetTlsAccept
                    | Operation::NetCloseListener => {
                        return Err(backend_error(
                            "TLS and listen operations are currently hosted-provider only",
                        ));
                    }
                    Operation::ArgsLen => {
                        if !call.args.is_empty() {
                            return Err(backend_error("args_len arity disagrees with HIR"));
                        }
                        let temporary = self.temporary(&ResolvedType::Usize)?;
                        if self.line_charge(0) {
                            self.emit_refusal_check()?;
                        }
                        self.line(&format!(
                            "spx_status = spx_host_args_len_v1(spx_ctx, &{temporary});"
                        ));
                        // `args_len` never fails, so the cleanup plan holds no
                        // failure exit for it. Exact routing must not ask for one.
                        if !self.exact_terminal_routes() {
                            self.emit_operation_failure_check()?;
                        }
                        CValue {
                            code: temporary,
                            ty: ResolvedType::Usize,
                        }
                    }
                    Operation::ClockRead => {
                        if !matches!(
                            self.output_profile,
                            NativeOutputProfile::SourceCommand
                                | NativeOutputProfile::DeclaredInputs
                                | NativeOutputProfile::LineCommandIo
                                | NativeOutputProfile::BudgetedLine(_)
                                | NativeOutputProfile::PolicyLine(..)
                        ) {
                            return Err(backend_error(
                                "clock_read is outside this native command profile",
                            ));
                        }
                        let temporary = self.temporary(&ResolvedType::I64)?;
                        self.line(&format!(
                            "spx_status = spx_host_clock_read_v1(spx_ctx, &{temporary});"
                        ));
                        self.emit_operation_failure_check()?;
                        CValue {
                            code: temporary,
                            ty: ResolvedType::I64,
                        }
                    }
                    Operation::ArgUtf8 => {
                        let [argument] = call.args.as_slice() else {
                            return Err(backend_error("arg_utf8 arity disagrees with HIR"));
                        };
                        let argument = self.emit_expr(argument)?;
                        self.require_type(&argument.ty, &ResolvedType::Usize, "arg_utf8 index")?;
                        let temporary = self.temporary(&ResolvedType::Str)?;
                        self.emit_line_charge(0)?;
                        self.line(&format!(
                            "spx_status = spx_host_arg_utf8_v1(spx_ctx, {}, &{temporary});",
                            argument.code
                        ));
                        self.emit_operation_failure_check()?;
                        CValue {
                            code: temporary,
                            ty: ResolvedType::Str,
                        }
                    }
                    Operation::StdinRead => {
                        if !call.args.is_empty() {
                            return Err(backend_error("stdin_read arity disagrees with HIR"));
                        }
                        let plan = self.bytes_plan.ok_or_else(|| {
                            backend_error("stdin_read owned result has no cleanup plan")
                        })?;
                        let temporary = plan
                            .value(&crate::cleanup_plan::StorageId::Temporary(expr.id.clone()))?
                            .to_owned();
                        self.emit_line_charge(1)?;
                        self.line(&format!(
                            "spx_status = spx_host_stdin_read_v1(spx_ctx, &{temporary});"
                        ));
                        self.emit_operation_failure_check()?;
                        let transitions = plan.apply_at(&expr.id)?;
                        for line in transitions.lines() {
                            self.line(line);
                        }
                        CValue {
                            code: plan
                                .result_at(&expr.id)
                                .ok_or_else(|| {
                                    backend_error(
                                        "stdin_read has no canonical owned result transfer",
                                    )
                                })?
                                .to_owned(),
                            ty: ResolvedType::Bytes,
                        }
                    }
                    Operation::StderrWrite => {
                        let [argument] = call.args.as_slice() else {
                            return Err(backend_error("stderr_write arity disagrees with HIR"));
                        };
                        let value = self.emit_expr(argument)?;
                        self.require_type(
                            &value.ty,
                            &ResolvedType::SliceU8,
                            "stderr_write argument",
                        )?;
                        let temporary = self.temporary(&ResolvedType::Usize)?;
                        self.emit_stderr_write(argument, &value.code, &temporary)?;
                        CValue {
                            code: temporary,
                            ty: ResolvedType::Usize,
                        }
                    }
                    Operation::StdoutAppend | Operation::StderrAppend => {
                        let [argument] = call.args.as_slice() else {
                            return Err(backend_error("command append arity disagrees with HIR"));
                        };
                        let resource_text_view = self.is_resource_text_slice(argument);
                        let value = self.emit_expr(argument)?;
                        self.require_type(
                            &value.ty,
                            &ResolvedType::SliceU8,
                            "command append argument",
                        )?;
                        let temporary = self.temporary(&ResolvedType::Usize)?;
                        let helper = match (call.operation, resource_text_view) {
                            (Operation::StdoutAppend, true) => {
                                "spx_host_command_stdout_append_resource_str_v1"
                            }
                            (Operation::StderrAppend, true) => {
                                "spx_host_command_stderr_append_resource_str_v1"
                            }
                            (Operation::StdoutAppend, false) => "spx_host_command_stdout_append_v1",
                            (Operation::StderrAppend, false) => "spx_host_command_stderr_append_v1",
                            _ => unreachable!("append operation was matched above"),
                        };
                        self.emit_line_charge(if call.operation == Operation::StdoutAppend {
                            2
                        } else {
                            3
                        })?;
                        self.line(&format!(
                            "spx_status = {helper}(spx_ctx, {}, &{temporary});",
                            value.code
                        ));
                        self.emit_operation_failure_check()?;
                        if let Some(plan) = self.bytes_plan {
                            let transitions = plan.apply_at(&expr.id)?;
                            for line in transitions.lines() {
                                self.line(line);
                            }
                        }
                        CValue {
                            code: temporary,
                            ty: ResolvedType::Usize,
                        }
                    }
                }
            }
            _ => unreachable!("non-HostCommandCall expression reached emit_host_command_expr"),
        };
        self.require_type(&value.ty, &expr.ty, "expression")?;
        Ok(value)
    }

    fn emit_https_command_expr(
        &mut self,
        expr: &ResolvedExpr,
        call: &hir::ResolvedHostCommandCall,
    ) -> Result<CValue, Diagnostic> {
        use hir::ResolvedHostCommandOperation as Operation;

        let source_get = self.output_profile == NativeOutputProfile::SourceCommand
            && call.operation == Operation::HttpsGet;
        if (!source_get && self.output_profile != NativeOutputProfile::HttpsCommandIo)
            || !matches!(call.operation, Operation::HttpsGet | Operation::HttpsPost)
            || call.args.len()
                != if call.operation == Operation::HttpsGet {
                    2
                } else {
                    3
                }
        {
            return Err(backend_error(
                "HTTPS operations require the native HTTPS command profile",
            ));
        }
        let url = self.emit_expr(&call.args[0])?;
        self.require_type(&url.ty, &ResolvedType::SliceU8, "HTTPS URL")?;
        let (body, max) = if call.operation == Operation::HttpsPost {
            let body = self.emit_expr(&call.args[1])?;
            self.require_type(&body.ty, &ResolvedType::SliceU8, "https_post body")?;
            (Some(body), self.emit_expr(&call.args[2])?)
        } else {
            (None, self.emit_expr(&call.args[1])?)
        };
        self.require_type(&max.ty, &ResolvedType::Usize, "HTTPS response bound")?;
        let plan = self
            .bytes_plan
            .ok_or_else(|| backend_error("https_get owned result has no cleanup plan"))?;
        let temporary = plan
            .value(&crate::cleanup_plan::StorageId::Temporary(expr.id.clone()))?
            .to_owned();
        let helper = if call.operation == Operation::HttpsPost {
            "spx_host_https_post_v1"
        } else {
            "spx_host_https_get_v1"
        };
        let arguments = body.map_or_else(
            || format!("{}, {}", url.code, max.code),
            |body| format!("{}, {}, {}", url.code, body.code, max.code),
        );
        self.line(&format!(
            "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
        ));
        self.emit_operation_failure_check()?;
        let transitions = plan.apply_at(&expr.id)?;
        for line in transitions.lines() {
            self.line(line);
        }
        Ok(CValue {
            code: plan
                .result_at(&expr.id)
                .ok_or_else(|| backend_error("HTTPS call has no canonical owned result transfer"))?
                .to_owned(),
            ty: ResolvedType::Bytes,
        })
    }

    fn emit_process_command_expr(
        &mut self,
        expr: &ResolvedExpr,
        call: &hir::ResolvedHostCommandCall,
    ) -> Result<CValue, Diagnostic> {
        use hir::ResolvedHostCommandOperation as Operation;

        let helper = match call.operation {
            Operation::ProcessRun => "spx_host_process_run_v1",
            Operation::ProcessRunChecked => "spx_host_process_run_checked_v1",
            _ => {
                return Err(backend_error(
                    "non-process operation reached process lowering",
                ));
            }
        };
        let name = crate::command_io_ops::name(call.operation);
        if self.output_profile != NativeOutputProfile::ProcessCommandIo || call.args.len() != 8 {
            return Err(backend_error(format!(
                "{name} requires Process I/O v1 and eight arguments"
            )));
        }
        let mut staged = Vec::with_capacity(8);
        for (index, argument) in call.args.iter().enumerate() {
            let value = self.emit_expr(argument)?;
            if !crate::process_ops::accepts_resolved(index, &value.ty) {
                return Err(backend_error(format!(
                    "{name} argument type disagrees with HIR"
                )));
            }
            // Freeze each argument before evaluating a later effectful expression.
            let temporary = self.temporary(&value.ty)?;
            self.line(&format!("{temporary} = {};", value.code));
            staged.push(temporary);
        }
        let arguments = staged.join(", ");
        let plan = self
            .bytes_plan
            .ok_or_else(|| backend_error("process result has no cleanup plan"))?;
        let temporary = plan
            .value(&crate::cleanup_plan::StorageId::Temporary(expr.id.clone()))?
            .to_owned();
        self.line(&format!(
            "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
        ));
        self.emit_operation_failure_check()?;
        for line in plan.apply_at(&expr.id)?.lines() {
            self.line(line);
        }
        Ok(CValue {
            code: plan
                .result_at(&expr.id)
                .ok_or_else(|| backend_error("process result lacks canonical transfer"))?
                .to_owned(),
            ty: ResolvedType::Bytes,
        })
    }

    /// Lower one callback-backed filesystem operation. The generated helper
    /// is the sole path to host authority; semantic C receives neither a path
    /// API nor a filesystem context directly.
    fn emit_filesystem_command_expr(
        &mut self,
        expr: &ResolvedExpr,
        call: &hir::ResolvedHostCommandCall,
    ) -> Result<CValue, Diagnostic> {
        use crate::filesystem_ops as ops;
        use hir::ResolvedHostCommandOperation as Operation;

        if self.output_profile != NativeOutputProfile::FilesystemCommandIo
            && self.output_profile != NativeOutputProfile::FilesystemCommandIoV2
            && self.output_profile != NativeOutputProfile::FilesystemCommandIoV3
            && self.output_profile != NativeOutputProfile::DeclaredInputs
            && self.output_profile != NativeOutputProfile::SourceCommand
            || !ops::is_filesystem(call.operation)
        {
            return Err(backend_error(
                "filesystem operation requires the native filesystem-command profile",
            ));
        }
        let name = ops::name(call.operation);
        if call.operation == Operation::FileListChecked
            && self.output_profile != NativeOutputProfile::FilesystemCommandIoV3
        {
            return Err(backend_error(format!(
                "{name} requires the native filesystem v3 command profile"
            )));
        }
        if call.args.len() != ops::arity(call.operation) {
            return Err(backend_error(format!("{name} arity disagrees with HIR")));
        }
        let mut staged = Vec::with_capacity(call.args.len());
        for (index, argument) in call.args.iter().enumerate() {
            let value = self.emit_expr(argument)?;
            let expected = if ops::accepts_resolved(call.operation, index, &ResolvedType::SliceU8) {
                ResolvedType::SliceU8
            } else {
                ResolvedType::Usize
            };
            self.require_type(&value.ty, &expected, &format!("{name} argument {index}"))?;
            staged.push(value.code);
        }
        let v2 = matches!(
            self.output_profile,
            NativeOutputProfile::FilesystemCommandIoV2 | NativeOutputProfile::FilesystemCommandIoV3
        );
        let helper = match call.operation {
            Operation::FileRead => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_read_v3"
                } else if v2 {
                    "spx_host_file_read_v2"
                } else {
                    "spx_host_file_read_v1"
                }
            }
            Operation::FileWriteNew => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_write_new_v3"
                } else if v2 {
                    "spx_host_file_write_new_v2"
                } else {
                    "spx_host_file_write_new_v1"
                }
            }
            Operation::FileStat => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_stat_v3"
                } else {
                    "spx_host_file_stat_v2"
                }
            }
            Operation::FileList => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_list_v3"
                } else {
                    "spx_host_file_list_v2"
                }
            }
            Operation::FileListChecked => "spx_host_file_list_checked_v3",
            Operation::FileCreateDir => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_create_dir_v3"
                } else {
                    "spx_host_file_create_dir_v2"
                }
            }
            Operation::FileRemove => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_remove_v3"
                } else {
                    "spx_host_file_remove_v2"
                }
            }
            Operation::FileWriteAtomic => {
                if self.output_profile == NativeOutputProfile::FilesystemCommandIoV3 {
                    "spx_host_file_write_atomic_v3"
                } else {
                    "spx_host_file_write_atomic_v2"
                }
            }
            Operation::FileWriteAtomicChecked => "spx_host_file_write_atomic_checked_v1",
            _ => unreachable!("filesystem operation membership was checked above"),
        };
        let arguments = staged.join(", ");
        if matches!(
            call.operation,
            Operation::FileRead | Operation::FileList | Operation::FileListChecked
        ) {
            let plan = self
                .bytes_plan
                .ok_or_else(|| backend_error("filesystem owned result has no cleanup plan"))?;
            let temporary = plan
                .value(&crate::cleanup_plan::StorageId::Temporary(expr.id.clone()))?
                .to_owned();
            self.line(&format!(
                "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
            ));
            self.emit_operation_failure_check()?;
            let transitions = plan.apply_at(&expr.id)?;
            for line in transitions.lines() {
                self.line(line);
            }
            return Ok(CValue {
                code: plan
                    .result_at(&expr.id)
                    .ok_or_else(|| {
                        backend_error("filesystem call has no canonical owned result transfer")
                    })?
                    .to_owned(),
                ty: ResolvedType::Bytes,
            });
        }
        let temporary = self.temporary(&ResolvedType::Usize)?;
        self.line(&format!(
            "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
        ));
        self.emit_operation_failure_check()?;
        if let Some(plan) = self.bytes_plan {
            let transitions = plan.apply_at(&expr.id)?;
            for line in transitions.lines() {
                self.line(line);
            }
        }
        Ok(CValue {
            code: temporary,
            ty: ResolvedType::Usize,
        })
    }

    /// Lower one network operation: arguments evaluate left to right, the host
    /// helper runs, a failed status aborts to the epilogue before any owned
    /// slot initializes, and `net_recv` then follows the `stdin_read` owned
    /// result plan exactly.
    fn emit_network_command_expr(
        &mut self,
        expr: &ResolvedExpr,
        call: &hir::ResolvedHostCommandCall,
    ) -> Result<CValue, Diagnostic> {
        use crate::network_io_ops as ops;
        use hir::ResolvedHostCommandOperation as Operation;

        if self.output_profile != NativeOutputProfile::NetworkCommandIo {
            return Err(backend_error(
                "network operation requires the native network-command profile",
            ));
        }
        if !ops::is_network(call.operation) {
            return Err(backend_error(
                "non-network operation reached network lowering",
            ));
        }
        let name = ops::name(call.operation);
        if call.args.len() != ops::arity(call.operation) {
            return Err(backend_error(format!("{name} arity disagrees with HIR")));
        }
        let mut staged = Vec::with_capacity(call.args.len());
        for (index, argument) in call.args.iter().enumerate() {
            let value = self.emit_expr(argument)?;
            let expected = if ops::accepts_resolved(call.operation, index, &ResolvedType::SliceU8) {
                ResolvedType::SliceU8
            } else {
                ResolvedType::Usize
            };
            self.require_type(&value.ty, &expected, &format!("{name} argument {index}"))?;
            staged.push(value.code);
        }
        let helper = match call.operation {
            Operation::NetConnect => "spx_host_net_connect_v1",
            Operation::NetSend => "spx_host_net_send_v1",
            Operation::NetRecv => "spx_host_net_recv_v1",
            Operation::NetStreamStdout => "spx_host_net_stream_stdout_v1",
            Operation::NetWait => "spx_host_net_wait_v1",
            Operation::NetClose => "spx_host_net_close_v1",
            _ => unreachable!("network operation membership was checked above"),
        };
        let arguments = staged.join(", ");
        if call.operation == Operation::NetRecv {
            let plan = self
                .bytes_plan
                .ok_or_else(|| backend_error("net_recv owned result has no cleanup plan"))?;
            let temporary = plan
                .value(&crate::cleanup_plan::StorageId::Temporary(expr.id.clone()))?
                .to_owned();
            self.line(&format!(
                "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
            ));
            self.emit_operation_failure_check()?;
            let transitions = plan.apply_at(&expr.id)?;
            for line in transitions.lines() {
                self.line(line);
            }
            return Ok(CValue {
                code: plan
                    .result_at(&expr.id)
                    .ok_or_else(|| {
                        backend_error("net_recv has no canonical owned result transfer")
                    })?
                    .to_owned(),
                ty: ResolvedType::Bytes,
            });
        }
        let temporary = self.temporary(&ResolvedType::Usize)?;
        self.line(&format!(
            "spx_status = {helper}(spx_ctx, {arguments}, &{temporary});"
        ));
        self.emit_operation_failure_check()?;
        if let Some(plan) = self.bytes_plan {
            let transitions = plan.apply_at(&expr.id)?;
            for line in transitions.lines() {
                self.line(line);
            }
        }
        Ok(CValue {
            code: temporary,
            ty: ResolvedType::Usize,
        })
    }
}
