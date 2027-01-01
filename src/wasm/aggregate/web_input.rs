//! What the default Web package gives to a program: arguments, standard input, the
//! environment, the time and what `file_status` finds. `file_read_text` is an import of
//! `text_toolkit`.
//!
//! The host holds the bytes that `input_runtime.js`, `environment_runtime.js` and
//! `files_runtime.js` checked, and each operation is one import. A failure of a host
//! operation is the zero that no carrier is: the module gives it a private wire
//! status, which the runtime reports in the domain of the operation.

use super::*;
use crate::clock_ops;
use crate::command_io_ops::{ARGS_LEN_ID, ARG_UTF8_ID, STDIN_READ_ID};
use crate::environment_ops;
use crate::hir::{ResolvedHostCommandCall, ResolvedHostCommandOperation as Op};
use crate::random_ops;
use crate::stdin_stream_ops;
use crate::string_ops::{StringOp, FILE_READ_TEXT_ID, FILE_STATUS_ID};

/// One import: its name, its declaration and its parameters. Each gives an `i64`.
type Import = (&'static str, &'static str, &'static [u8]);

pub(in crate::wasm) const INPUT_IMPORT_NAMES: [&str; 3] =
    ["spx_args_len_v1", "spx_arg_utf8_v1", "spx_stdin_read_v1"];
pub(in crate::wasm) const ENVIRONMENT_IMPORT_NAMES: [&str; 3] = [
    "spx_env_len_v1",
    "spx_env_name_utf8_v1",
    "spx_env_value_utf8_v1",
];
pub(in crate::wasm) const FILE_STATUS_IMPORT_NAME: &str = "spx_file_status_v1";
pub(in crate::wasm) const CLOCK_IMPORT_NAME: &str = "spx_clock_read_v1";
const INPUT: [Import; 3] = [
    (INPUT_IMPORT_NAMES[0], ARGS_LEN_ID, &[]),
    (INPUT_IMPORT_NAMES[1], ARG_UTF8_ID, &[I64]),
    (INPUT_IMPORT_NAMES[2], STDIN_READ_ID, &[]),
];
const ENVIRONMENT: [Import; 3] = [
    (
        ENVIRONMENT_IMPORT_NAMES[0],
        environment_ops::id(Op::EnvLen),
        &[],
    ),
    (
        ENVIRONMENT_IMPORT_NAMES[1],
        environment_ops::id(Op::EnvNameUtf8),
        &[I64],
    ),
    (
        ENVIRONMENT_IMPORT_NAMES[2],
        environment_ops::id(Op::EnvValueUtf8),
        &[I64],
    ),
];
const FILE_STATUS: [Import; 1] = [(FILE_STATUS_IMPORT_NAME, FILE_STATUS_ID, &[I64])];
/// Open, next, chunk, eof and drop, in this order.
pub(in crate::wasm) const STREAM_IMPORT_NAMES: [&str; 5] = [
    "spx_stdin_stream_open_v1",
    "spx_stdin_stream_next_v1",
    "spx_stdin_stream_chunk_v1",
    "spx_stdin_stream_eof_v1",
    "spx_stdin_stream_drop_v1",
];
const STREAM: [Import; 5] = [
    (STREAM_IMPORT_NAMES[0], stdin_stream_ops::OPEN_ID, &[]),
    (STREAM_IMPORT_NAMES[1], stdin_stream_ops::NEXT_ID, &[I64]),
    (STREAM_IMPORT_NAMES[2], stdin_stream_ops::CHUNK_ID, &[I64]),
    (STREAM_IMPORT_NAMES[3], stdin_stream_ops::EOF_ID, &[I64]),
    (STREAM_IMPORT_NAMES[4], stdin_stream_ops::DROP_ID, &[I64]),
];
const CLOCK: [Import; 1] = [(CLOCK_IMPORT_NAME, clock_ops::ID, &[])];
pub(in crate::wasm) const RANDOM_IMPORT_NAMES: [&str; 2] =
    ["spx_host_random_bytes_v1", "spx_host_uuid_v4_v1"];
const RANDOM: [Import; 2] = [
    (RANDOM_IMPORT_NAMES[0], random_ops::BYTES_ID, &[I64]),
    (RANDOM_IMPORT_NAMES[1], random_ops::UUID_ID, &[]),
];
/// Private wire statuses of `arg_utf8` past the last argument, of a second
/// `stdin_read` and of an index past the last variable.
pub(in crate::wasm) const NO_ARGUMENT_STATUS: i32 = 73;
pub(in crate::wasm) const SECOND_READ_STATUS: i32 = 74;
pub(in crate::wasm) const NO_VARIABLE_STATUS: i32 = 75;
/// The private wire status of a failed draw is this plus what the import gave:
/// a code of `random_ops`, or zero where the host had no memory for the result.
pub(in crate::wasm) const RANDOM_STATUS_BASE: i32 = 80;

/// What a program asks of its loader.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::wasm) struct Needs {
    /// `args_len`, `arg_utf8` or `stdin_read`.
    pub(in crate::wasm) input: bool,
    /// `env_len`, `env_name_utf8` or `env_value_utf8`.
    pub(in crate::wasm) environment: bool,
    /// `clock_read`.
    pub(in crate::wasm) clock: bool,
    /// `host_random_bytes` or `host_uuid_v4`.
    pub(in crate::wasm) random: bool,
    /// `file_read_text` or `file_status`.
    pub(in crate::wasm) files: bool,
    pub(in crate::wasm) file_status: bool,
    /// A `StdinReader`, which only a streaming Project command has.
    pub(in crate::wasm) stream: bool,
}

impl Needs {
    /// What any body or contract of `program` uses.
    pub(in crate::wasm) fn of(program: &ResolvedProgram) -> Self {
        let mut needs = Self::default();
        // A declared permit requires the same explicit host grant even when no
        // reachable call draws bytes, matching hosted interpreter admission.
        needs.random = random_ops::permitted(&program.permits);
        for (function, _) in executable_functions(program) {
            needs.stream |= stdin_stream_ops::resolved_function_uses(function);
            let mut pending = vec![&function.body];
            pending.extend(function.requires.iter().chain(&function.ensures));
            while let Some(expression) = pending.pop() {
                match &expression.kind {
                    ResolvedExprKind::HostCommandCall(call) => match call.operation {
                        Op::ArgsLen | Op::ArgUtf8 | Op::StdinRead => needs.input = true,
                        Op::EnvLen | Op::EnvNameUtf8 | Op::EnvValueUtf8 => {
                            needs.environment = true;
                        }
                        Op::ClockRead => needs.clock = true,
                        Op::HostRandomBytes | Op::HostUuidV4 => needs.random = true,
                        _ => {}
                    },
                    ResolvedExprKind::Call { callee, .. } => {
                        needs.file_status |= callee.as_str() == FILE_STATUS_ID;
                        needs.files |=
                            [FILE_STATUS_ID, FILE_READ_TEXT_ID].contains(&callee.as_str());
                    }
                    _ => {}
                }
                crate::hir::push_resolved_expression_children_in_authored_order(
                    expression,
                    &mut pending,
                );
            }
        }
        needs
    }

    /// The imports, in index order.
    pub(super) fn imports(self) -> impl Iterator<Item = &'static Import> {
        let input: &[Import] = if self.input { &INPUT } else { &[] };
        let status: &[Import] = if self.file_status { &FILE_STATUS } else { &[] };
        let environment: &[Import] = if self.environment { &ENVIRONMENT } else { &[] };
        let clock: &[Import] = if self.clock { &CLOCK } else { &[] };
        let stream: &[Import] = if self.stream { &STREAM } else { &[] };
        let random: &[Import] = if self.random { &RANDOM } else { &[] };
        input
            .iter()
            .chain(environment)
            .chain(clock)
            .chain(status)
            .chain(stream)
            .chain(random)
    }

    /// Whether the module has an import that only the default Web package supplies.
    pub(in crate::wasm) fn has_imports(self) -> bool {
        self.imports().next().is_some()
    }

    /// Whether the package supplies the host operation.
    pub(super) fn admits(self, operation: Op) -> bool {
        declaration(operation)
            .is_some_and(|supplied| self.imports().any(|(_, declared, _)| *declared == supplied))
    }

    /// Refuses a program whose package does not supply its imports.
    pub(in crate::wasm) fn refusal(self) -> Diagnostic {
        if self.input || self.environment || self.clock || self.stream || self.random {
            target_gates::host_command_refusal()
        } else {
            crate::string_ops::text_toolkit_wasm_refusal(StringOp::FileStatus)
        }
    }

    pub(super) fn import_types(
        self,
        types: &mut Vec<Signature>,
        type_indexes: &mut HashMap<Signature, u32>,
    ) -> Vec<u32> {
        self.imports()
            .map(|(_, _, params)| {
                let signature = Signature {
                    params: params.to_vec(),
                    results: vec![I64],
                };
                intern_type(signature, types, type_indexes)
            })
            .collect()
    }

    /// `first` is the index of the first import.
    pub(super) fn insert_indexes(
        self,
        indexes: &mut HashMap<FunctionExecutionId, u32>,
        first: u32,
    ) {
        for ((_, declaration, _), index) in self.imports().zip(first..) {
            indexes.insert(import_id(declaration), index);
        }
    }
}

/// The import of a host operation that the package can supply.
fn declaration(operation: Op) -> Option<&'static str> {
    match operation {
        Op::ArgsLen => Some(ARGS_LEN_ID),
        Op::ArgUtf8 => Some(ARG_UTF8_ID),
        Op::StdinRead => Some(STDIN_READ_ID),
        Op::ClockRead => Some(clock_ops::ID),
        operation if stdin_stream_ops::is_host(operation) || random_ops::is_random(operation) => {
            Some(crate::command_io_ops::id(operation))
        }
        operation if environment_ops::is_environment(operation) => {
            Some(environment_ops::id(operation))
        }
        _ => None,
    }
}

pub(in crate::wasm) fn is_import(name: &str) -> bool {
    INPUT
        .iter()
        .chain(&ENVIRONMENT)
        .chain(&CLOCK)
        .chain(&FILE_STATUS)
        .chain(&STREAM)
        .chain(&RANDOM)
        .any(|(import, _, _)| *import == name)
}

pub(in crate::wasm) fn is_effect(effect: &str) -> bool {
    [
        crate::command_io_ops::ARGS_READ_EFFECT,
        crate::command_io_ops::STDIN_READ_EFFECT,
        crate::string_ops::FILE_READ_TEXT_EFFECT,
        environment_ops::EFFECT,
        clock_ops::EFFECT,
        random_ops::EFFECT,
    ]
    .contains(&effect)
}

fn import_id(declaration: &str) -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::new(declaration))
}

impl Emitter<'_> {
    /// Whether this module takes arguments and standard input from the default Web
    /// package.
    pub(super) fn takes_web_input(&self) -> bool {
        self.function_indexes.contains_key(&import_id(ARGS_LEN_ID))
    }

    /// Whether the default Web package supplies `operation` to this module.
    pub(super) fn web_supplies(&self, operation: Op) -> bool {
        declaration(operation)
            .is_some_and(|declaration| self.function_indexes.contains_key(&import_id(declaration)))
    }

    pub(super) fn web_import(&self, declaration: &str) -> Result<u32, Diagnostic> {
        self.function_indexes
            .get(&import_id(declaration))
            .copied()
            .ok_or_else(|| error("Web input import missing"))
    }

    /// Whether this module asks its loader what a file read would meet.
    pub(super) fn asks_file_status(&self) -> bool {
        self.function_indexes
            .contains_key(&import_id(FILE_STATUS_ID))
    }

    /// The answer is a value, so nothing fails here.
    pub(super) fn emit_web_file_status(
        &mut self,
        expression: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        let import = self.web_import(FILE_STATUS_ID)?;
        let [path] = args else {
            return Err(error("file_status arity mismatch"));
        };
        require_type(&expression.ty, &ResolvedType::I64, "file_status result")?;
        let path = self.emit_expr(path)?;
        self.require_scalar(&path, &ResolvedType::Str, "file_status path")?;
        self.apply_call_commit(&expression.id)?;
        self.get_scalar(&path);
        self.output.push(0x10);
        write_u32(self.output, import);
        let local = self.plan.expr_scalar(expression)?;
        self.output.push(0x21);
        write_u32(self.output, local);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::I64,
        })
    }

    pub(super) fn emit_web_input(
        &mut self,
        expression: &ResolvedExpr,
        call: &ResolvedHostCommandCall,
    ) -> Result<Value, Diagnostic> {
        if stdin_stream_ops::is_host(call.operation) {
            return self.emit_stdin_stream_host(expression, call);
        }
        let declaration =
            declaration(call.operation).ok_or_else(|| error("operation reads no Web input"))?;
        let import = self.web_import(declaration)?;
        if call.args.len() != crate::command_io_ops::arity(call.operation) {
            return Err(error("Web input operation arity mismatch"));
        }
        let (ty, failure) = match call.operation {
            Op::ClockRead => (ResolvedType::I64, None),
            Op::ArgsLen | Op::EnvLen => (ResolvedType::Usize, None),
            Op::EnvNameUtf8 | Op::EnvValueUtf8 => (ResolvedType::Str, Some(NO_VARIABLE_STATUS)),
            Op::ArgUtf8 => (ResolvedType::Str, Some(NO_ARGUMENT_STATUS)),
            Op::HostRandomBytes | Op::HostUuidV4 => (ResolvedType::Bytes, Some(RANDOM_STATUS_BASE)),
            _ => (ResolvedType::Bytes, Some(SECOND_READ_STATUS)),
        };
        require_type(&expression.ty, &ty, "Web input result")?;
        let index = match call.args.as_slice() {
            [index] => {
                let index = self.emit_expr(index)?;
                self.require_scalar(&index, &ResolvedType::Usize, "Web input index")?;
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
            if random_ops::is_random(call.operation) {
                // A carrier is tagged, so a code of `random_ops` is none.
                let codes = random_ops::STATUS_CODES.len() as i64;
                self.output.push(0x42); // i64.const
                write_i64(self.output, codes);
                self.output.extend([0x58, 0x04, 0x40, 0x20]); // i64.le_u, if, local.get
                write_u32(self.output, local);
                self.output.extend([0xa7, 0x41]); // i32.wrap_i64, i32.const
                write_i64(self.output, i64::from(status));
                self.output.push(0x6a); // i32.add
            } else {
                self.output.extend([0x50, 0x04, 0x40, 0x41]); // i64.eqz, if, i32.const
                write_i64(self.output, i64::from(status));
            }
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
