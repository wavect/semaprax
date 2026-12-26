//! Signature admission confined to the explicit streaming command profile.

use crate::hir::{self, OwnershipMode, ResolvedParam, ResolvedType};

pub(in crate::workspace_graph) fn has_separate_command_root(
    profile: crate::project::ProjectProfile,
) -> bool {
    profile.is_stdin_stream()
        || matches!(
            profile,
            crate::project::ProjectProfile::LanguageCommandIoV1
                | crate::project::ProjectProfile::LineCommandIoV1
                | crate::project::ProjectProfile::ProcessIoV1
        )
}

pub(in crate::workspace_graph) fn owned_stream_entry(
    build: &super::super::WorkspaceGraphBuild,
    profile: crate::project::ProjectProfile,
    entry_module: &str,
) -> Result<Option<hir::ResolvedProgram>, Vec<crate::diagnostic::Diagnostic>> {
    let mut linked = match profile {
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1
        | crate::project::ProjectProfile::StdinStreamDataCommandIoV1
        | crate::project::ProjectProfile::StdinStreamDataCommandIoV2
        | crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
        | crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        | crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            build.linked_owned_data_api_program_with_roots(entry_module, &[])?
        }
        _ => return Ok(None),
    };
    match profile {
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => {
            hir::validate_stream_text_program(&linked, None)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => {
            hir::validate_stream_data_program(&linked, None)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2 => {
            hir::validate_stream_record_program(&linked, None)
        }
        crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1 => {
            hir::validate_stream_owned_program(&linked, None)
        }
        crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1 => {
            hir::validate_stream_collection_record_program(&linked, None)
        }
        crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            hir::validate_stream_nested_outcome_program(&linked, None)
        }
        _ => unreachable!("non-stream profile returned above"),
    }
    .map_err(|error| vec![signature_refusal(build, profile, &linked).unwrap_or(error)])?;
    build.attach_agents_to_checked(&mut linked)?;
    Ok(Some(linked))
}

/// The function whose signature the refused program may not have in `profile`,
/// at its place in the source.
fn signature_refusal(
    build: &super::super::WorkspaceGraphBuild,
    profile: crate::project::ProjectProfile,
    linked: &hir::ResolvedProgram,
) -> Option<crate::diagnostic::Diagnostic> {
    use crate::project::ProjectProfile as P;
    let admitted = match profile {
        P::StdinStreamOwnedDataCommandIoV1 => hir::stream_owned_signature_admitted,
        P::StdinStreamCollectionRecordCommandIoV1 => {
            hir::stream_collection_record_signature_admitted
        }
        P::StdinStreamNestedOutcomeCommandIoV1 => hir::stream_nested_outcome_signature_admitted,
        _ => return None,
    };
    let refused = linked
        .functions
        .iter()
        .find(|function| function.id != linked.entrypoint && !admitted(linked, function))?;
    let module = build.hir.modules.iter().find(|module| {
        module
            .functions
            .iter()
            .any(|function| function.id == refused.id)
    })?;
    Some(
        crate::diagnostic::Diagnostic::error(
            "SPX-G174",
            format!(
                "project function `{}` has a signature outside the selected profile",
                refused.id
            ),
            refused.span,
        )
        .at_path(&module.path)
        .with_help(
            "a function of this command takes and returns scalars, `string`, `Bytes` and vectors \
             and records of them. `Option`, `Result` and most declared variants stay inside a \
             function: return a scalar such as -1 for no value, or match where the value is made",
        ),
    )
}

pub(in crate::workspace_graph) fn owned_stream_command(
    build: &super::super::WorkspaceGraphBuild,
    profile: crate::project::ProjectProfile,
    entry_module: &str,
    additional_roots: &[String],
    dependency_anchors: bool,
) -> Result<Option<hir::ResolvedProgram>, Vec<crate::diagnostic::Diagnostic>> {
    let label = match profile {
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => "text",
        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => "data",
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2 => "records",
        crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1 => "owned data",
        crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1 => {
            "collection records"
        }
        crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => "nested outcomes",
        _ => return Ok(None),
    };
    if additional_roots.is_empty() {
        return build
            .linked_project_program(entry_module, profile, dependency_anchors)
            .map(Some);
    }
    let [command] = additional_roots else {
        return Err(vec![super::super::graph_error(
            "SPX-G172",
            format!("stream {label} command must select exactly one explicit command"),
        )]);
    };
    let mut linked =
        build.linked_owned_data_api_program_with_roots(entry_module, additional_roots)?;
    match profile {
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => {
            text_command_program(&mut linked, command)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => {
            data_command_program(&mut linked, command)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2 => {
            record_command_program(&mut linked, command)
        }
        crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1 => {
            owned_command_program(&mut linked, command)
        }
        crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1 => {
            collection_record_command_program(&mut linked, command)
        }
        crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            nested_outcome_command_program(&mut linked, command)
        }
        _ => unreachable!("non-stream profile returned above"),
    }
    .map_err(|error| vec![error])?;
    Ok(Some(linked))
}

pub(in crate::workspace_graph) fn stream_test_program(
    build: &super::super::WorkspaceGraphBuild,
    profile: crate::project::ProjectProfile,
    test_module: &str,
    dependency_anchors: bool,
) -> Result<hir::ResolvedProgram, Vec<crate::diagnostic::Diagnostic>> {
    match profile {
        crate::project::ProjectProfile::SourceCommandV1
        | crate::project::ProjectProfile::SourceCommandSelectedFileV1
        | crate::project::ProjectProfile::SourceCommandSelectedFileResourceV1
        | crate::project::ProjectProfile::SourceCommandResourceOutputV1 => {
            build.linked_source_command_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2 => {
            build.linked_stream_record_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1 => {
            build.linked_stream_owned_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1 => {
            build.linked_stream_collection_record_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            build.linked_stream_nested_outcome_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => {
            build.linked_stream_data_test_program(test_module)
        }
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => {
            build.linked_stream_text_test_program(test_module)
        }
        // The owned-data linker retains only the named closure, so the test
        // module's `test_` cases must be explicit roots or they are pruned
        // before case selection (PROJECT-TEST-CASES-V1).
        _ if profile.is_owned_api() => build.linked_owned_api_test_program(test_module),
        _ => build.linked_project_program(test_module, profile, dependency_anchors),
    }
}

pub(in crate::workspace_graph) fn stream_parameter_admitted(parameter: &ResolvedParam) -> bool {
    (crate::stdin_stream_ops::is_reader(&parameter.ty)
        && matches!(
            parameter.ownership,
            OwnershipMode::Own | OwnershipMode::Borrow
        ))
        || hir::useful_data_workspace_parameter_admitted(&parameter.ty, parameter.ownership)
}

pub(in crate::workspace_graph) fn stream_return_admitted(ty: &ResolvedType) -> bool {
    crate::stdin_stream_ops::is_reader(ty) || hir::useful_data_workspace_return_admitted(ty)
}

pub(in crate::workspace_graph) fn command_link(
    profile: crate::project::ProjectProfile,
    module: String,
    entrypoint: hir::DeclarationId,
    command: hir::DeclarationId,
    functions: Vec<hir::LinkedScalarFunction>,
) -> Result<hir::ResolvedProgram, crate::diagnostic::Diagnostic> {
    let link = match profile {
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2
        | crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
        | crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        | crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            return Err(super::super::graph_error(
                "SPX-G172",
                "stream record linking requires authenticated declaration facts",
            ));
        }

        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => {
            hir::link_stdin_stream_data_command_workspace
        }
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => {
            hir::link_stdin_stream_text_command_workspace
        }
        crate::project::ProjectProfile::StdinStreamCommandIoV2 => {
            hir::link_stdin_stream_exit_command_workspace
        }
        crate::project::ProjectProfile::StdinStreamCommandIoV1 => {
            hir::link_stdin_stream_command_workspace
        }
        _ => hir::link_language_command_io_workspace,
    };
    link(module, entrypoint, command, functions)
}
pub(in crate::workspace_graph) fn entry_link(
    profile: crate::project::ProjectProfile,
    module: String,
    entrypoint: hir::DeclarationId,
    functions: Vec<hir::LinkedScalarFunction>,
) -> Result<hir::ResolvedProgram, crate::diagnostic::Diagnostic> {
    let link = match profile {
        crate::project::ProjectProfile::StdinStreamDataCommandIoV2
        | crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
        | crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        | crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1 => {
            return Err(super::super::graph_error(
                "SPX-G172",
                "stream record linking requires authenticated declaration facts",
            ));
        }

        crate::project::ProjectProfile::StdinStreamDataCommandIoV1 => {
            hir::link_stdin_stream_data_entry_workspace
        }
        crate::project::ProjectProfile::StdinStreamTextCommandIoV1 => {
            hir::link_stdin_stream_text_entry_workspace
        }
        _ => hir::link_useful_data_workspace,
    };
    link(module, entrypoint, functions)
}

pub(in crate::workspace_graph) fn data_project_shape(
    module: &super::WorkspaceResolvedModule,
) -> bool {
    module.types.is_empty()
        && module.interfaces.is_empty()
        && module.function_templates.is_empty()
        && module.function_instances.is_empty()
}

/// The additive private text profile admits only monomorphic record schemas.
/// Exact field ownership, shape bounds and invariants are rederived by the linked HIR profile.
pub(in crate::workspace_graph) fn text_project_shape(
    module: &super::WorkspaceResolvedModule,
) -> bool {
    module.interfaces.is_empty()
        && module.function_templates.is_empty()
        && module.function_instances.is_empty()
        && module.types.iter().all(|ty| {
            ty.type_parameters.is_empty()
                && matches!(ty.kind, hir::ResolvedTypeDeclarationKind::Record { .. })
        })
}
pub(in crate::workspace_graph) fn text_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_text_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    // The authenticated Project command adapter owns the full declared
    // capability inventory, including adapter effects unused by its body.
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

pub(in crate::workspace_graph) fn data_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_data_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

/// Reachable types receive exact independent admission after linking; all module types remain source-verified.
pub(in crate::workspace_graph) fn record_project_shape(
    module: &super::WorkspaceResolvedModule,
) -> bool {
    module.interfaces.is_empty()
        && module.function_templates.is_empty()
        && module.function_instances.is_empty()
        && module.types.iter().all(|ty| {
            ty.type_parameters.is_empty()
                && matches!(
                    ty.kind,
                    hir::ResolvedTypeDeclarationKind::Record { .. }
                        | hir::ResolvedTypeDeclarationKind::Variant { .. }
                )
        })
}
pub(in crate::workspace_graph) fn record_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_record_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

pub(in crate::workspace_graph) fn owned_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_owned_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

pub(in crate::workspace_graph) fn collection_record_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_collection_record_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

pub(in crate::workspace_graph) fn nested_outcome_command_program(
    program: &mut hir::ResolvedProgram,
    command: &str,
) -> Result<(), crate::diagnostic::Diagnostic> {
    let command = program.selected_function_id(command);
    hir::validate_stream_nested_outcome_program(program, Some(command.as_ref()))?;
    crate::command_io_ops::validate_operation_profile(
        program,
        command.as_ref(),
        crate::command_io_ops::CommandOperationProfile::StdinStreamV1,
    )?;
    drop(command);
    program.permits = crate::project::PROJECT_COMMAND_ADAPTER_CAPABILITIES_V2
        .iter()
        .map(|effect| (*effect).to_owned())
        .collect();
    hir::validate(program)
}

/// Frozen stream profiles refuse new runtime carriers even in unused helpers.
/// Logical schema declarations alone carry no runtime authority.
pub(in crate::workspace_graph) fn reject_unselected_owned_collections(
    profile: crate::project::ProjectProfile,
    exports: &[String],
    modules: &[super::WorkspaceResolvedModule],
) -> Result<(), Vec<crate::diagnostic::Diagnostic>> {
    // This is the existing pure internal-library route, not an export ABI.
    // Bind it to the actual selected roots before cropping unused functions.
    let pure_owned_library =
        profile == crate::project::ProjectProfile::OwnedDataApiV1 && exports.is_empty();
    if profile != crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1
        && !pure_owned_library
    {
        for module in modules {
            for function in &module.functions {
                if hir::collection_outcome::nested::function_requires_profile_by(function, |id| {
                    modules
                        .iter()
                        .flat_map(|provider| &provider.types)
                        .find(|ty| &ty.id == id)
                }) {
                    return Err(vec![super::super::project_function_error(
                        module,
                        "nested outcome runtime requires the explicitly selected language-command-io.nested-outcome.v1 profile",
                        Some(function.span),
                    )]);
                }
            }
        }
    }
    // Check every retained module before reachability crops unused helpers.
    if profile.is_stdin_stream()
        && profile != crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        && profile != crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1
    {
        for module in modules {
            for function in &module.functions {
                if hir::owned_collection_record::function_requires_profile_by(function, |id| {
                    modules
                        .iter()
                        .flat_map(|provider| &provider.types)
                        .find(|ty| &ty.id == id)
                }) {
                    return Err(vec![super::super::project_function_error(
                        module,
                        "nested collection-record runtime requires the explicitly selected language-command-io.collection-record.v1 profile",
                        Some(function.span),
                    )]);
                }
            }
        }
    }
    if !profile.is_stdin_stream()
        || profile == crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
        || profile == crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
        || profile == crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1
    {
        return Ok(());
    }
    for module in modules {
        for function in &module.functions {
            if hir::owned_leaf_collection::function_requires_profile_by(function, |id| {
                modules
                    .iter()
                    .flat_map(|provider| &provider.types)
                    .find(|ty| &ty.id == id)
            }) {
                return Err(vec![super::super::project_function_error(
                    module,
                    "owned collection runtime requires the explicitly selected language-command-io.owned-data.v1 profile",
                    Some(function.span),
                )]);
            }
        }
    }
    Ok(())
}
