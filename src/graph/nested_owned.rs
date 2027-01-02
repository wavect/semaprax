pub(crate) use super::byte_helper_renewal::graph_schema;
use crate::cleanup::FieldLivenessShape;
use crate::cleanup_plan::{
    StorageId, CLEANUP_PLAN_SCHEMA_V10, CLEANUP_PLAN_SCHEMA_V11, CLEANUP_PLAN_SCHEMA_V12,
    CLEANUP_PLAN_SCHEMA_V13, CLEANUP_PLAN_SCHEMA_V14, CLEANUP_PLAN_SCHEMA_V15,
    CLEANUP_PLAN_SCHEMA_V16, CLEANUP_PLAN_SCHEMA_V17, CLEANUP_PLAN_SCHEMA_V18,
    CLEANUP_PLAN_SCHEMA_V7, CLEANUP_PLAN_SCHEMA_V8, CLEANUP_PLAN_SCHEMA_V9,
};
use crate::diagnostic::Diagnostic;
use crate::hir::{PlaceProjection, ResolvedFunction, ResolvedProgram};

pub(super) use super::retained_authority::RetainedAuthority;

#[path = "nested_owned/direct_byte_read.rs"]
mod direct_byte_read;

/// Frozen projections share the inner nested selector with the current
/// renderer, so they refuse the additive direct-reader profiles by name: v87,
/// or v88 when the program also copies local array-rooted constant ranges.
pub(super) fn direct_byte_read_refusal(program: &ResolvedProgram) -> Option<Diagnostic> {
    if !direct_byte_read::requires(program) {
        return None;
    }
    Some(Diagnostic::io(
        "SPX-G410",
        if direct_byte_read::schema(program) == direct_byte_read::PARAMETERIZED_TASK_SCHEMA {
            "mixed projected tasks with scalar arguments require Graph v92"
        } else if direct_byte_read::schema(program) == direct_byte_read::RECORD_TASK_SCHEMA {
            "mixed tasks with projected byte loans and record transfers require Graph v91"
        } else if direct_byte_read::schema(program) == direct_byte_read::SIBLING_SCHEMA {
            "mixed tasks with views of sibling byte fields require Graph v90"
        } else if direct_byte_read::schema(program) == direct_byte_read::TASK_SCHEMA {
            "nested byte loans in mixed tasks with direct helper reads require Graph v89"
        } else if direct_byte_read::schema(program) == direct_byte_read::RANGED_SCHEMA {
            "nested owned records with direct helper byte reads and local array ranges require Graph v88"
        } else {
            "nested owned records with direct helper byte reads require Graph v87"
        },
    ))
}

pub(super) fn nested_cleanup_graph_schema<'a>(
    program: Option<&ResolvedProgram>,
    functions: impl IntoIterator<Item = &'a ResolvedFunction>,
    has_native_import: bool,
    generic_composition: bool,
) -> Result<Option<&'static str>, Diagnostic> {
    let functions = functions.into_iter().collect::<Vec<_>>();
    // v10 is selected by the iterator lifecycle.  It may compose with an
    // older nested storage shape, so its numeric selector cannot erase the
    // independently retained shape facts that guard Graph v26-v31.
    let has_nested_storage = functions.iter().try_fold(false, |found, function| {
        function
            .cleanup
            .slots
            .iter()
            .try_fold(found, |found, slot| {
                crate::cleanup::cleanup_shape_profile(&slot.shape)
                    .map(|profile| found || profile.has_nested_owned_bytes)
            })
    })?;
    let has_nested_update = functions
        .iter()
        .any(|function| function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V9);
    let has_nested_destructure = has_nested_update
        || functions
            .iter()
            .any(|function| function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V8);
    let has_nested_cleanup = has_nested_storage
        || has_nested_destructure
        || functions
            .iter()
            .any(|function| function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V7);
    if !has_nested_cleanup {
        return Ok(None);
    }
    reject_nested_native_flags(has_nested_cleanup, has_native_import)?;

    // Graph v84 composes this independently checked current finite-discard
    // profile. A parts-only view or equal-content foreign function cannot
    // activate it; frozen nested schemas retain their original loan guard.
    if let Some(program) = program {
        let current = functions.iter().all(|function| {
            program
                .functions
                .iter()
                .chain(program.function_instances.iter().map(|i| &i.function))
                .any(|held| std::ptr::eq(held, *function))
        });
        if current && super::copy_discard::authenticate_finite_composition(program)? {
            return Ok(Some("semaprax.graph.v84"));
        }
    }

    let has_attached_loans = functions
        .iter()
        .any(|function| !function.loan_plan.loans.is_empty());
    if has_attached_loans {
        if let Some(program) = program {
            crate::loan_plan::validate_program(program).map_err(|_| {
                composition_error(
                    "nested owned-record Graph composition contains forged shared-loan evidence",
                )
            })?;
        }
    }

    let mut has_authenticated_nested_projected_loan = false;
    let mut lexical_replayed = false;
    for function in &functions {
        if function.loan_plan.loans.is_empty() {
            continue;
        }
        let lexical_overlay =
            authenticate_lexical_overlay(program, function, &mut lexical_replayed)?;
        for loan in &function.loan_plan.loans {
            if loan.origin.projections.len() < 2
                || !(lexical_overlay
                    || matches!(
                        function.cleanup_plan.schema,
                        CLEANUP_PLAN_SCHEMA_V7
                            | CLEANUP_PLAN_SCHEMA_V8
                            | CLEANUP_PLAN_SCHEMA_V9
                            | CLEANUP_PLAN_SCHEMA_V10
                            | CLEANUP_PLAN_SCHEMA_V11
                            | CLEANUP_PLAN_SCHEMA_V12
                            | CLEANUP_PLAN_SCHEMA_V13
                            | CLEANUP_PLAN_SCHEMA_V15
                            | CLEANUP_PLAN_SCHEMA_V16
                            | CLEANUP_PLAN_SCHEMA_V17
                    ))
                || !function_has_nested_storage(function)?
                || !loan_origin_is_nested_owned_leaf(function, loan)
                || program.is_some_and(|program| {
                    !crate::hir::is_authenticated_nested_projected_byte_loan(
                        program, function, loan,
                    )
                })
            {
                if generic_composition {
                    let program = program.ok_or_else(|| {
                        composition_error("generic loan composition requires retained checked HIR")
                    })?;
                    crate::hir::validate(program)?;
                    return Ok(Some("semaprax.graph.v34"));
                }
                // Only the complete current program can replace this refusal.
                if let Some(program) = program {
                    if direct_byte_read::authenticate(program, &functions)? {
                        return Ok(Some(direct_byte_read::schema(program)));
                    }
                }
                return Err(composition_error(
                    "nested owned-record Graph composition contains a loan that is not an exactly authenticated nested projected Bytes loan",
                ));
            }
            has_authenticated_nested_projected_loan = true;
        }
    }
    Ok(Some(
        if has_nested_update && has_authenticated_nested_projected_loan {
            "semaprax.graph.v31"
        } else if has_nested_update {
            "semaprax.graph.v30"
        } else if has_nested_destructure && has_authenticated_nested_projected_loan {
            "semaprax.graph.v29"
        } else if has_nested_destructure {
            "semaprax.graph.v28"
        } else if has_authenticated_nested_projected_loan {
            "semaprax.graph.v27"
        } else {
            "semaprax.graph.v26"
        },
    ))
}

fn function_has_nested_storage(function: &ResolvedFunction) -> Result<bool, Diagnostic> {
    function
        .cleanup
        .slots
        .iter()
        .try_fold(false, |found, slot| {
            crate::cleanup::cleanup_shape_profile(&slot.shape)
                .map(|profile| found || profile.has_nested_owned_bytes)
        })
}

pub(super) fn select_schema<'a>(
    program: Option<&ResolvedProgram>,
    functions: impl IntoIterator<Item = &'a ResolvedFunction>,
    has_native_import: bool,
    base_schema: &'static str,
    generic_composition: bool,
) -> Result<&'static str, Diagnostic> {
    let functions = functions.into_iter().collect::<Vec<_>>();
    if let Some(schema) = nested_cleanup_graph_schema(
        program,
        functions.iter().copied(),
        has_native_import,
        generic_composition,
    )? {
        return Ok(schema);
    }
    if has_native_import {
        return Ok(base_schema);
    }
    let has_owned_variant = functions.iter().any(|function| {
        function.cleanup.schema == crate::cleanup::CLEANUP_INVENTORY_SCHEMA_V2
            || function.cleanup_plan.schema == crate::cleanup_plan::CLEANUP_PLAN_SCHEMA_V6
    });
    let has_loans = functions
        .iter()
        .any(|function| !function.loan_plan.loans.is_empty());
    let has_projected_loans = functions.iter().any(|function| {
        function
            .loan_plan
            .loans
            .iter()
            .any(|loan| !loan.origin.projections.is_empty())
    });
    if has_owned_variant && has_projected_loans {
        Ok("semaprax.graph.v33")
    } else if has_owned_variant && has_loans {
        Ok("semaprax.graph.v32")
    } else if has_projected_loans {
        Ok("semaprax.graph.v24")
    } else if has_loans {
        Ok("semaprax.graph.v23")
    } else if has_owned_variant {
        Ok("semaprax.graph.v22")
    } else {
        Ok(base_schema)
    }
}

fn loan_origin_is_nested_owned_leaf(
    function: &ResolvedFunction,
    loan: &crate::loan_plan::Loan,
) -> bool {
    let root = &loan.origin.root;
    let Some(slot) = function
        .cleanup_plan
        .slots
        .iter()
        .find(|slot| matches!(&slot.storage, StorageId::Value(candidate) if candidate == root))
    else {
        return false;
    };
    let mut shape = &slot.field_liveness_shape;
    for projection in &loan.origin.projections {
        let PlaceProjection::Field(field) = projection else {
            return false;
        };
        let FieldLivenessShape::Record { fields, .. } = shape else {
            return false;
        };
        let Some(next) = fields.iter().find(|candidate| candidate.field == *field) else {
            return false;
        };
        shape = &next.shape;
    }
    matches!(shape, FieldLivenessShape::Leaf { .. })
}

fn composition_error(message: &str) -> Diagnostic {
    Diagnostic::io("SPX-G410", message)
}

fn parts_use_iterator(
    types: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedTypeDeclaration> + ?Sized),
    functions: &(impl crate::hir::items::ItemSource<ResolvedFunction> + ?Sized),
    templates: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedFunctionTemplate> + ?Sized),
    instances: &[crate::hir::ResolvedFunctionInstance],
) -> bool {
    fn function_uses_iterator(function: &ResolvedFunction) -> bool {
        let mut expressions = function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures);
        expressions.any(crate::iterator_ops::resolved_expression_uses_iterator)
            || crate::iterator_ops::resolved_type_uses_iterator(&function.return_type)
            || function
                .params
                .iter()
                .any(|parameter| crate::iterator_ops::resolved_type_uses_iterator(&parameter.ty))
    }
    types
        .iter()
        .filter(|declaration| {
            !matches!(
                declaration.id.as_str(),
                crate::iterator_ops::ITER_ID | crate::iterator_ops::STEP_ID
            )
        })
        .any(|declaration| match &declaration.kind {
            crate::hir::ResolvedTypeDeclarationKind::Record { fields }
            | crate::hir::ResolvedTypeDeclarationKind::Class { fields, .. } => fields
                .iter()
                .any(|field| crate::iterator_ops::resolved_type_uses_iterator(&field.ty)),
            crate::hir::ResolvedTypeDeclarationKind::Variant { cases } => cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| crate::iterator_ops::resolved_type_uses_iterator(&field.ty)),
            crate::hir::ResolvedTypeDeclarationKind::Resource { .. } => false,
        })
        || functions.iter().any(function_uses_iterator)
        || templates.iter().any(|template| {
            crate::iterator_ops::resolved_type_uses_iterator(&template.return_type)
                || template.params.iter().any(|parameter| {
                    crate::iterator_ops::resolved_type_uses_iterator(&parameter.ty)
                })
                || template
                    .requires
                    .iter()
                    .chain(std::iter::once(&template.body))
                    .chain(&template.ensures)
                    .any(crate::iterator_ops::resolved_expression_uses_iterator)
        })
        || instances.iter().any(|instance| {
            instance
                .type_arguments
                .iter()
                .any(crate::iterator_ops::resolved_type_uses_iterator)
                || function_uses_iterator(&instance.function)
        })
}

// Frozen workspace source metadata retains its versioned pre-v34 contract.
pub(super) fn pre_filesystem_schema_from_parts(
    interfaces: &[crate::hir::ResolvedInterface],
    types: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedTypeDeclaration> + ?Sized),
    functions: &(impl crate::hir::items::ItemSource<ResolvedFunction> + ?Sized),
    function_templates: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedFunctionTemplate>
          + ?Sized),
    function_instances: &[crate::hir::ResolvedFunctionInstance],
) -> Result<&'static str, Diagnostic> {
    pre_filesystem_schema_from_parts_with_renewal_authority(
        interfaces,
        types,
        functions,
        function_templates,
        function_instances,
        None,
    )
}

pub(super) fn pre_filesystem_schema_from_parts_with_renewal_authority(
    interfaces: &[crate::hir::ResolvedInterface],
    types: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedTypeDeclaration> + ?Sized),
    functions: &(impl crate::hir::items::ItemSource<ResolvedFunction> + ?Sized),
    function_templates: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedFunctionTemplate>
          + ?Sized),
    function_instances: &[crate::hir::ResolvedFunctionInstance],
    renewal_authority: Option<&dyn RetainedAuthority>,
) -> Result<&'static str, Diagnostic> {
    let program = renewal_authority.and_then(RetainedAuthority::program);
    let iterator_schema = iterator_loop_schema(
        program,
        renewal_authority,
        functions
            .iter()
            .chain(function_instances.iter().map(|instance| &instance.function)),
        function_templates,
    )?;
    if functions
        .iter()
        .chain(function_instances.iter().map(|instance| &instance.function))
        .any(|function| {
            matches!(
                function.cleanup_plan.schema,
                CLEANUP_PLAN_SCHEMA_V10
                    | CLEANUP_PLAN_SCHEMA_V11
                    | CLEANUP_PLAN_SCHEMA_V12
                    | CLEANUP_PLAN_SCHEMA_V13
                    | CLEANUP_PLAN_SCHEMA_V15
                    | CLEANUP_PLAN_SCHEMA_V16
                    | CLEANUP_PLAN_SCHEMA_V17
                    | CLEANUP_PLAN_SCHEMA_V18
            )
        })
        && super::native_import::declares_native_rust_import(interfaces)
    {
        return Err(Diagnostic::io(
            "SPX-G410",
            "native Rust import Graph v25 cannot mask CleanupPlan v10 iterator semantics",
        ));
    }
    if parts_use_iterator(types, functions, function_templates, function_instances) {
        // Validate all older cleanup/loan composition first.  v38 is the
        // projection version for the iterator facts, never a bypass for the
        // retained cleanup evidence.
        select_schema(
            program,
            functions
                .iter()
                .chain(function_instances.iter().map(|instance| &instance.function)),
            super::native_import::declares_native_rust_import(interfaces),
            super::graph_schema_from_parts_without_loans(
                interfaces,
                types,
                functions,
                function_templates,
            )?,
            false,
        )?;
        return Ok(iterator_schema);
    }
    if functions
        .iter()
        .chain(function_instances.iter().map(|instance| &instance.function))
        .any(super::function_values::function_has_closure)
        || function_templates
            .iter()
            .any(crate::hir::closure::template_has_closure)
    {
        return Ok("semaprax.graph.v37");
    }
    if functions
        .iter()
        .chain(function_instances.iter().map(|instance| &instance.function))
        .any(crate::hir::function_value::function_uses_value)
        || function_templates
            .iter()
            .any(crate::hir::function_value::template_uses_value)
    {
        return Ok("semaprax.graph.v36");
    }
    let schema = select_schema(
        program,
        functions
            .iter()
            .chain(function_instances.iter().map(|instance| &instance.function)),
        super::native_import::declares_native_rust_import(interfaces),
        super::graph_schema_from_parts_without_loans(
            interfaces,
            types,
            functions,
            function_templates,
        )?,
        false,
    )?;
    Ok(
        if super::generic_mapping::requires_v35(function_templates) {
            "semaprax.graph.v35"
        } else if function_templates
            .iter()
            .any(crate::hir::generic_result::profile)
        {
            "semaprax.graph.v34"
        } else {
            schema
        },
    )
}

pub(super) fn pre_filesystem_graph_schema(
    program: &ResolvedProgram,
) -> Result<&'static str, Diagnostic> {
    let iterator_schema = iterator_loop_schema(
        Some(program),
        None,
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
        &program.function_templates,
    )?;
    if program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| {
            matches!(
                function.cleanup_plan.schema,
                CLEANUP_PLAN_SCHEMA_V10
                    | CLEANUP_PLAN_SCHEMA_V11
                    | CLEANUP_PLAN_SCHEMA_V12
                    | CLEANUP_PLAN_SCHEMA_V13
                    | CLEANUP_PLAN_SCHEMA_V15
                    | CLEANUP_PLAN_SCHEMA_V16
                    | CLEANUP_PLAN_SCHEMA_V17
                    | CLEANUP_PLAN_SCHEMA_V18
            )
        })
        && super::native_import::declares_native_rust_import(&program.interfaces)
    {
        return Err(Diagnostic::io(
            "SPX-G410",
            "native Rust import Graph v25 cannot mask CleanupPlan v10 iterator semantics",
        ));
    }
    if super::prelude_binding::uses_iterator(program) {
        program_schema(
            program,
            !program.function_instances.is_empty()
                || requires_generic_result_schema(program)
                || super::generic_mapping::requires_v35(&program.function_templates)
                || crate::hir::function_value::requires_function_values(program)
                || super::owned_text_record_loans::requires(program)
                || super::owned_collection_records::requires(program)
                || super::projected_string_view::requires(program)
                || super::owned_nested_outcome::requires(program)
                || super::scoped_vec_field::requires(program)
                || crate::vec_ops::string_slot::resolved_uses(program)
                || crate::hir::vec_constructor::program_uses(program)?,
        )?;
        return Ok(iterator_schema);
    }
    if crate::hir::closure::requires_closure_projection(program) {
        return Ok("semaprax.graph.v37");
    }
    if crate::hir::function_value::requires_function_values(program) {
        return Ok("semaprax.graph.v36");
    }
    if program.function_instances.is_empty()
        && !requires_generic_result_schema(program)
        && !super::generic_mapping::requires_v35(&program.function_templates)
        && !super::owned_text_record_loans::requires(program)
        && !super::owned_collection_records::requires(program)
        && !super::projected_string_view::requires(program)
        && !super::owned_nested_outcome::requires(program)
        && !super::scoped_vec_field::requires(program)
        && !super::byte_helper_renewal::requires(program)
        && !super::finite_byte_scratch::requires(program)
        && !super::consuming_vec_renewal::requires(program)
        && !crate::hir::vec_constructor::program_uses(program)?
        && !crate::vec_ops::string_slot::resolved_uses(program)
    {
        return legacy_graph_schema(program);
    }
    generic_payload_schema(program)?;
    Ok(
        if super::generic_mapping::requires_v35(&program.function_templates) {
            "semaprax.graph.v35"
        } else {
            "semaprax.graph.v34"
        },
    )
}

pub(super) fn requires_generic_result_schema(program: &ResolvedProgram) -> bool {
    program
        .function_templates
        .iter()
        .any(crate::hir::generic_result::profile)
}

/// The additive generic graph can compose authenticated ordinary local loans
/// with nested cleanup. Frozen nested graph versions admitted only projected
/// nested-leaf loans; their renderer and rejection remain unchanged.
pub(super) fn generic_payload_schema(
    program: &ResolvedProgram,
) -> Result<&'static str, Diagnostic> {
    if super::consuming_vec_renewal::requires(program) {
        return super::consuming_vec_renewal::graph_schema(program);
    }
    if super::finite_byte_scratch::requires(program) {
        return super::finite_byte_scratch::graph_schema(program);
    }
    if super::byte_helper_renewal::requires(program) {
        return super::byte_helper_renewal::graph_schema(program);
    }
    program_schema(
        program,
        !program.function_instances.is_empty()
            || requires_generic_result_schema(program)
            || super::generic_mapping::requires_v35(&program.function_templates)
            || crate::hir::function_value::requires_function_values(program)
            || super::owned_text_record_loans::requires(program)
            || super::owned_collection_records::requires(program)
            || super::projected_string_view::requires(program)
            || super::owned_nested_outcome::requires(program)
            || super::scoped_vec_field::requires(program)
            || crate::vec_ops::string_slot::resolved_uses(program),
    )
}

pub(crate) fn legacy_graph_schema(program: &ResolvedProgram) -> Result<&'static str, Diagnostic> {
    if crate::hir::vec_constructor::program_uses(program)? {
        return Err(Diagnostic::io(
            "SPX-G410",
            "Vec constructors require Graph v81",
        ));
    }
    if crate::vec_ops::string_slot::resolved_uses(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "String slot views require Graph v80",
        ));
    }
    if super::consuming_vec_renewal::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "consuming owned-record renewal requires Graph v79",
        ));
    }
    if super::finite_byte_scratch::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "finite owned-iterator scratch requires Graph v78",
        ));
    }
    if super::byte_helper_renewal::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "byte helper renewal requires Graph v76",
        ));
    }
    if super::owned_nested_outcome::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "owning nested outcomes require Graph v74",
        ));
    }
    if super::projected_string_view::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "projected String views require Graph v73",
        ));
    }
    if super::owned_collection_records::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "nested collection records require Graph v72",
        ));
    }
    if super::owned_text_record_loans::requires(program) {
        return Err(Diagnostic::io(
            "SPX-G410",
            "owned text record loans require Graph v69",
        ));
    }
    program_schema(program, false)
}

fn program_schema(
    program: &ResolvedProgram,
    generic_composition: bool,
) -> Result<&'static str, Diagnostic> {
    super::work_counter::record(super::work_counter::Work::SchemaSelection, 1);
    let iterator_schema = iterator_loop_schema(
        Some(program),
        None,
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
        &program.function_templates,
    )?;
    let has_iterator = super::prelude_binding::uses_iterator(program);
    let schema = select_schema(
        Some(program),
        program
            .functions
            .iter()
            .chain(program.function_instances.iter().map(|i| &i.function)),
        super::native_import::declares_native_rust_import(&program.interfaces),
        super::graph_schema_from_parts_without_loans(
            &program.interfaces,
            &program.types,
            &program.functions,
            &program.function_templates,
        )?,
        generic_composition,
    )?;
    if has_iterator {
        return Ok(iterator_schema);
    }
    if crate::hir::function_value::requires_function_values(program) {
        if !generic_composition {
            return Err(composition_error("function values require Graph v36"));
        }
        return Ok(
            if crate::hir::closure::requires_closure_projection(program) {
                "semaprax.graph.v37"
            } else {
                "semaprax.graph.v36"
            },
        );
    }
    if super::generic_mapping::requires_v35(&program.function_templates) {
        if !generic_composition {
            return Err(composition_error(
                "explicit generic forwarding requires Graph v35",
            ));
        }
        return Ok("semaprax.graph.v35");
    }
    if requires_generic_result_schema(program) {
        if !generic_composition {
            return Err(composition_error(
                "generic owned Result templates require additive Graph v34",
            ));
        }
        return Ok("semaprax.graph.v34");
    }
    Ok(schema)
}

pub(super) fn graph_schema_includes_modern_composite_facts(schema: &str) -> bool {
    matches!(
        schema,
        "semaprax.graph.v21"
            | "semaprax.graph.v22"
            | "semaprax.graph.v23"
            | "semaprax.graph.v24"
            | "semaprax.graph.v26"
            | "semaprax.graph.v27"
            | "semaprax.graph.v28"
            | "semaprax.graph.v29"
            | "semaprax.graph.v30"
            | "semaprax.graph.v31"
            | "semaprax.graph.v32"
            | "semaprax.graph.v33"
            | "semaprax.graph.v34"
            | "semaprax.graph.v35"
            | "semaprax.graph.v36"
            | "semaprax.graph.v37"
            | "semaprax.graph.v38"
            | "semaprax.graph.v39"
            | "semaprax.graph.v40"
            | "semaprax.graph.v41"
            | "semaprax.graph.v42"
            | "semaprax.graph.v43"
            | "semaprax.graph.v45"
            | "semaprax.graph.v46"
            | "semaprax.graph.v62"
            | "semaprax.graph.v63"
            | "semaprax.graph.v64"
            | "semaprax.graph.v65"
            | "semaprax.graph.v66"
            | "semaprax.graph.v67"
            | "semaprax.graph.v68"
            | "semaprax.graph.v69"
            | "semaprax.graph.v70"
            | "semaprax.graph.v71"
            | "semaprax.graph.v72"
            | "semaprax.graph.v73"
            | "semaprax.graph.v74"
            | "semaprax.graph.v76"
            | "semaprax.graph.v78"
            | "semaprax.graph.v79"
            | "semaprax.graph.v80"
            | "semaprax.graph.v81"
            | "semaprax.graph.v82"
            | "semaprax.graph.v83"
            | "semaprax.graph.v84"
            | "semaprax.graph.v85"
            | super::byte_partition::SCHEMA
            | direct_byte_read::SCHEMA
            | direct_byte_read::RANGED_SCHEMA
            | direct_byte_read::TASK_SCHEMA
            | direct_byte_read::SIBLING_SCHEMA
            | direct_byte_read::RECORD_TASK_SCHEMA
            | direct_byte_read::PARAMETERIZED_TASK_SCHEMA
            | "semaprax.graph.v77"
            | "semaprax.graph.v75"
    )
}

pub(super) fn graph_schema_includes_loans(schema: &str) -> bool {
    matches!(
        schema,
        "semaprax.graph.v23"
            | "semaprax.graph.v24"
            | "semaprax.graph.v27"
            | "semaprax.graph.v29"
            | "semaprax.graph.v31"
            | "semaprax.graph.v32"
            | "semaprax.graph.v33"
            | "semaprax.graph.v34"
            | "semaprax.graph.v35"
            | "semaprax.graph.v36"
            | "semaprax.graph.v37"
            | "semaprax.graph.v38"
            | "semaprax.graph.v39"
            | "semaprax.graph.v40"
            | "semaprax.graph.v41"
            | "semaprax.graph.v42"
            | "semaprax.graph.v43"
            | "semaprax.graph.v45"
            | "semaprax.graph.v46"
            | "semaprax.graph.v62"
            | "semaprax.graph.v63"
            | "semaprax.graph.v64"
            | "semaprax.graph.v65"
            | "semaprax.graph.v66"
            | "semaprax.graph.v67"
            | "semaprax.graph.v68"
            | "semaprax.graph.v69"
            | "semaprax.graph.v70"
            | "semaprax.graph.v71"
            | "semaprax.graph.v72"
            | "semaprax.graph.v73"
            | "semaprax.graph.v74"
            | "semaprax.graph.v76"
            | "semaprax.graph.v78"
            | "semaprax.graph.v79"
            | "semaprax.graph.v80"
            | "semaprax.graph.v81"
            | "semaprax.graph.v82"
            | "semaprax.graph.v83"
            | "semaprax.graph.v84"
            | "semaprax.graph.v85"
            | super::byte_partition::SCHEMA
            | direct_byte_read::SCHEMA
            | direct_byte_read::RANGED_SCHEMA
            | direct_byte_read::TASK_SCHEMA
            | direct_byte_read::SIBLING_SCHEMA
            | direct_byte_read::RECORD_TASK_SCHEMA
            | direct_byte_read::PARAMETERIZED_TASK_SCHEMA
            | "semaprax.graph.v77"
            | "semaprax.graph.v75"
    )
}

pub(super) fn graph_schema_includes_projected_provenance(schema: &str) -> bool {
    matches!(
        schema,
        "semaprax.graph.v24"
            | "semaprax.graph.v27"
            | "semaprax.graph.v29"
            | "semaprax.graph.v31"
            | "semaprax.graph.v33"
            | "semaprax.graph.v34"
            | "semaprax.graph.v35"
            | "semaprax.graph.v36"
            | "semaprax.graph.v37"
            | "semaprax.graph.v38"
            | "semaprax.graph.v39"
            | "semaprax.graph.v40"
            | "semaprax.graph.v41"
            | "semaprax.graph.v42"
            | "semaprax.graph.v43"
            | "semaprax.graph.v45"
            | "semaprax.graph.v46"
            | "semaprax.graph.v62"
            | "semaprax.graph.v63"
            | "semaprax.graph.v64"
            | "semaprax.graph.v65"
            | "semaprax.graph.v66"
            | "semaprax.graph.v67"
            | "semaprax.graph.v68"
            | "semaprax.graph.v69"
            | "semaprax.graph.v70"
            | "semaprax.graph.v71"
            | "semaprax.graph.v72"
            | "semaprax.graph.v73"
            | "semaprax.graph.v74"
            | "semaprax.graph.v76"
            | "semaprax.graph.v78"
            | "semaprax.graph.v79"
            | "semaprax.graph.v80"
            | "semaprax.graph.v81"
            | "semaprax.graph.v82"
            | "semaprax.graph.v83"
            | "semaprax.graph.v84"
            | "semaprax.graph.v85"
            | super::byte_partition::SCHEMA
            | direct_byte_read::SCHEMA
            | direct_byte_read::RANGED_SCHEMA
            | direct_byte_read::TASK_SCHEMA
            | direct_byte_read::SIBLING_SCHEMA
            | direct_byte_read::RECORD_TASK_SCHEMA
            | direct_byte_read::PARAMETERIZED_TASK_SCHEMA
            | "semaprax.graph.v77"
            | "semaprax.graph.v75"
    )
}

pub(super) fn rejected_evidence_schema(schema: &str) -> Option<Diagnostic> {
    let message = match schema {
        super::byte_partition::SCHEMA => "byte partition graph is outside this evidence flow's admission",
        direct_byte_read::SCHEMA => "nested owned records composed with direct helper byte reads select `semaprax.graph.v87`, which is outside this evidence flow's admission",
        direct_byte_read::PARAMETERIZED_TASK_SCHEMA => "mixed projected tasks with scalar arguments require Graph v92 outside this evidence flow",
        direct_byte_read::RECORD_TASK_SCHEMA => "mixed task record transfers require Graph v91 outside this evidence flow",
        direct_byte_read::SIBLING_SCHEMA => "mixed tasks with views of sibling byte fields require Graph v90 outside this evidence flow",
        direct_byte_read::TASK_SCHEMA => "mixed task scopes with projected byte loans and direct reads require Graph v89 outside this evidence flow",
        direct_byte_read::RANGED_SCHEMA => "nested owned records composed with direct helper byte reads and local array ranges select `semaprax.graph.v88`, which is outside this evidence flow's admission",
        "semaprax.graph.v85" => { "scoped Vec field source forms select `semaprax.graph.v85`, which is outside this evidence flow's admission" }
        "semaprax.graph.v75" => {
            "scoped Vec field reads select `semaprax.graph.v75`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v71" => {
            "owned-String byte-view composition selects `semaprax.graph.v71`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v70" => {
            "same-owner byte-buffer renewal selects `semaprax.graph.v70`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v69" => {
            "owned-text record loans select `semaprax.graph.v69`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v68" => {
            "String replacement selects `semaprax.graph.v68`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v67" => {
            "owned-record iteration selects `semaprax.graph.v67`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v66" => {
            "ordinary Vec renewal selects `semaprax.graph.v66`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v27" => {
            "nested owned-record programs composed with shared loans select `semaprax.graph.v27`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v26" => {
            "nested owned-record programs select `semaprax.graph.v26`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v29" => {
            "nested owned-record destructuring composed with authenticated projected loans selects `semaprax.graph.v29`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v28" => {
            "nested owned-record destructuring selects `semaprax.graph.v28`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v31" => {
            "nested owned-record update composed with authenticated projected loans selects `semaprax.graph.v31`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v30" => {
            "nested owned-record update selects `semaprax.graph.v30`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v33" => {
            "owned-variant programs composed with projected shared loans select `semaprax.graph.v33`, which is outside this evidence flow's admission"
        }
        "semaprax.graph.v32" => {
            "owned-variant programs composed with shared loans select `semaprax.graph.v32`, which is outside this evidence flow's admission"
        }
        _ => return None,
    };
    Some(Diagnostic::io("SPX-G410", message))
}

pub(super) fn reject_nested_native_flags(
    has_nested_cleanup: bool,
    has_native_import: bool,
) -> Result<(), Diagnostic> {
    if has_nested_cleanup && has_native_import {
        return Err(Diagnostic::io(
            "SPX-G410",
            "native Rust import Graph v25 cannot mask nested owned-record Graph v26-v31 semantics",
        ));
    }
    Ok(())
}

fn iterator_loop_schema<'a>(
    program: Option<&ResolvedProgram>,
    renewal_authority: Option<&dyn RetainedAuthority>,
    functions: impl IntoIterator<Item = &'a ResolvedFunction>,
    templates: &(impl crate::hir::items::ItemSource<crate::hir::ResolvedFunctionTemplate> + ?Sized),
) -> Result<&'static str, Diagnostic> {
    let mut has_loop = templates
        .iter()
        .any(crate::hir::iterator_loop::template_contains);
    let mut has_renewal = templates
        .iter()
        .any(crate::hir::iterator_loop::template_requires_renewal);
    // The program of an authority is already validated as a whole.
    let mut lexical_replayed = renewal_authority.is_some_and(|held| held.program().is_some());
    for function in functions {
        let lexical_overlay =
            authenticate_lexical_overlay(program, function, &mut lexical_replayed)?;
        let expected_renewal = crate::hir::iterator_loop::function_requires_renewal(function)
            || program.map_or_else(
                || crate::hir::iterator_loop::function_may_require_record_renewal(function),
                |program| {
                    crate::hir::iterator_loop::function_requires_record_renewal(program, function)
                },
            );
        let expected_loop =
            crate::hir::iterator_loop::function_contains(function) || expected_renewal;
        let owned_iterator = crate::iterator_ops::function_uses_owned_iterator(function)
            || program.map_or_else(
                || crate::iterator_ops::function_uses_record_iterator(function),
                |program| {
                    crate::iterator_ops::function_uses_record_iterator_in(
                        &program.declarations,
                        function,
                    )
                },
            );
        if owned_iterator
            && !lexical_overlay
            && !matches!(
                function.cleanup_plan.schema,
                CLEANUP_PLAN_SCHEMA_V13
                    | CLEANUP_PLAN_SCHEMA_V15
                    | CLEANUP_PLAN_SCHEMA_V16
                    | CLEANUP_PLAN_SCHEMA_V17
            )
        {
            return Err(composition_error("owned iterator cleanup schema disagrees"));
        }
        // Without retained declarations the frozen from-parts view cannot
        // authenticate the additive nominal Copy-record renewal classifier.
        let ordinary_renewal = program.map_or_else(
            || {
                renewal_authority.map_or_else(
                    || crate::hir::vec_loop_renewal::requires(function),
                    |authority| authority.renews(function),
                )
            },
            |program| crate::hir::vec_loop_renewal::requires_in(program, function),
        );
        let string_replacement = crate::string_ops::replacement::requires(function);
        let byte_renewal = crate::byte_ops::requires_same_owner_set(function);
        if !lexical_overlay
            && (function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V17) != byte_renewal
        {
            return Err(composition_error(
                "byte-buffer renewal cleanup schema disagrees",
            ));
        }
        if !lexical_overlay
            && (function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V16)
                != (!byte_renewal && string_replacement)
        {
            return Err(composition_error(
                "String replacement cleanup schema disagrees",
            ));
        }
        if !lexical_overlay
            && (function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V15)
                != (!byte_renewal && !string_replacement && ordinary_renewal)
        {
            return Err(composition_error(
                "ordinary Vec renewal cleanup schema disagrees",
            ));
        }
        if !lexical_overlay
            && !owned_iterator
            && !ordinary_renewal
            && !string_replacement
            && !byte_renewal
            && (expected_loop
                != matches!(
                    function.cleanup_plan.schema,
                    CLEANUP_PLAN_SCHEMA_V11 | CLEANUP_PLAN_SCHEMA_V12 | CLEANUP_PLAN_SCHEMA_V13
                )
                || expected_renewal != (function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V12))
        {
            return Err(composition_error(
                "iterator loop shape and CleanupPlan v11/v12 selection disagree",
            ));
        }
        has_loop |= expected_loop;
        has_renewal |= expected_renewal;
    }
    Ok(if has_renewal {
        "semaprax.graph.v40"
    } else if has_loop {
        "semaprax.graph.v39"
    } else {
        "semaprax.graph.v38"
    })
}

pub(super) fn has_iterator_cleanup(function: &ResolvedFunction) -> bool {
    if matches!(
        function.cleanup_plan.schema,
        CLEANUP_PLAN_SCHEMA_V14
            | CLEANUP_PLAN_SCHEMA_V15
            | CLEANUP_PLAN_SCHEMA_V16
            | CLEANUP_PLAN_SCHEMA_V17
            | CLEANUP_PLAN_SCHEMA_V18
    ) {
        return function
            .cleanup
            .flags
            .iter()
            .any(|flag| flag.lifecycle.as_str() == crate::cleanup::ITER_DROP_LIFECYCLE_ID)
            || crate::hir::iterator_loop::function_contains(function)
            || crate::iterator_ops::function_uses_owned_iterator(function)
            || crate::iterator_ops::function_uses_record_iterator(function);
    }
    matches!(
        function.cleanup_plan.schema,
        CLEANUP_PLAN_SCHEMA_V10
            | CLEANUP_PLAN_SCHEMA_V11
            | CLEANUP_PLAN_SCHEMA_V12
            | CLEANUP_PLAN_SCHEMA_V13
            | CLEANUP_PLAN_SCHEMA_V15
            | CLEANUP_PLAN_SCHEMA_V16
            | CLEANUP_PLAN_SCHEMA_V17
    )
}

pub(super) fn has_nested_cleanup(function: &ResolvedFunction) -> bool {
    if matches!(
        function.cleanup_plan.schema,
        CLEANUP_PLAN_SCHEMA_V14
            | CLEANUP_PLAN_SCHEMA_V15
            | CLEANUP_PLAN_SCHEMA_V16
            | CLEANUP_PLAN_SCHEMA_V17
    ) {
        return function.cleanup.slots.iter().any(|slot| {
            crate::cleanup::cleanup_shape_profile(&slot.shape)
                .is_ok_and(|shape| shape.has_nested_owned_bytes)
        });
    }
    matches!(
        function.cleanup_plan.schema,
        CLEANUP_PLAN_SCHEMA_V7 | CLEANUP_PLAN_SCHEMA_V8 | CLEANUP_PLAN_SCHEMA_V9
    )
}

// A source-bound lexical overlay cannot stand in for underlying family facts.
fn authenticate_lexical_overlay(
    program: Option<&ResolvedProgram>,
    function: &ResolvedFunction,
    replayed: &mut bool,
) -> Result<bool, Diagnostic> {
    let selected = function.cleanup_plan.schema == CLEANUP_PLAN_SCHEMA_V18;
    let required = crate::hir::lexical_exit::requires(function)?;
    if !selected && !required && function.cleanup_plan.lexical_control.is_none() {
        return Ok(false);
    }
    let program = program.ok_or_else(|| {
        composition_error("lexical composition requires retained typed program authority")
    })?;
    if selected && !required {
        return Err(composition_error(
            "lexical cleanup schema has no authored exits",
        ));
    }
    let owner = crate::hir::lexical_exit::owner(program, function)?;
    crate::hir::lexical_exit::validate_function(program, function, &owner)?;
    if !*replayed {
        crate::cleanup_plan::validate_program(program)?;
        *replayed = true;
    }
    Ok(selected)
}

#[cfg(test)]
#[path = "nested_owned/lexical_composition_tests.rs"]
mod lexical_composition_tests;
