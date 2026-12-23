//! Closed selection and iterative work admission before recursive lowering.

use super::{error, Export, PreparedSelection};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, IdentityOrigin, OwnershipMode, ResolvedExprKind, ResolvedFunction, ResolvedProgram,
    ResolvedStatement, ResolvedType, ValueId,
};
use crate::loop_calls::resolved_copy_class as copy_class;
use crate::wasm::aggregate::text_output;
use std::collections::BTreeSet;

pub(super) fn prepare(
    program: &ResolvedProgram,
    ids: &[String],
) -> Result<PreparedSelection, Diagnostic> {
    prepare_profile(program, ids, false, false, false, false)
}

pub(super) fn prepare_copy_variants(
    program: &ResolvedProgram,
    ids: &[String],
) -> Result<PreparedSelection, Diagnostic> {
    prepare_profile(program, ids, true, false, false, false)
}

pub(super) fn prepare_replacements(
    program: &ResolvedProgram,
    ids: &[String],
) -> Result<PreparedSelection, Diagnostic> {
    prepare_profile(program, ids, true, true, false, false)
}
pub(super) fn prepare_general_loop_matches(
    program: &ResolvedProgram,
    ids: &[String],
) -> Result<PreparedSelection, Diagnostic> {
    prepare_profile(program, ids, true, true, true, false)
}

pub(super) fn prepare_toolkit(
    program: &ResolvedProgram,
    ids: &[String],
) -> Result<PreparedSelection, Diagnostic> {
    prepare_profile(program, ids, true, true, true, true)
}

fn prepare_profile(
    program: &ResolvedProgram,
    ids: &[String],
    copy_variants: bool,
    replacements: bool,
    general_guards: bool,
    toolkit: bool,
) -> Result<PreparedSelection, Diagnostic> {
    if !(1..=32).contains(&ids.len()) {
        return Err(error("standalone String selection requires 1..=32 exports"));
    }
    // Check the whole request before resolving any export, so a duplicate
    // still takes precedence over an absent or unsupported function.
    let mut roots = ids.iter().map(String::as_str).collect::<Vec<_>>();
    roots.sort_unstable();
    if roots.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(error("standalone String selection repeats an identity"));
    }
    let mut exports = Vec::with_capacity(roots.len());
    for id in roots {
        let function = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == id)
            .ok_or_else(|| error("standalone String export is absent"))?;
        if !program
            .declarations
            .declaration(&function.id)
            .is_some_and(|declaration| declaration.identity_origin == IdentityOrigin::Explicit)
            || function.params.len() > 8
            || !public_scalar(&function.return_type)
            || function.params.iter().any(|parameter| {
                parameter.ownership != OwnershipMode::Value || !public_scalar(&parameter.ty)
            })
        {
            return Err(error(
                "standalone String export requires an explicit identity and bounded value i64/bool signature",
            ));
        }
        exports.push(Export {
            id: function.id.clone(),
            parameters: function
                .params
                .iter()
                .map(|parameter| parameter.ty.clone())
                .collect(),
            result: function.return_type.clone(),
        });
    }
    let calls = crate::call_index::PersistentCallIndex::build(program)?;
    let mut closure = BTreeSet::new();
    let mut pending = exports.iter().map(|export| &export.id).collect::<Vec<_>>();
    while let Some(id) = pending.pop() {
        if !closure.insert(id.clone()) {
            continue;
        }
        if closure.len() > 256 {
            return Err(error("standalone String closure exceeds 256 functions"));
        }
        let children = calls
            .calls_by_owner()
            .get(id)
            .ok_or_else(|| error("standalone String callee is absent"))?;
        pending.extend(children.iter().filter(|id| !closure.contains(*id)));
    }
    let literal_format = crate::literal_format::functions_use(
        program
            .functions
            .iter()
            .filter(|function| closure.contains(&function.id)),
    );
    let mut nodes = 0usize;
    let mut literals = BTreeSet::new();
    let mut literal_bytes = 0usize;
    for function in program
        .functions
        .iter()
        .filter(|function| closure.contains(&function.id))
    {
        let owned_string_roots = owned_string_roots(function);
        if !replacements && crate::string_ops::replacement::requires(function) {
            return Err(error(
                "whole String replacement requires the explicit string-replacement-v1 profile",
            ));
        }
        if toolkit {
            if let Some(effect) = function.effects.iter().find(|effect| {
                *effect != crate::string_ops::FILE_READ_TEXT_EFFECT
                    && !text_output::is_effect(effect)
            }) {
                return Err(error(
                    "standalone String internal signature is outside the closed profile",
                )
                .with_help(format!(
                    "`{}` uses `{effect}`; a text-toolkit-v1 export may use only `fs.read`, `process.stderr.write` and `process.stdout.write`",
                    function.name
                )));
            }
        }
        if (!toolkit && !function.effects.is_empty())
            || !(signature_type(
                program,
                &function.return_type,
                copy_variants,
                toolkit,
                general_guards,
                literal_format,
            ) || general_guards
                && crate::variant_guards::copy_variant(
                    &program.declarations,
                    &function.return_type,
                ))
            || function.params.iter().any(|parameter| {
                // By-value String source parameters are implicitly Own in
                // validated HIR; only the internal Copy scalars are Value.
                let ownership = if parameter.ty == ResolvedType::String
                    || toolkit
                        && (crate::map_ops::is_collection(&parameter.ty)
                            || hir::is_admitted_owned_string_variant(
                                &program.declarations,
                                &parameter.ty,
                            )
                            || hir::owned_text_record::admitted(
                                &parameter.ty,
                                &program.declarations,
                            )) {
                    OwnershipMode::Own
                } else if toolkit && parameter.ty == ResolvedType::Str {
                    OwnershipMode::Borrow
                } else {
                    OwnershipMode::Value
                };
                !(parameter.ownership == ownership
                    || toolkit
                        && (hir::is_admitted_owned_string_variant(
                            &program.declarations,
                            &parameter.ty,
                        ) || parameter.ty == ResolvedType::String
                            || crate::map_ops::is_collection(&parameter.ty)
                            || hir::owned_text_record::admitted(
                                &parameter.ty,
                                &program.declarations,
                            ))
                        && matches!(
                            parameter.ownership,
                            OwnershipMode::Own | OwnershipMode::Borrow
                        ))
                    || !(signature_type(
                        program,
                        &parameter.ty,
                        copy_variants,
                        toolkit,
                        general_guards,
                        literal_format,
                    ) || general_guards
                        && crate::variant_guards::copy_variant(
                            &program.declarations,
                            &parameter.ty,
                        ))
            })
        {
            return Err(error(
                "standalone String internal signature is outside the closed profile",
            ));
        }
        let mut expressions = function
            .requires
            .iter()
            .chain(&function.ensures)
            .chain(std::iter::once(&function.body))
            .map(|expression| (expression, 1usize))
            .collect::<Vec<_>>();
        // Direct operands of writes, visited after the write itself.
        let mut written = BTreeSet::new();
        while let Some((expression, depth)) = expressions.pop() {
            nodes = nodes
                .checked_add(1)
                .filter(|nodes| *nodes <= 65_536)
                .ok_or_else(|| {
                    error("standalone String expression inventory exceeds 65536 nodes")
                })?;
            let lexical_bottom = expression.ty == ResolvedType::Never
                && function.cleanup_plan.lexical_control.is_some()
                && matches!(
                    expression.kind,
                    ResolvedExprKind::LexicalExit { .. }
                        | ResolvedExprKind::Block { .. }
                        | ResolvedExprKind::If { .. }
                        | ResolvedExprKind::Match { .. }
                );
            if depth > 256
                || !(lexical_bottom
                    || expression_type(
                        program,
                        &expression.ty,
                        copy_variants,
                        toolkit,
                        general_guards,
                        literal_format,
                    ))
            {
                return Err(error(
                    "standalone String expression depth or type is outside the profile",
                ));
            }
            if copy_variants
                && !general_guards
                && matches!(expression.kind, ResolvedExprKind::Match { .. })
                && crate::variant_guards::copy_variant(&program.declarations, &expression.ty)
            {
                return Err(error(
                    "Copy variant match results require the explicit general-loop-match-v1 profile",
                ));
            }
            if copy_variants
                && !general_guards
                && matches!(&expression.kind, ResolvedExprKind::Match {scrutinee,arms,..} if crate::variant_guards::copy_variant(&program.declarations,&scrutinee.ty) && arms.iter().any(|arm| arm.guard.as_ref().is_some_and(|guard| !crate::variant_guards::scalar_guard_shape(guard) || !matches!(arm.pattern,hir::ResolvedMatchPattern::Variant {..}))))
            {
                return Err(error(
                    "general Copy variant guards require the explicit general-loop-match-v1 profile",
                ));
            }
            let write = text_output::written_bytes(expression).filter(|_| toolkit);
            if let Some(bytes) = write {
                written.insert(&bytes.id);
            }
            match &expression.kind {
                _ if write.is_some() => {}
                ResolvedExprKind::LexicalExit { kind, target, .. }
                    if function.cleanup_plan.lexical_exit(&expression.id).is_some_and(|(certificate, _)| certificate.kind == *kind && certificate.target == *target) => {}
                ResolvedExprKind::Float64(_) | ResolvedExprKind::Float32(_) | ResolvedExprKind::Int32(_) if toolkit || general_guards => {}
                ResolvedExprKind::Int(_)
                | ResolvedExprKind::Bool(_)
                | ResolvedExprKind::Char(_)
                | ResolvedExprKind::Unary { .. }
                | ResolvedExprKind::Binary { .. }
                | ResolvedExprKind::If { .. } => {}
                ResolvedExprKind::Uint8(_) | ResolvedExprKind::Usize(_)
                    if copy_variants || literal_format => {}
                ResolvedExprKind::ArrayU8(_)
                | ResolvedExprKind::RepeatArrayU8 { .. }
                    if copy_variants => {}
                ResolvedExprKind::ConstructRecord { .. } if toolkit && (hir::is_admitted_copy_aggregate_variant_field(&program.declarations, &expression.ty) || copy_class(&program.declarations, &expression.ty) || hir::owned_text_record::admitted(&expression.ty, &program.declarations)) => {}
                ResolvedExprKind::Upcast { source }
                    if toolkit && copy_class(&program.declarations, &source.ty) && copy_class(&program.declarations, &expression.ty) => {}
                ResolvedExprKind::ConstructVariant { .. }
                    if copy_variants && (crate::variant_guards::copy_variant(&program.declarations, &expression.ty) || toolkit && hir::is_admitted_owned_string_variant(&program.declarations, &expression.ty)) => {}
                // The shared lowering takes the owned path only when both the
                // operand and the residual are admitted owned instances.
                ResolvedExprKind::Try { operand, residual_type, .. }
                    if toolkit && hir::is_admitted_owned_string_variant(&program.declarations, &operand.ty)
                        && hir::is_admitted_owned_string_variant(&program.declarations, residual_type) => {}
                ResolvedExprKind::BorrowPlace { operation, place }
                    if toolkit && operation.as_str() == crate::byte_ops::STRING_AS_STR_ID && place.projections.is_empty() => {}
                ResolvedExprKind::BorrowPlace { operation, place }
                    if toolkit
                        && admits_owned_string_byte_view(
                            program,
                            function,
                            expression,
                            operation.as_str(),
                            place,
                            &owned_string_roots,
                        ) || toolkit
                        && written.contains(&expression.id)
                        && admits_written_text(function, expression, operation.as_str(), place, &owned_string_roots) => {}
                ResolvedExprKind::BorrowPlace { operation, place }
                    if copy_variants && operation.as_str() == crate::byte_ops::ARRAY_AS_SLICE_ID && place.projections.is_empty() => {}
                ResolvedExprKind::VecConstructor { .. } => return Err(error("Vec constructors are outside the standalone String arena profile")),
                    ResolvedExprKind::BorrowedUtf8Literal(_) => {
                    return Err(error("static borrowed UTF-8 literals are outside the standalone String arena profile"));
                }
                ResolvedExprKind::String(value) => {
                    // The selected profile owns the fixed literal segment's
                    // admission. Match the emitter's exact UTF-8 deduplication
                    // without allocating another copy of the payload bytes.
                    if literals.insert(value.as_str()) {
                        literal_bytes = literal_bytes
                            .checked_add(value.len())
                            .filter(|bytes| *bytes <= 65_536)
                            .ok_or_else(|| {
                                error("standalone String literal pool exceeds 65536 bytes")
                            })?;
                    }
                }
                ResolvedExprKind::Place(place) if place.projections.is_empty() || toolkit && place.projections.iter().all(|projection| matches!(projection, hir::PlaceProjection::Field(_))) => {}
                ResolvedExprKind::LiteralFormat { .. } if literal_format => {}
                ResolvedExprKind::Call { callee, instance, type_arguments, args }
                    if toolkit && instance.is_none()
                        && crate::map_ops::by_id(callee.as_str()).and_then(|op| op.type_signature(type_arguments))
                            .is_some_and(|(params, result)| result == expression.ty && params.len() == args.len()
                                && params.iter().zip(args).all(|(ty, arg)| ty == &arg.ty)) => {}
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    type_arguments,
                    ..
                } if instance.is_none()
                    && type_arguments.is_empty()
                    && (closure.contains(callee)
                        || crate::string_ops::by_id(callee.as_str()).is_some_and(|op| op != crate::string_ops::StringOp::FromUtf8)
                        || toolkit && matches!(crate::str_ops::by_id(callee.as_str()), Some(crate::str_ops::StrOp::LenBytes | crate::str_ops::StrOp::CharAt))
                        || copy_variants && matches!(crate::byte_ops::by_id(callee.as_str()), Some(crate::byte_ops::ByteOp::Len | crate::byte_ops::ByteOp::Get))) => {}
                ResolvedExprKind::Block { statements, .. } => {
                    if !toolkit && statements.iter().any(|statement| matches!(statement,
                        ResolvedStatement::While { condition, .. } | ResolvedStatement::LexicalWhile { condition, .. } if condition_allocates_string(condition))) {
                        return Err(error("String condition temporaries require text-toolkit-v1"));
                    }
                    if statements.iter().any(|statement| {
                        matches!(
                            statement,
                            ResolvedStatement::Unsafe { .. }
                                | ResolvedStatement::Assign { field: Some(_), .. }
                        )
                    }) {
                        return Err(error(
                            "standalone String profile excludes unsafe or projected mutation",
                        ));
                    }
                }
                ResolvedExprKind::Match {
                    scrutinee,
                    arms,
                    mode,
                } if *mode == hir::ResolvedMatchMode::Value
                    && matches!(
                        scrutinee.ty,
                        ResolvedType::I64 | ResolvedType::Bool | ResolvedType::Char
                    )
                    && arms
                        .iter()
                        .all(|arm| arm.pattern_is_literal_or_irrefutable()) => {}
                ResolvedExprKind::Match { scrutinee, .. }
                    if toolkit && (hir::is_admitted_owned_string_variant(&program.declarations, &scrutinee.ty) || hir::is_admitted_copy_aggregate_variant_field(&program.declarations, &scrutinee.ty) || hir::owned_text_record::admitted(&scrutinee.ty, &program.declarations)) => {}
                ResolvedExprKind::Match { scrutinee, mode, .. }
                    if copy_variants && *mode == hir::ResolvedMatchMode::Value && crate::variant_guards::copy_variant(&program.declarations, &scrutinee.ty) => {}
                ResolvedExprKind::Match { scrutinee, .. }
                    if !matches!(
                        scrutinee.ty,
                        ResolvedType::I64 | ResolvedType::Bool | ResolvedType::Char
                    ) =>
                {
                    return Err(error(
                        "standalone String profile matches only `i64`, `bool`, or `char` scrutinees",
                    )
                    .with_help(
                        "run a variant or record `match` on the reference interpreter or native C11, \
                         or match an `i64` code in the exported Wasm function",
                    ))
                }
                _ => {
                    return Err(error(
                        "standalone String expression is outside the closed profile",
                    ))
                }
            }
            for child in crate::interpreter::trace_child_expressions(expression) {
                expressions.push((child, depth + 1));
            }
        }
    }
    Ok(PreparedSelection {
        exports,
        closure,
        literal_format,
    })
}

fn owned_string_roots(function: &ResolvedFunction) -> BTreeSet<ValueId> {
    let mut roots = function
        .params
        .iter()
        .filter(|parameter| {
            parameter.ty == ResolvedType::String && parameter.ownership == OwnershipMode::Own
        })
        .map(|parameter| parameter.id.clone())
        .collect::<BTreeSet<_>>();
    let mut pending = function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
        .collect::<Vec<_>>();
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Block { statements, .. } = &expression.kind {
            for statement in statements {
                if let ResolvedStatement::Let { binding, .. } = statement {
                    if binding.ty == ResolvedType::String && binding.ownership == OwnershipMode::Own
                    {
                        roots.insert(binding.id.clone());
                    }
                }
            }
        }
        if let ResolvedExprKind::Match { arms, .. } = &expression.kind {
            for arm in arms {
                include_owned_pattern_strings(&arm.pattern, &mut roots);
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    roots
}

fn include_owned_string(binding: &hir::ResolvedBinding, roots: &mut BTreeSet<ValueId>) {
    if binding.ty == ResolvedType::String && binding.ownership == OwnershipMode::Own {
        roots.insert(binding.id.clone());
    }
}

fn include_owned_record_pattern_strings(
    fields: &[hir::ResolvedRecordMatchPatternField],
    roots: &mut BTreeSet<ValueId>,
) {
    for field in fields {
        match &field.pattern {
            hir::ResolvedRecordMatchFieldPattern::Binding(binding) => {
                include_owned_string(binding, roots);
            }
            hir::ResolvedRecordMatchFieldPattern::Record { fields, .. } => {
                include_owned_record_pattern_strings(fields, roots);
            }
            hir::ResolvedRecordMatchFieldPattern::Wildcard => {}
        }
    }
}

fn include_owned_pattern_strings(
    pattern: &hir::ResolvedMatchPattern,
    roots: &mut BTreeSet<ValueId>,
) {
    match pattern {
        hir::ResolvedMatchPattern::Variant { fields, .. } => {
            for field in fields {
                include_owned_string(&field.binding, roots);
            }
        }
        hir::ResolvedMatchPattern::Record { fields, .. } => {
            include_owned_record_pattern_strings(fields, roots);
        }
        hir::ResolvedMatchPattern::Binding(binding) => include_owned_string(binding, roots),
        hir::ResolvedMatchPattern::Or(alternatives) => {
            for alternative in alternatives {
                include_owned_pattern_strings(alternative, roots);
            }
        }
        hir::ResolvedMatchPattern::Wildcard | hir::ResolvedMatchPattern::Literal(_) => {}
    }
}

/// `str_as_bytes(text)` written in place. It has no slice binding and so no
/// provenance entry: a view of an owned String is proved by its loan, and a
/// `str` parameter is borrowed for the whole call.
fn admits_written_text(
    function: &ResolvedFunction,
    expression: &crate::hir::ResolvedExpr,
    operation: &str,
    place: &crate::hir::Place,
    owned_string_roots: &BTreeSet<ValueId>,
) -> bool {
    operation == crate::byte_ops::STR_AS_BYTES_ID
        && expression.ty == ResolvedType::SliceU8
        && place.projections.is_empty()
        && (function
            .params
            .iter()
            .any(|parameter| parameter.ty == ResolvedType::Str && parameter.id == place.root)
            || function.loan_plan.loans.iter().any(|loan| {
                loan.site == expression.id
                    && loan.cause == crate::loan_plan::LoanCause::SliceView
                    && loan.origin.projections.is_empty()
                    && owned_string_roots.contains(&loan.origin.root)
            }))
}

fn admits_owned_string_byte_view(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    expression: &crate::hir::ResolvedExpr,
    operation: &str,
    place: &crate::hir::Place,
    owned_string_roots: &BTreeSet<ValueId>,
) -> bool {
    if operation != crate::byte_ops::STR_AS_BYTES_ID
        || expression.ty != ResolvedType::SliceU8
        || expression.ownership != OwnershipMode::Borrow
        || !place.projections.is_empty()
    {
        return false;
    }
    let Some(loan) = function.loan_plan.loans.iter().find(|loan| {
        loan.site == expression.id
            && loan.cause == crate::loan_plan::LoanCause::SliceView
            && loan.origin.projections.is_empty()
            && owned_string_roots.contains(&loan.origin.root)
    }) else {
        return false;
    };
    program
        .declarations
        .byte_slice_provenances()
        .any(|(_, provenance)| {
            let common = provenance.producer.as_ref() == Some(&expression.id)
                && provenance.projections.is_empty()
                && provenance.offset == crate::hir::ByteSliceExtent::Constant(0)
                && provenance.root_length == crate::hir::ByteSliceExtent::ValueLength
                && provenance.length == crate::hir::ByteSliceExtent::ValueLength;
            common
                && match provenance.root_kind {
                    crate::hir::ByteSliceRootKind::OwnedString => {
                        provenance.root == loan.origin.root
                            && provenance.root == place.root
                            && provenance.projected_type == ResolvedType::String
                    }
                    crate::hir::ByteSliceRootKind::BorrowedStr => {
                        provenance.root == place.root
                            && provenance.projected_type == ResolvedType::Str
                    }
                    crate::hir::ByteSliceRootKind::OwnedVectorField
                    | crate::hir::ByteSliceRootKind::OwnedVectorStringSlot
                    | crate::hir::ByteSliceRootKind::SourceExprStatic => false,
                    _ => false,
                }
        })
}

fn public_scalar(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::I64 | ResolvedType::Bool)
}
fn internal_type(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64 | ResolvedType::Bool | ResolvedType::Char | ResolvedType::String
    )
}

fn signature_type(
    program: &ResolvedProgram,
    ty: &ResolvedType,
    copy_variants: bool,
    toolkit: bool,
    general_guards: bool,
    literal_format: bool,
) -> bool {
    internal_type(ty)
        || general_guards && hir::is_scalar_resolved_type(ty)
        || toolkit
            && (hir::is_scalar_resolved_type(ty)
                || hir::is_admitted_owned_string_variant(&program.declarations, ty)
                || crate::variant_guards::copy_variant(&program.declarations, ty)
                || hir::is_admitted_copy_aggregate_variant_field(&program.declarations, ty)
                || copy_class(&program.declarations, ty)
                || crate::map_ops::is_collection(ty)
                || hir::owned_text_record::admitted(ty, &program.declarations))
        || toolkit && matches!(ty, ResolvedType::F64 | ResolvedType::Str)
        || (copy_variants || literal_format) && matches!(ty, ResolvedType::U8 | ResolvedType::Usize)
}

fn expression_type(
    program: &ResolvedProgram,
    ty: &ResolvedType,
    copy_variants: bool,
    toolkit: bool,
    general_guards: bool,
    literal_format: bool,
) -> bool {
    signature_type(
        program,
        ty,
        copy_variants,
        toolkit,
        general_guards,
        literal_format,
    ) || toolkit && hir::is_admitted_owned_string_variant(&program.declarations, ty)
        || copy_variants
            && (matches!(ty, ResolvedType::ArrayU8(_) | ResolvedType::SliceU8)
                || crate::variant_guards::copy_variant(&program.declarations, ty))
}

fn condition_allocates_string(condition: &hir::ResolvedExpr) -> bool {
    let mut pending = vec![condition];
    while let Some(expression) = pending.pop() {
        if expression.ty == ResolvedType::String
            && matches!(
                expression.kind,
                ResolvedExprKind::String(_)
                    | ResolvedExprKind::Call { .. }
                    | ResolvedExprKind::LiteralFormat { .. }
            )
        {
            return true;
        }
        hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}
