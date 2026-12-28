//! Closed selection and iterative work admission before recursive lowering.

use super::{error, Closure, Export, PreparedSelection};
use crate::build_refusal as words;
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

const TOOLKIT_HELP: &str = "`--profile text-toolkit-v1` takes scalars, `string`, `borrow str`, \
     maps, and records, classes and variants of these; keep the rest in functions that no \
     `--export` reaches, or build the whole program from `main` with `--target web` and neither \
     `--profile` nor `--export`";
const REPLACEMENT_HELP: &str = "assigning a new text to a `let mut` needs `--profile \
     text-toolkit-v1`, or `--target web` without `--profile` and `--export`; with this profile \
     bind each text to a name of its own";
const STRINGS_HELP: &str = "`--profile internal-strings-v1` takes only `i64`, `bool`, `char` and \
     `string`; `--profile text-toolkit-v1` takes more, and `--target web` without `--profile` \
     and `--export` builds the whole program from `main`";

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
            .ok_or_else(|| absent(program, id))?;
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
            return Err(error(format!(
                "function `{}` cannot be an export of a String profile",
                function.name
            ))
            .with_help(
                "an export has an `@id(\"..\")` of its own, at most 8 parameters, each an `i64` or \
                 a `bool`, and returns an `i64` or a `bool`; texts stay inside the module",
            )
            .placed(function.span));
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
    let closure = Closure::reach(program, exports.iter().map(|export| &export.id))?;
    let literal_format = crate::literal_format::functions_use(closure.functions(program));
    let declared = (program.functions.iter())
        .map(|function| &function.id)
        .collect::<BTreeSet<_>>();
    let mut nodes = 0usize;
    let mut literals = BTreeSet::new();
    let mut literal_bytes = 0usize;
    for function in closure.functions(program) {
        let owned_string_roots = owned_string_roots(function);
        let general_help = if toolkit { TOOLKIT_HELP } else { STRINGS_HELP };
        let refuse = |span, what: std::fmt::Arguments<'_>| {
            error(format!("function `{}` {what}", function.name))
                .with_help(general_help)
                .placed(span)
        };
        let outside = |expression: &hir::ResolvedExpr| {
            refuse(
                expression.span,
                format_args!(
                    "contains {}, which this String profile does not take",
                    words::form(program, expression)
                ),
            )
        };
        if !replacements && crate::string_ops::replacement::requires(function) {
            return Err(error(
                "whole String replacement requires the explicit string-replacement-v1 profile",
            )
            .with_help(REPLACEMENT_HELP)
            .placed(function.span));
        }
        if toolkit {
            if let Some(effect) = function.effects.iter().find(|effect| {
                *effect != crate::string_ops::FILE_READ_TEXT_EFFECT
                    && !text_output::is_effect(effect)
            }) {
                return Err(refuse(
                    function.span,
                    format_args!("uses `{effect}`, which this String profile does not take"),
                )
                .with_help(
                    "a text-toolkit-v1 export may use only `fs.read`, `process.stderr.write` and `process.stdout.write`",
                ));
            }
        }
        if let Some(effect) = function.effects.first().filter(|_| !toolkit) {
            return Err(refuse(
                function.span,
                format_args!("uses `{effect}`, which this String profile does not take"),
            )
            .with_help("an internal-strings-v1 export may use no effects; `--profile text-toolkit-v1` takes `fs.read`, `process.stderr.write` and `process.stdout.write`"));
        }
        if !(signature_type(
            program,
            &function.return_type,
            copy_variants,
            toolkit,
            general_guards,
            literal_format,
        ) || general_guards
            && crate::variant_guards::copy_variant(&program.declarations, &function.return_type))
        {
            return Err(refuse(
                function.span,
                format_args!(
                    "returns `{}`, which this String profile does not take",
                    words::type_text(program, &function.return_type)
                ),
            ));
        }
        if let Some(parameter) = function.params.iter().find(|parameter| {
            // By-value String source parameters are implicitly Own in
            // validated HIR; only the internal Copy scalars are Value.
            let ownership = if parameter.ty == ResolvedType::String
                || toolkit
                    && (crate::map_ops::is_collection(&parameter.ty)
                        || hir::is_admitted_owned_string_variant(
                            &program.declarations,
                            &parameter.ty,
                        )
                        || hir::owned_text_record::admitted(&parameter.ty, &program.declarations))
            {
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
                        || hir::owned_text_record::admitted(&parameter.ty, &program.declarations))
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
                    && crate::variant_guards::copy_variant(&program.declarations, &parameter.ty))
        }) {
            return Err(refuse(
                parameter.span,
                format_args!(
                    "has the parameter `{}`, which this String profile does not take",
                    words::parameter_text(
                        program,
                        &parameter.name,
                        parameter.ownership,
                        &parameter.ty
                    )
                ),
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
            if depth > 256 {
                return Err(refuse(
                    expression.span,
                    format_args!("nests expressions more than 256 deep"),
                )
                .with_help("name the inner parts with `let`"));
            }
            if !(lexical_bottom
                || expression_type(
                    program,
                    &expression.ty,
                    copy_variants,
                    toolkit,
                    general_guards,
                    literal_format,
                ))
            {
                return Err(refuse(
                    expression.span,
                    format_args!(
                        "uses a value of type `{}`, which this String profile does not take",
                        words::type_text(program, &expression.ty)
                    ),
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
                ResolvedExprKind::VecConstructor { .. } => return Err(outside(expression)),
                    ResolvedExprKind::BorrowedUtf8Literal(_) => {
                    return Err(outside(expression).with_help(
                        "bind the text as a `string` and borrow it: `let owned: string = \"..\";` and `string_as_str(owned)`",
                    ));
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
                ResolvedExprKind::Call { instance: Some(instance), .. } => {
                    if !toolkit || !closure.contains_instance(instance) {
                        return Err(outside(expression).with_help("a call of a generic function needs `--profile text-toolkit-v1`; otherwise write the function for one type"));
                    }
                }
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    type_arguments,
                    ..
                } if instance.is_none()
                    && type_arguments.is_empty()
                    && (declared.contains(callee)
                        || crate::string_ops::by_id(callee.as_str()).is_some_and(|op| op != crate::string_ops::StringOp::FromUtf8)
                        || toolkit && matches!(crate::str_ops::by_id(callee.as_str()), Some(crate::str_ops::StrOp::LenBytes | crate::str_ops::StrOp::CharAt))
                        || copy_variants && matches!(crate::byte_ops::by_id(callee.as_str()), Some(crate::byte_ops::ByteOp::Len | crate::byte_ops::ByteOp::Get))) => {}
                ResolvedExprKind::Block { statements, .. } => {
                    if !toolkit && statements.iter().any(|statement| matches!(statement,
                        ResolvedStatement::While { condition, .. } | ResolvedStatement::LexicalWhile { condition, .. } if condition_allocates_string(condition))) {
                        return Err(error("String condition temporaries require text-toolkit-v1")
                            .with_help("the condition of a `while` makes a new text each time: compute it into a `let mut` before and in the loop, or build with `--profile text-toolkit-v1`")
                            .placed(expression.span));
                    }
                    for statement in statements {
                        match statement {
                            ResolvedStatement::Unsafe { span, .. } => {
                                return Err(refuse(
                                    *span,
                                    format_args!(
                                        "has an `unsafe` block, which this String profile does not take"
                                    ),
                                ));
                            }
                            ResolvedStatement::Assign { field: Some(_), binding, span, .. } => {
                                return Err(refuse(
                                    *span,
                                    format_args!(
                                        "assigns one field of `{}`, which this String profile does not take",
                                        binding.name
                                    ),
                                )
                                .with_help("assign a whole new record instead"));
                            }
                            _ => {}
                        }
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
                    return Err(refuse(
                        expression.span,
                        format_args!(
                            "matches on a `{}`, which this String profile does not take",
                            words::type_text(program, &scrutinee.ty)
                        ),
                    )
                    .with_help(if toolkit {
                        "match on an `i64`, a `bool`, a `char`, or a variant or record of scalars and texts; `--target web` without `--profile` and `--export`, `semaprax run` and `--target native` take the other matches"
                    } else {
                        "match on an `i64`, a `bool` or a `char`, or build with `--profile text-toolkit-v1`; `--target web` without `--profile` and `--export` takes every `match`"
                    }))
                }
                _ => return Err(outside(expression)),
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

/// `id` names no function of concrete types.
fn absent(program: &ResolvedProgram, id: &str) -> Diagnostic {
    let template = program
        .function_templates
        .iter()
        .any(|template| template.id.as_str() == id);
    if template {
        error(format!(
            "`{id}` is a generic function, which cannot be an export"
        ))
        .with_help("export a function of concrete types that calls it")
    } else {
        error(format!("no function has the identity `{id}`"))
            .with_help("`--export` takes the text in `@id(\"..\")` before the function")
    }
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
