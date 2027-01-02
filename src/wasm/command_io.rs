//! Additive raw Wasm boundary for Bounded Language Command I/O v1.

use crate::diagnostic::Diagnostic;
use crate::hir::{DeclarationId, IdentityOrigin, ResolvedProgram, ResolvedType};
use crate::hosted_interpreter::{
    CommandEffectLimits, HostedCommandBudget, HostedPublicationPolicy,
};

use super::{write_u32, I32};

pub(super) const IMPORT_COUNT: u32 = 4;
pub(super) const ARGS_LEN_IMPORT: u32 = super::SCALAR_IMPORT_COUNT + 4;
pub(super) const ARG_UTF8_IMPORT: u32 = ARGS_LEN_IMPORT + 1;
pub(super) const STDIN_READ_IMPORT: u32 = ARGS_LEN_IMPORT + 2;
pub(super) const OWNED_BYTES_VALIDATE_IMPORT: u32 = ARGS_LEN_IMPORT + 3;
/// The host time of a Line v1 command that permits the clock, `() -> i64`. It
/// follows the command imports, and only such a module has it.
pub(super) const CLOCK_IMPORT: u32 = ARGS_LEN_IMPORT + IMPORT_COUNT;
pub(super) const CLOCK_IMPORT_NAME: &str = "spx_command_clock_read_v1";
pub(super) const INPUT_STATUS_GLOBAL: u32 = 14;
pub(super) const INPUT_STATUS_EXPORT: &str = "__spx_command_input_status_v1";

#[derive(Clone, Debug)]
pub(super) struct CommandPlan {
    pub(super) function_id: DeclarationId,
    pub(super) wasm_export: String,
    operation_profile: crate::command_io_ops::CommandOperationProfile,
    http_post: bool,
    list_checked: bool,
    pub(super) clock: bool,
    pub(super) budget: Option<HostedCommandBudget>,
    pub(super) publication_policy: Option<HostedPublicationPolicy>,
    /// The inputs a test declares, which this module answers itself.
    pub(super) declared: Option<super::declared_io::Image>,
}

pub(super) fn prepare(
    program: &ResolvedProgram,
    command_id: &str,
    operation_profile: crate::command_io_ops::CommandOperationProfile,
) -> Result<CommandPlan, Diagnostic> {
    crate::hir::validate(program)?;
    let line = operation_profile == crate::command_io_ops::CommandOperationProfile::LineV1;
    let command_permits = if line {
        crate::clock_ops::without_clock(&program.permits)
    } else {
        &program.permits
    };
    if operation_profile == crate::command_io_ops::CommandOperationProfile::ProcessV1 {
        super::process_io::check_permits(&program.permits)?;
    } else if operation_profile == crate::command_io_ops::CommandOperationProfile::NetworkV1 {
        super::network_io::check_permits(&program.permits)?;
    } else if operation_profile == crate::command_io_ops::CommandOperationProfile::HttpV1 {
        super::http_io::check_permits(&program.permits)?;
    } else if matches!(
        operation_profile,
        crate::command_io_ops::CommandOperationProfile::FilesystemV1
            | crate::command_io_ops::CommandOperationProfile::FilesystemV2
            | crate::command_io_ops::CommandOperationProfile::FilesystemV3
    ) {
        super::filesystem_ops::check_permits(&program.permits)?;
    } else if operation_profile == crate::command_io_ops::CommandOperationProfile::EnvironmentV1 {
        super::environment_io::check_permits(&program.permits)?;
    } else if command_permits
        != [
            crate::command_io_ops::ARGS_READ_EFFECT,
            crate::command_io_ops::STDERR_WRITE_EFFECT,
            crate::command_io_ops::STDIN_READ_EFFECT,
            crate::host_io_ops::STDOUT_WRITE_EFFECT,
        ]
    {
        return Err(admission(
            "Language Command I/O v1 requires its exact four permits",
        ));
    }
    let function = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == command_id)
        .ok_or_else(|| admission("selected Language Command I/O function is absent"))?;
    if program
        .declarations
        .declaration(&function.id)
        .map(|fact| fact.identity_origin)
        != Some(IdentityOrigin::Explicit)
        || !function.params.is_empty()
        || function.return_type != ResolvedType::Bool
    {
        return Err(admission(
            "selected Language Command I/O function must be explicit fn() -> bool",
        ));
    }
    crate::command_io_ops::validate_operation_profile(program, &function.id, operation_profile)?;
    Ok(CommandPlan {
        budget: None,
        publication_policy: None,
        declared: None,
        function_id: function.id.clone(),
        wasm_export: super::data_exports::raw_symbol(command_id),
        operation_profile,
        clock: line && crate::clock_ops::permitted(&program.permits),
        http_post: operation_profile == crate::command_io_ops::CommandOperationProfile::HttpV1
            && super::http_io::program_uses_https_post(program),
        list_checked: operation_profile
            == crate::command_io_ops::CommandOperationProfile::FilesystemV3
            && crate::filesystem_ops::program_uses_list_checked(program),
    })
}

/// Compile invocation and per-call operation limits into a raw Line v1 command.
/// Configured calls require scalar results. The host must disable event capture
/// and check the ordinary command and budget status before exposing output.
pub fn emit_line_command_frames(
    program: &ResolvedProgram,
    command_id: &str,
    budget: &HostedCommandBudget,
    policy: &HostedPublicationPolicy,
) -> Result<Vec<u8>, Diagnostic> {
    crate::string_ops::refuse_collections_for_wasm(program)?;
    let mut plan = prepare(program, command_id, super::CommandOperationProfile::LineV1)?;
    crate::interpreter::hosted_budget::validate_command_frames(program, command_id, budget)?;
    plan.budget = Some(budget.clone());
    plan.publication_policy = Some(*policy);
    super::aggregate::emit_language_command_io(program, &plan)
}

/// Emit the test `test_id` with `inputs` in the module. The caller has checked
/// that these inputs answer every host operation of `program`.
pub(crate) fn emit_declared_test(
    program: &ResolvedProgram,
    test_id: &DeclarationId,
    inputs: &crate::declared_inputs::DeclaredInputs,
) -> Result<Vec<u8>, Diagnostic> {
    super::aggregate::emit_language_command_io(
        program,
        &CommandPlan {
            budget: None,
            publication_policy: None,
            declared: Some(super::declared_io::Image::new(inputs)),
            function_id: test_id.clone(),
            wasm_export: super::declared_io::TEST_EXPORT.to_owned(),
            operation_profile: crate::command_io_ops::CommandOperationProfile::EnvironmentV1,
            http_post: false,
            list_checked: false,
            // A test that reads the clock is refused before emission (SPX-P131).
            clock: false,
        },
    )
}

impl CommandPlan {
    pub(super) fn set_invocation_limits(
        &mut self,
        limits: &CommandEffectLimits,
    ) -> Result<(), Diagnostic> {
        if !limits.valid() {
            return Err(admission("line command minimum exceeds maximum"));
        }
        self.budget = Some(HostedCommandBudget {
            invocation: limits.clone(),
            ..Default::default()
        });
        Ok(())
    }

    pub(super) fn is_line_command(&self) -> bool {
        self.operation_profile == crate::command_io_ops::CommandOperationProfile::LineV1
    }

    pub(super) fn is_network_command(&self) -> bool {
        self.operation_profile == crate::command_io_ops::CommandOperationProfile::NetworkV1
    }

    pub(super) fn is_http_command(&self) -> bool {
        self.operation_profile == crate::command_io_ops::CommandOperationProfile::HttpV1
    }

    pub(super) fn is_http_post_command(&self) -> bool {
        self.is_http_command() && self.http_post
    }

    pub(super) fn is_filesystem_command(&self) -> bool {
        self.declared.is_some()
            || matches!(
                self.operation_profile,
                crate::command_io_ops::CommandOperationProfile::FilesystemV1
                    | crate::command_io_ops::CommandOperationProfile::FilesystemV2
                    | crate::command_io_ops::CommandOperationProfile::FilesystemV3
            )
    }
    pub(super) fn is_filesystem_v2(&self) -> bool {
        self.declared.is_some()
            || matches!(
                self.operation_profile,
                crate::command_io_ops::CommandOperationProfile::FilesystemV2
                    | crate::command_io_ops::CommandOperationProfile::FilesystemV3
            )
    }

    pub(super) fn is_filesystem_v3(&self) -> bool {
        self.operation_profile == crate::command_io_ops::CommandOperationProfile::FilesystemV3
    }

    /// Whether the module has the checked listing import after the v3 prefix.
    pub(super) fn lists_checked(&self) -> bool {
        self.is_filesystem_v3() && self.list_checked
    }

    pub(super) fn is_environment_command(&self) -> bool {
        matches!(
            self.operation_profile,
            crate::command_io_ops::CommandOperationProfile::EnvironmentV1
                | crate::command_io_ops::CommandOperationProfile::ProcessV1
        )
    }

    pub(super) fn is_process_command(&self) -> bool {
        self.operation_profile == crate::command_io_ops::CommandOperationProfile::ProcessV1
    }

    /// Command imports, plus the network imports appended after them for the
    /// network profile only.
    pub(super) fn import_count(&self) -> u32 {
        if self.declared.is_some() {
            super::declared_io::FUNCTIONS
        } else if self.is_process_command() {
            IMPORT_COUNT + super::environment_io::IMPORT_COUNT + super::process_io::IMPORT_COUNT
        } else if self.is_network_command() {
            IMPORT_COUNT + super::network_io::IMPORT_COUNT
        } else if self.is_http_command() {
            IMPORT_COUNT + super::http_io::IMPORT_COUNT + u32::from(self.is_http_post_command())
        } else if self.is_filesystem_command() {
            IMPORT_COUNT
                + super::filesystem_ops::IMPORT_COUNT
                + if self.is_filesystem_v2() {
                    super::filesystem_v2::IMPORT_COUNT
                        + if self.is_filesystem_v3() {
                            super::filesystem_v3::IMPORT_COUNT + u32::from(self.lists_checked())
                        } else {
                            0
                        }
                } else {
                    0
                }
        } else if self.is_environment_command() {
            IMPORT_COUNT + super::environment_io::IMPORT_COUNT
        } else {
            IMPORT_COUNT + u32::from(self.clock)
        }
    }
}

/// Transcript appends and provider validation need one scratch i32 local.
/// Command modules get it from the args permit; network modules always append
/// through the same path, so any network permit reserves it too.
pub(super) fn needs_command_byte(permit: &str) -> bool {
    permit == crate::command_io_ops::ARGS_READ_EFFECT
        || permit == crate::environment_ops::EFFECT
        || permit == crate::process_ops::EFFECT
        || crate::network_io_ops::NETWORK_EFFECTS.contains(&permit)
}

pub(super) fn emit_wrapper_body(target_index: u32, plan: &CommandPlan) -> Vec<u8> {
    let line_command_io = plan.is_line_command();
    const OLD_STACK: u32 = 0;
    const RESULT_OUT: u32 = 1;
    const STATUS: u32 = 2;
    const RESULT: u32 = 3;
    let mut body = Vec::new();
    write_u32(&mut body, 1);
    write_u32(&mut body, 4);
    body.push(I32);
    super::host_output::emit_reset(&mut body, super::host_output::COMMAND_STDOUT_GLOBALS);
    super::host_output::emit_reset(&mut body, super::host_output::COMMAND_STDERR_GLOBALS);
    body.extend([0x41, 0x00, 0x24, 0x01]); // public status = success
    body.extend([0x41, 0x00, 0x24]);
    write_u32(&mut body, INPUT_STATUS_GLOBAL);
    if let Some(budget) = &plan.budget {
        super::aggregate::command_budget::reset(&mut body, budget);
    }
    if line_command_io || plan.is_environment_command() {
        super::line_command_io::emit_reset(&mut body);
    }
    if plan.is_environment_command() {
        super::environment_io::emit_reset(&mut body);
    }
    if plan.is_process_command() {
        super::process_io::emit_reset(&mut body);
    } else if plan.is_network_command() {
        super::network_io::emit_reset(&mut body);
    } else if plan.is_http_command() {
        super::http_io::emit_reset(&mut body);
    } else if plan.is_filesystem_command() {
        super::filesystem_ops::emit_reset(&mut body);
    }
    body.extend([0x23, 0x00, 0x22]);
    write_u32(&mut body, OLD_STACK);
    body.extend([0x41, 0x08, 0x49, 0x04, 0x40, 0x00, 0x0b]);
    body.push(0x20);
    write_u32(&mut body, OLD_STACK);
    body.extend([0x41, 0x08, 0x6b, 0x22]);
    write_u32(&mut body, RESULT_OUT);
    body.extend([0x24, 0x00, 0x20]);
    write_u32(&mut body, RESULT_OUT);
    body.push(0x10);
    write_u32(&mut body, target_index);
    body.extend([0x21]);
    write_u32(&mut body, STATUS);
    if let Some(budget) = &plan.budget {
        super::aggregate::command_budget::finish(&mut body, budget, STATUS);
    }
    if let Some(policy) = &plan.publication_policy {
        super::aggregate::command_budget::finish_publication(&mut body, policy, STATUS);
    }
    if plan.is_process_command() {
        super::process_io::emit_settle(&mut body, STATUS, RESULT);
    } else if plan.is_network_command() {
        super::network_io::emit_settle(&mut body);
    }
    body.push(0x20);
    write_u32(&mut body, OLD_STACK);
    body.extend([0x24, 0x00, 0x20]);
    write_u32(&mut body, STATUS);
    body.extend([0x24, 0x01, 0x20]);
    write_u32(&mut body, STATUS);
    body.extend([0x04, 0x40]);
    super::host_output::emit_discard(&mut body, super::host_output::COMMAND_STDOUT_GLOBALS);
    super::host_output::emit_discard(&mut body, super::host_output::COMMAND_STDERR_GLOBALS);
    body.extend([0x41, 0x00, 0x0f, 0x0b]);
    body.push(0x20);
    write_u32(&mut body, RESULT_OUT);
    body.extend([0x28, 0x02, 0x00, 0x22]);
    write_u32(&mut body, RESULT);
    body.extend([0x41, 0x01, 0x4b, 0x04, 0x40]);
    super::host_output::emit_discard(&mut body, super::host_output::COMMAND_STDOUT_GLOBALS);
    super::host_output::emit_discard(&mut body, super::host_output::COMMAND_STDERR_GLOBALS);
    body.extend([0x00, 0x0b]);
    super::host_output::emit_publish_immediate(
        &mut body,
        super::host_output::COMMAND_STDOUT_GLOBALS,
    );
    super::host_output::emit_publish_immediate(
        &mut body,
        super::host_output::COMMAND_STDERR_GLOBALS,
    );
    body.push(0x20);
    write_u32(&mut body, RESULT);
    body.push(0x0b);
    body
}

fn admission(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-W114", message)
}

#[cfg(test)]
#[path = "command_io/tests.rs"]
mod tests;
