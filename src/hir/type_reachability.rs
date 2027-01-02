//! Exact nominal-type closure for an already selected HIR function inventory.
//!
//! This is structural retention, not public-ABI admission.  It deliberately
//! walks contracts and every nested expression/pattern type so target and
//! cleanup consumers never receive a declaration set inferred from signatures
//! alone.

use std::collections::{BTreeSet, VecDeque};

use super::*;

#[cfg(test)]
mod classifier_tests;
mod inventory;
mod nested_generic_function;
#[cfg(test)]
pub(crate) mod owned_oracle;

pub(crate) use inventory::BorrowedTypeInventory;

pub(crate) fn reachable_authored_types(
    functions: &[LinkedScalarFunction],
    instances: &[ResolvedFunctionInstance],
    interfaces: &[ResolvedInterface],
    available: &BorrowedTypeInventory<'_>,
) -> Result<Vec<ResolvedTypeDeclaration>, Diagnostic> {
    reachable_authored_types_with_roots(functions, instances, interfaces, available, &[])
}

pub(crate) fn reachable_authored_types_with_roots(
    functions: &[LinkedScalarFunction],
    instances: &[ResolvedFunctionInstance],
    interfaces: &[ResolvedInterface],
    available: &BorrowedTypeInventory<'_>,
    roots: &[DeclarationId],
) -> Result<Vec<ResolvedTypeDeclaration>, Diagnostic> {
    reachable_types(
        functions,
        instances,
        interfaces,
        available,
        roots,
        std::iter::empty::<&ResolvedInterface>(),
    )
}

/// Scalar Project roots may retain a checked selected-native owner internally.
/// The supporting interfaces authorize that resource but do not seed extra
/// types into the exact function-reachable inventory. Owned-data and Wasm
/// callers continue using the record/variant-only wrappers above. The owner
/// interfaces are borrowed in caller flattening order and never copied.
pub(crate) fn reachable_scalar_authored_types<'a>(
    functions: &[LinkedScalarFunction],
    instances: &[ResolvedFunctionInstance],
    available: &BorrowedTypeInventory<'_>,
    owner_interfaces: impl Iterator<Item = &'a ResolvedInterface> + Clone,
) -> Result<Vec<ResolvedTypeDeclaration>, Diagnostic> {
    reachable_types(functions, instances, &[], available, &[], owner_interfaces)
}

fn reachable_types<'a>(
    functions: &[LinkedScalarFunction],
    instances: &[ResolvedFunctionInstance],
    interfaces: &[ResolvedInterface],
    available: &BorrowedTypeInventory<'_>,
    roots: &[DeclarationId],
    owner_interfaces: impl Iterator<Item = &'a ResolvedInterface> + Clone,
) -> Result<Vec<ResolvedTypeDeclaration>, Diagnostic> {
    // An absent owner inventory falls back to the seeding interfaces for RI-06
    // admission, exactly as the former empty owned vector did.
    let owner_interfaces_empty = owner_interfaces.clone().next().is_none();
    let mut selected = roots.iter().cloned().collect::<BTreeSet<_>>();
    for linked in functions {
        collect_function(&linked.function, &mut selected);
    }
    for instance in instances {
        collect_function(&instance.function, &mut selected);
    }
    for interface in interfaces {
        for import in &interface.imports {
            for parameter in &import.parameters {
                collect_type(&parameter.ty, &mut selected);
            }
        }
    }

    let mut pending = selected.iter().cloned().collect::<VecDeque<_>>();
    while let Some(id) = pending.pop_front() {
        if crate::prelude::is_compiler_owned_id(id.as_str()) {
            continue;
        }
        let declaration = available.get(&id).ok_or_else(|| {
            Diagnostic::io(
                "SPX-G173",
                format!("owned-data closure references unknown type `{id}`"),
            )
        })?;
        // Borrowed field slices replace the former per-declaration pointer
        // vector; record fields, then each case's fields, in declared order.
        let (record_fields, cases): (
            &[ResolvedFieldDeclaration],
            &[ResolvedVariantCaseDeclaration],
        ) = match &declaration.kind {
            ResolvedTypeDeclarationKind::Record { fields } => (fields.as_slice(), &[]),
            ResolvedTypeDeclarationKind::Variant { cases } => (&[], cases.as_slice()),
            ResolvedTypeDeclarationKind::Resource { .. }
                if workspace_link::native_owner::admitted_resource_in(
                    declaration,
                    owner_interfaces.clone(),
                ) || if owner_interfaces_empty {
                    workspace_link::native_owner::admitted_ri06_regex_resource_in(
                        declaration,
                        interfaces.iter(),
                    )
                } else {
                    workspace_link::native_owner::admitted_ri06_regex_resource_in(
                        declaration,
                        owner_interfaces.clone(),
                    )
                } =>
            {
                (&[], &[])
            }
            ResolvedTypeDeclarationKind::Class { .. }
            | ResolvedTypeDeclarationKind::Resource { .. } => {
                return Err(Diagnostic::io(
                    "SPX-G172",
                    format!(
                        "owned-data closure type `{id}` is outside the shared record/variant target profile"
                    ),
                ));
            }
        };
        for field in record_fields
            .iter()
            .chain(cases.iter().flat_map(|case| &case.fields))
        {
            visit_field_type_ids(&field.ty, |id| {
                if selected.insert(id.clone()) {
                    pending.push_back(id);
                }
            });
        }
    }

    selected
        .into_iter()
        .filter(|id| !crate::prelude::is_compiler_owned_id(id.as_str()))
        // The owned publication boundary: each selected declaration is
        // cloned here exactly once from the borrowed inventory.
        .map(|id| {
            available.get(&id).cloned().ok_or_else(|| {
                Diagnostic::io(
                    "SPX-G173",
                    format!("owned-data type closure lost declaration `{id}`"),
                )
            })
        })
        .collect()
}

/// Every authored nominal type declaration one resolved function mentions in
/// its signature, contracts, or body.
///
/// A linker profile that retains no authored type declaration must refuse such
/// a function by name rather than link it against a declaration set that no
/// longer contains the type. Compiler-owned prelude identities are excluded:
/// those carry their own retention.
pub(crate) fn authored_nominal_declarations(
    function: &ResolvedFunction,
) -> BTreeSet<DeclarationId> {
    let mut declarations = nominal_declarations(function);
    declarations.retain(|id| !crate::prelude::is_compiler_owned_id(id.as_str()));
    declarations
}

/// Every nominal type a function names, with those of the compiler.
pub(crate) fn nominal_declarations(function: &ResolvedFunction) -> BTreeSet<DeclarationId> {
    let mut declarations = BTreeSet::new();
    collect_function(function, &mut declarations);
    declarations
}

/// The same for a generic function.
pub(crate) fn template_nominal_declarations(
    template: &ResolvedFunctionTemplate,
) -> BTreeSet<DeclarationId> {
    let mut declarations = BTreeSet::new();
    for parameter in &template.params {
        collect_type(&parameter.ty, &mut declarations);
    }
    collect_type(&template.return_type, &mut declarations);
    let contracts = template.requires.iter().chain(&template.ensures);
    for expression in contracts.chain(std::iter::once(&template.body)) {
        collect_expression(expression, &mut declarations);
    }
    declarations
}

/// Every authored nominal type that the members of one declaration name.
pub(crate) fn member_nominal_declarations(
    declaration: &ResolvedTypeDeclaration,
) -> BTreeSet<DeclarationId> {
    let mut declarations = all_member_nominal_declarations(declaration);
    declarations.retain(|id| !crate::prelude::is_compiler_owned_id(id.as_str()));
    declarations
}

/// The same with the types of the compiler.
pub(crate) fn all_member_nominal_declarations(
    declaration: &ResolvedTypeDeclaration,
) -> BTreeSet<DeclarationId> {
    let mut declarations = BTreeSet::new();
    match &declaration.kind {
        ResolvedTypeDeclarationKind::Record { fields }
        | ResolvedTypeDeclarationKind::Class { fields, .. } => {
            for field in fields {
                collect_type(&field.ty, &mut declarations);
            }
        }
        ResolvedTypeDeclarationKind::Variant { cases } => {
            for field in cases.iter().flat_map(|case| &case.fields) {
                collect_type(&field.ty, &mut declarations);
            }
        }
        ResolvedTypeDeclarationKind::Resource { .. } => {}
    }
    declarations
}

fn collect_function(function: &ResolvedFunction, declarations: &mut BTreeSet<DeclarationId>) {
    for parameter in &function.params {
        collect_type(&parameter.ty, declarations);
    }
    collect_type(&function.return_type, declarations);
    for expression in function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
    {
        collect_expression(expression, declarations);
    }
}

fn collect_expression(expression: &ResolvedExpr, declarations: &mut BTreeSet<DeclarationId>) {
    collect_type(&expression.ty, declarations);
    match &expression.kind {
        ResolvedExprKind::Closure { body, captures, .. } => {
            collect_expression(body, declarations);
            for capture in captures {
                collect_expression(&capture.value, declarations);
            }
        }
        ResolvedExprKind::FunctionReference { .. } => {}
        ResolvedExprKind::Invoke { callable, args } => {
            collect_expression(callable, declarations);
            for arg in args {
                collect_expression(arg, declarations);
            }
        }
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            collect_expression(source, declarations);
            collect_expression(start, declarations);
            collect_expression(end, declarations);
        }
        ResolvedExprKind::Call {
            type_arguments,
            args,
            ..
        } => {
            for ty in type_arguments {
                collect_type(ty, declarations);
            }
            for argument in args {
                collect_expression(argument, declarations);
            }
        }
        ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. } => {
            for argument in args {
                collect_expression(argument, declarations);
            }
        }
        ResolvedExprKind::RowLoan { loan, args } => {
            collect_type(&loan.element, declarations);
            for argument in args {
                collect_expression(argument, declarations);
            }
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            for argument in &call.args {
                collect_expression(argument, declarations);
            }
        }
        ResolvedExprKind::HostCommandCall(call) => {
            for argument in &call.args {
                collect_expression(argument, declarations);
            }
        }
        ResolvedExprKind::LexicalExit { value, .. } => {
            if let Some(value) = value {
                collect_expression(value, declarations);
            }
        }
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => {
            collect_expression(value, declarations);
        }
        ResolvedExprKind::Binary { left, right, .. } => {
            collect_expression(left, declarations);
            collect_expression(right, declarations);
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            for statement in statements {
                if let ResolvedStatement::Let { binding, .. }
                | ResolvedStatement::Assign { binding, .. } = statement
                {
                    collect_type(&binding.ty, declarations);
                }
                for index in 0..statement.child_count() {
                    if let Some(child) = statement.child(index) {
                        collect_expression(child, declarations);
                    }
                }
            }
            collect_expression(tail, declarations);
        }
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_expression(condition, declarations);
            collect_expression(then_branch, declarations);
            collect_expression(else_branch, declarations);
        }
        ResolvedExprKind::ConstructRecord { record, fields }
        | ResolvedExprKind::UpdateRecord { record, fields, .. } => {
            declarations.insert(record.clone());
            for field in fields {
                collect_expression(&field.value, declarations);
            }
            if let ResolvedExprKind::UpdateRecord { base, .. } = &expression.kind {
                collect_expression(base, declarations);
            }
        }
        ResolvedExprKind::ConstructVariant {
            variant, fields, ..
        } => {
            declarations.insert(variant.clone());
            for field in fields {
                collect_expression(&field.value, declarations);
            }
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_expression(scrutinee, declarations);
            for arm in arms {
                collect_pattern(&arm.pattern, declarations);
                if let Some(guard) = &arm.guard {
                    collect_expression(guard, declarations);
                }
                collect_expression(&arm.value, declarations);
            }
        }
        ResolvedExprKind::Try {
            operand,
            result,
            residual_type,
            ..
        } => {
            declarations.insert(result.clone());
            collect_type(residual_type, declarations);
            collect_expression(operand, declarations);
        }
        ResolvedExprKind::TryOption {
            operand,
            option,
            residual_type,
            ..
        } => {
            declarations.insert(option.clone());
            collect_type(residual_type, declarations);
            collect_expression(operand, declarations);
        }
        ResolvedExprKind::Project { base, .. } => collect_expression(base, declarations),
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. } => {}
    }
}

fn collect_pattern(pattern: &ResolvedMatchPattern, declarations: &mut BTreeSet<DeclarationId>) {
    match pattern {
        ResolvedMatchPattern::Variant {
            variant, fields, ..
        } => {
            declarations.insert(variant.clone());
            for field in fields {
                collect_type(&field.binding.ty, declarations);
            }
        }
        ResolvedMatchPattern::Record {
            record,
            instance,
            fields,
        } => {
            declarations.insert(record.clone());
            collect_type(instance, declarations);
            collect_record_pattern(fields, declarations);
        }
        ResolvedMatchPattern::Binding(binding) => collect_type(&binding.ty, declarations),
        ResolvedMatchPattern::Or(items) => {
            for item in items {
                collect_pattern(item, declarations);
            }
        }
        ResolvedMatchPattern::Wildcard | ResolvedMatchPattern::Literal(_) => {}
    }
}

fn collect_record_pattern(
    fields: &[ResolvedRecordMatchPatternField],
    declarations: &mut BTreeSet<DeclarationId>,
) {
    for field in fields {
        match &field.pattern {
            ResolvedRecordMatchFieldPattern::Binding(binding) => {
                collect_type(&binding.ty, declarations);
            }
            ResolvedRecordMatchFieldPattern::Record {
                record,
                instance,
                fields,
            } => {
                declarations.insert(record.clone());
                collect_type(instance, declarations);
                collect_record_pattern(fields, declarations);
            }
            ResolvedRecordMatchFieldPattern::Wildcard => {}
        }
    }
}

fn collect_type(ty: &ResolvedType, declarations: &mut BTreeSet<DeclarationId>) {
    if let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    {
        declarations.insert(declaration.clone());
        for argument in arguments {
            collect_type(argument, declarations);
        }
    }
}

/// Visit dependencies in identity order so competing missing-type diagnostics
/// remain deterministic. Only a nominal type with arguments can need sorting.
fn visit_field_type_ids(ty: &ResolvedType, mut visit: impl FnMut(DeclarationId)) {
    if let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    {
        if arguments.is_empty() {
            visit(declaration.clone());
        } else {
            let mut ids = BTreeSet::new();
            collect_type(ty, &mut ids);
            ids.into_iter().for_each(visit);
        }
    }
}

const MAX_NESTED_OWNED_RECORD_DEPTH: usize = 64;
const MAX_NESTED_OWNED_BYTE_LEAVES: usize = 256;
const MAX_NESTED_OWNED_RECORD_FIELDS: usize = 4_096;

struct NestedOwnedRecordFacts {
    /// Admission needs the count, not ownership paths. Cleanup derives its
    /// complete stable paths independently.
    byte_leaves: usize,
    visited_fields: usize,
}

enum NestedOwnedRecordAdmission {
    Admitted(NestedOwnedRecordFacts),
    NoOwnedBytes,
    OutsideProfile,
    Recursive,
    LimitExceeded,
}

pub(super) fn nested_record_copy_scalar_is_admitted(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::Char
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::F32
            | ResolvedType::F64
            | ResolvedType::Bool
    )
}

/// Exact concrete authored-generic extension of Owned Byte Variant Algebra v1.
///
/// The declaration identity must be explicit, every argument and substituted
/// payload must be a direct `Bytes` or admitted Copy scalar. The initial
/// profile admits exactly one authored case carrying owned bytes. The additive
/// two-branch profile admits only the structural `Either<Bytes, Bytes>` shape:
/// exactly two parameters, two direct `Bytes` arguments, and two cases that
/// both carry owned bytes. Compiler-prelude identities use their separate exact
/// admission predicate; this authored predicate deliberately excludes them,
/// broader multi-case generic sums, nested carriers, resources, and
/// nonconcrete arguments.
pub(crate) fn is_admitted_concrete_owned_byte_variant(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    let Some(item) = declarations.declaration(declaration) else {
        return false;
    };
    if item.kind != DeclarationKind::Variant || item.identity_origin != IdentityOrigin::Explicit {
        return false;
    }
    let Some(parameters) = declarations.type_parameters(declaration) else {
        return false;
    };
    if arguments.len() != parameters.len()
        || arguments.iter().any(|argument| {
            *argument != ResolvedType::Bytes && !nested_record_copy_scalar_is_admitted(argument)
        })
    {
        return false;
    }
    let Some(cases) = declarations.variant_cases(declaration) else {
        return false;
    };
    let mut owned_cases = 0usize;
    for case in cases {
        let Some(fields) = declarations.case_fields(&case.id) else {
            return false;
        };
        let mut case_owns_bytes = false;
        for field in fields {
            let Ok(field) = super::monomorphize::substitute_type(&field.ty, declaration, arguments)
            else {
                return false;
            };
            if field == ResolvedType::Bytes {
                case_owns_bytes = true;
            } else if !nested_record_copy_scalar_is_admitted(&field) {
                return false;
            }
        }
        owned_cases += usize::from(case_owns_bytes);
    }
    owned_cases == 1
        || (owned_cases == 2
            && parameters.len() == 2
            && arguments.as_slice() == [ResolvedType::Bytes, ResolvedType::Bytes]
            && cases.len() == 2)
}

/// Field-level admission test for the owned-string variant profile: a
/// direct `ResolvedType::String`, a direct Copy scalar, or a drop-free Copy
/// Aggregate Variant Payload v1 sibling record. This is the resolved-level
/// ("ResolvedType") half of what issue #261 calls out as five independent
/// classifiers of admitted variant payload profiles: this predicate is the
/// one owning definition for sites 3 and 4 (both operating on `ResolvedType`,
/// after HIR resolution) --
///
/// 3. `is_admitted_owned_string_variant` just below, in this file
///    (`SPX-O117`, via `resolver_admits_owned_variant`), and
/// 4. the owned-string variant profile gate in `hir/validation.rs`
///    (`SPX-H006`).
///
/// The source-level ("Type") twin used before resolution is
/// `source_verify::type_table::TypeTable::is_admitted_owned_string_variant_field`,
/// consulted by sites 1 (`check_byte_data_declarations`, `SPX-T268`) and 2
/// (`is_flat_owned_string_variant`, `SPX-O002`/`SPX-O104`). Site 5
/// (`interpreter.rs::value_has_type`, `SPX-F105`) checks a runtime `Value`
/// rather than a field type, but consults the same
/// `is_admitted_copy_aggregate_variant_field` this predicate also calls. A
/// source `Type` and its resolved `ResolvedType` are genuinely different
/// representations, so this predicate cannot itself be the one definition
/// all five sites share; keeping exactly one owning predicate per
/// abstraction level is the strongest sharing the split admits.
pub(super) fn is_admitted_owned_string_variant_field(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    *ty == ResolvedType::String
        || nested_record_copy_scalar_is_admitted(ty)
        || (is_admitted_copy_aggregate_variant_field(declarations, ty)
            && !crate::recursive_variants::is_recursive(declarations, ty))
}

/// The direct, monomorphic owned-string variant profile. A string leaf is a
/// separate owned runtime carrier: it is never a Copy payload and never shares
/// the owned-Bytes or generic-variant profiles.
pub(crate) fn is_admitted_owned_string_variant(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    if super::ResolvedImportResultKind::is_owned_container_type(ty, declarations) {
        return true;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if super::collection_outcome::prelude_string_instance(declaration, arguments) {
        return true;
    }
    if !arguments.is_empty()
        || matches!(
            declaration.as_str(),
            crate::prelude::OPTION_ID | crate::prelude::RESULT_ID
        )
    {
        return false;
    }
    let Some(item) = declarations.declaration(declaration) else {
        return false;
    };
    if item.kind != DeclarationKind::Variant
        || declarations
            .type_parameters(declaration)
            .is_none_or(|parameters| !parameters.is_empty())
    {
        return false;
    }
    declarations
        .variant_cases(declaration)
        .is_some_and(|cases| {
            cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| field.ty == ResolvedType::String)
                && cases
                    .iter()
                    .flat_map(|case| &case.fields)
                    .all(|field| is_admitted_owned_string_variant_field(declarations, &field.ty))
        })
}

/// Copy Aggregate Variant Payload v1: the HIR twin of the source-level
/// `TypeTable::is_admitted_copy_aggregate_variant_field` check. A variant
/// case field may name a direct, monomorphic `record` declaration whose
/// resolved `TypeFacts` prove it Copy, sized, resource-free and in need of no
/// drop at all -- so the containing variant stays a plain Copy tagged union
/// with no cleanup-plan leaf. This never admits a `class`, a generic
/// instance, or any record that reaches an owned `Bytes`/`string` leaf.
pub(crate) fn is_admitted_copy_aggregate_variant_field(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    if nested_record_copy_scalar_is_admitted(ty) {
        return true;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if !arguments.is_empty() {
        return false;
    }
    match declarations.declaration(declaration).map(|item| item.kind) {
        Some(DeclarationKind::Record) => {}
        Some(DeclarationKind::Variant) => {
            return crate::recursive_variants::is_node(declarations, ty)
        }
        _ => return false,
    }
    declarations.type_flags(ty).is_some_and(|facts| {
        facts.copy && facts.sized && !facts.contains_resource && !facts.needs_drop
    })
}

/// Re-derive the nested record profile only from the declaration index. This
/// deliberately does not reuse source admission or cached `TypeFacts`.
fn classify_nested_owned_byte_record(
    declarations: &DeclarationIndex,
    root: &ResolvedType,
) -> NestedOwnedRecordAdmission {
    // These root branches need neither an owned clone nor a traversal cursor.
    // Preserve the exact profile result; nominal roots retain the complete walk.
    match root {
        ResolvedType::Bytes => NestedOwnedRecordAdmission::Admitted(NestedOwnedRecordFacts {
            byte_leaves: 1,
            visited_fields: 0,
        }),
        ResolvedType::I64
        | ResolvedType::I32
        | ResolvedType::Char
        | ResolvedType::U8
        | ResolvedType::Usize
        | ResolvedType::F32
        | ResolvedType::F64
        | ResolvedType::Bool => NestedOwnedRecordAdmission::NoOwnedBytes,
        ResolvedType::U32
        | ResolvedType::Never
        | ResolvedType::Unit
        | ResolvedType::ArrayU8(_)
        | ResolvedType::String
        | ResolvedType::Str
        | ResolvedType::SliceU8
        | ResolvedType::StringMap
        | ResolvedType::TypeParameter { .. }
        | ResolvedType::OnceFunction
        | ResolvedType::OnceFunctionI64
        | ResolvedType::OnceFunctionI64Pair
        | ResolvedType::MutFunctionI64
        | ResolvedType::Function { .. } => NestedOwnedRecordAdmission::OutsideProfile,
        ResolvedType::Nominal {
            declaration,
            arguments,
        } => classify_nested_owned_byte_record_head(declarations, declaration, arguments),
    }
}

fn classify_nested_owned_byte_record_head<'a>(
    declarations: &'a DeclarationIndex,
    declaration: &'a DeclarationId,
    arguments: &'a [ResolvedType],
) -> NestedOwnedRecordAdmission {
    use std::borrow::Cow;

    #[derive(PartialEq)]
    struct Head<'a> {
        declaration: Cow<'a, DeclarationId>,
        arguments: Cow<'a, [ResolvedType]>,
    }

    enum Frame<'a> {
        Type(ResolvedType, usize),
        Nominal(Head<'a>, usize),
        Fields(&'a [ResolvedFieldDeclaration], usize, usize),
        LeaveRecord,
    }

    let mut frames = vec![Frame::Nominal(
        Head {
            declaration: Cow::Borrowed(declaration),
            arguments: Cow::Borrowed(arguments),
        },
        1,
    )];
    let mut active = Vec::new();
    let mut byte_leaves = 0usize;
    let mut visited_fields = 0usize;
    let mut saw_generic_instance = false;

    while let Some(frame) = frames.pop() {
        match frame {
            Frame::Type(
                ResolvedType::OnceFunction
                | ResolvedType::OnceFunctionI64
                | ResolvedType::OnceFunctionI64Pair
                | ResolvedType::MutFunctionI64
                | ResolvedType::Function { .. },
                _,
            ) => return NestedOwnedRecordAdmission::OutsideProfile,
            Frame::Type(ResolvedType::Bytes, _) => {
                byte_leaves += 1;
                if byte_leaves > MAX_NESTED_OWNED_BYTE_LEAVES {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
            }
            Frame::Type(ref ty, _)
                if nested_record_copy_scalar_is_admitted(ty)
                    || crate::hir::generic_result::copy_field(declarations, ty) => {}
            Frame::Type(
                ResolvedType::Nominal {
                    declaration,
                    arguments,
                },
                depth,
            ) => {
                frames.push(Frame::Nominal(
                    Head {
                        declaration: Cow::Owned(declaration),
                        arguments: Cow::Owned(arguments),
                    },
                    depth,
                ));
            }
            Frame::Nominal(head, depth) => {
                let declaration = head.declaration.as_ref();
                let arguments = head.arguments.as_ref();
                if depth > MAX_NESTED_OWNED_RECORD_DEPTH {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
                saw_generic_instance |= !arguments.is_empty();
                if declarations
                    .type_parameters(declaration)
                    .is_none_or(|parameters| parameters.len() != arguments.len())
                    || arguments.iter().any(|argument| {
                        *argument != ResolvedType::Bytes
                            && !nested_record_copy_scalar_is_admitted(argument)
                            && !matches!(argument, ResolvedType::Nominal { .. })
                    })
                    || declarations
                        .declaration(declaration)
                        .is_none_or(|item| item.kind != DeclarationKind::Record)
                {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                }
                let Some(fields) = declarations.record_fields(declaration) else {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                };
                // Complete structural nominal equality includes every argument tree.
                // Retain the environment once until its LeaveRecord continuation.
                if active.contains(&head) {
                    return NestedOwnedRecordAdmission::Recursive;
                }
                active.push(head);
                frames.push(Frame::LeaveRecord);
                frames.push(Frame::Fields(fields, 0, depth));
            }
            Frame::Type(
                ResolvedType::Never
                | ResolvedType::U32
                | ResolvedType::Unit
                | ResolvedType::ArrayU8(_)
                | ResolvedType::String
                | ResolvedType::Str
                | ResolvedType::SliceU8
                | ResolvedType::StringMap
                | ResolvedType::TypeParameter { .. },
                _,
            ) => return NestedOwnedRecordAdmission::OutsideProfile,
            Frame::Type(
                ResolvedType::I64
                | ResolvedType::I32
                | ResolvedType::Char
                | ResolvedType::U8
                | ResolvedType::Usize
                | ResolvedType::F32
                | ResolvedType::F64
                | ResolvedType::Bool,
                _,
            ) => unreachable!("admitted scalar handled above"),
            Frame::Fields(fields, index, depth) => {
                let Some(field) = fields.get(index) else {
                    continue;
                };
                visited_fields += 1;
                if visited_fields > MAX_NESTED_OWNED_RECORD_FIELDS {
                    return NestedOwnedRecordAdmission::LimitExceeded;
                }
                let head = active
                    .last()
                    .expect("field continuation has an active record");
                let Ok(field_ty) = substitute_type(
                    &field.ty,
                    head.declaration.as_ref(),
                    head.arguments.as_ref(),
                ) else {
                    return NestedOwnedRecordAdmission::OutsideProfile;
                };
                frames.push(Frame::Fields(fields, index + 1, depth));
                frames.push(Frame::Type(field_ty, depth + 1));
            }
            Frame::LeaveRecord => {
                active.pop();
            }
        }
    }

    if byte_leaves == 0 && saw_generic_instance {
        NestedOwnedRecordAdmission::OutsideProfile
    } else if byte_leaves == 0 {
        NestedOwnedRecordAdmission::NoOwnedBytes
    } else {
        NestedOwnedRecordAdmission::Admitted(NestedOwnedRecordFacts {
            byte_leaves,
            visited_fields,
        })
    }
}

pub(crate) fn is_admitted_nested_owned_byte_record(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    match classify_nested_owned_byte_record(declarations, ty) {
        NestedOwnedRecordAdmission::Admitted(facts) => {
            facts.byte_leaves != 0 && facts.visited_fields <= MAX_NESTED_OWNED_RECORD_FIELDS
        }
        NestedOwnedRecordAdmission::NoOwnedBytes
        | NestedOwnedRecordAdmission::OutsideProfile
        | NestedOwnedRecordAdmission::Recursive
        | NestedOwnedRecordAdmission::LimitExceeded => false,
    }
}

/// Repairs allow only records with no type arguments anywhere in the
/// carrier, including untouched siblings. The first walk bounds the tree.
pub(crate) fn is_repairable_byte_record(
    declarations: &DeclarationIndex,
    root: &ResolvedType,
) -> bool {
    if matches!(root, ResolvedType::Nominal { arguments, .. } if arguments.is_empty())
        && is_flat_owned_byte_record(declarations, root)
    {
        return true;
    }
    if !matches!(root, ResolvedType::Nominal { .. })
        || !is_admitted_nested_owned_byte_record(declarations, root)
    {
        return false;
    }
    let mut pending = vec![root];
    while let Some(ty) = pending.pop() {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            continue;
        };
        if !arguments.is_empty() {
            return false;
        }
        let Some(fields) = declarations.record_fields(declaration) else {
            return false;
        };
        pending.extend(fields.iter().map(|field| &field.ty));
    }
    true
}

/// Only an update may repair a concrete generic instance. Its fields must
/// resolve directly to byte owners or Copy scalars. A monomorphic root still
/// checks every nested record, including otherwise untouched siblings.
pub(crate) fn is_repairable_update(declarations: &DeclarationIndex, root: &ResolvedType) -> bool {
    if matches!(root, ResolvedType::Nominal { arguments, .. } if !arguments.is_empty()) {
        is_flat_owned_byte_record(declarations, root)
    } else {
        is_repairable_byte_record(declarations, root)
    }
}

pub(crate) fn is_flat_owned_byte_record(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if declarations
        .declaration(declaration)
        .is_none_or(|item| item.kind != DeclarationKind::Record)
    {
        return false;
    }
    let Some(parameters) = declarations.type_parameters(declaration) else {
        return false;
    };
    if arguments.len() != parameters.len() {
        return false;
    }
    if !arguments.is_empty()
        && arguments.iter().any(|argument| {
            *argument != ResolvedType::Bytes && !nested_record_copy_scalar_is_admitted(argument)
        })
    {
        return false;
    }
    let Some(fields) = declarations.record_fields(declaration) else {
        return false;
    };
    let mut saw_bytes = false;
    let mut all_admitted = true;
    for field in fields {
        let Ok(ty) = substitute_type(&field.ty, declaration, arguments) else {
            return false;
        };
        saw_bytes |= ty == ResolvedType::Bytes;
        // Still substitute later fields after a non-admitted field, matching
        // the old collect-until-error order.
        all_admitted &= ty == ResolvedType::Bytes || nested_record_copy_scalar_is_admitted(&ty);
    }
    saw_bytes && all_admitted
}

pub(super) fn is_flat_owned_byte_record_template(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
    function_owner: &DeclarationId,
    parameter_count: usize,
) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if declarations
        .declaration(declaration)
        .is_none_or(|item| item.kind != DeclarationKind::Record)
        || declarations
            .type_parameters(declaration)
            .is_none_or(|parameters| parameters.len() != arguments.len())
        || arguments.iter().any(|argument| {
            *argument != ResolvedType::Bytes
                && !nested_record_copy_scalar_is_admitted(argument)
                && !matches!(argument, ResolvedType::TypeParameter { owner, index }
                    if owner == function_owner
                        && usize::try_from(*index).is_ok_and(|index| index < parameter_count))
        })
    {
        return false;
    }
    declarations
        .record_fields(declaration)
        .and_then(|fields| {
            fields
                .iter()
                .map(|field| substitute_type(&field.ty, declaration, arguments).ok())
                .collect::<Option<Vec<_>>>()
        })
        .is_some_and(|fields| {
            fields.contains(&ResolvedType::Bytes)
                && fields.iter().all(|field| {
                    *field == ResolvedType::Bytes
                        || nested_record_copy_scalar_is_admitted(field)
                        || matches!(field, ResolvedType::TypeParameter { owner, index }
                            if owner == function_owner
                                && usize::try_from(*index)
                                    .is_ok_and(|index| index < parameter_count))
                })
        })
}

pub(super) fn is_nested_owned_byte_record_template(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
    function_owner: &DeclarationId,
    parameter_count: usize,
) -> bool {
    nested_generic_function::is_admitted(declarations, ty, function_owner, parameter_count)
}

pub(super) fn record_args_ok(
    declarations: &DeclarationIndex,
    declaration: &DeclarationId,
    arguments: &[ResolvedType],
) -> bool {
    arguments
        .iter()
        .all(|argument| matches!(argument, ResolvedType::I64 | ResolvedType::Bool))
        || matches!(
            classify_nested_owned_byte_record_head(declarations, declaration, arguments),
            NestedOwnedRecordAdmission::Admitted(facts)
                if facts.byte_leaves != 0 && facts.visited_fields <= MAX_NESTED_OWNED_RECORD_FIELDS
        )
}

pub(super) fn is_nested_nonflat_owned_byte_record(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
) -> bool {
    is_admitted_nested_owned_byte_record(declarations, ty)
        && !is_flat_owned_byte_record(declarations, ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_generic_owned_record_classifier_rejects_classes() {
        let source = crate::parse(
            r#"module generic.classifier;
@id("generic.classifier.box") class Box<T, U> {
  @id("generic.classifier.box.payload") payload: T,
  @id("generic.classifier.box.marker") marker: U,
}
@id("generic.classifier.main") fn main() -> i64 { 0 }
"#,
            std::path::Path::new("generic-classifier.spx"),
        )
        .unwrap();
        let program = crate::hir::resolve(&source).unwrap();
        let instance = ResolvedType::Nominal {
            declaration: DeclarationId::new("generic.classifier.box"),
            arguments: vec![ResolvedType::Bytes, ResolvedType::U8],
        };
        assert!(!is_flat_owned_byte_record(&program.declarations, &instance));
    }

    #[test]
    fn nested_generic_owned_record_classifier_rederives_instances_and_depth_bound() {
        let source = crate::parse(
            r#"module generic.nested_classifier;
@id("generic.nested.box") record Box<T> {
  @id("generic.nested.box.value") value: T,
}
@id("generic.nested.pair") record Pair<T, U> {
  @id("generic.nested.pair.left") left: T,
  @id("generic.nested.pair.right") right: U,
}
@id("generic.nested.main") fn main() -> i64 { 0 }
"#,
            std::path::Path::new("generic-nested-classifier.spx"),
        )
        .unwrap();
        let program = crate::hir::resolve(&source).unwrap();
        let box_id = DeclarationId::new("generic.nested.box");
        let pair_id = DeclarationId::new("generic.nested.pair");
        let boxed_pair = ResolvedType::Nominal {
            declaration: box_id.clone(),
            arguments: vec![ResolvedType::Nominal {
                declaration: pair_id.clone(),
                arguments: vec![ResolvedType::Bytes, ResolvedType::Bool],
            }],
        };
        assert!(matches!(
            classify_nested_owned_byte_record(&program.declarations, &boxed_pair),
            NestedOwnedRecordAdmission::Admitted(_)
        ));
        let pair_box = ResolvedType::Nominal {
            declaration: pair_id,
            arguments: vec![
                ResolvedType::Nominal {
                    declaration: box_id.clone(),
                    arguments: vec![ResolvedType::Bytes],
                },
                ResolvedType::I64,
            ],
        };
        assert!(matches!(
            classify_nested_owned_byte_record(&program.declarations, &pair_box),
            NestedOwnedRecordAdmission::Admitted(_)
        ));
        let scalar_box = ResolvedType::Nominal {
            declaration: box_id.clone(),
            arguments: vec![ResolvedType::I64],
        };
        assert!(matches!(
            classify_nested_owned_byte_record(&program.declarations, &scalar_box),
            NestedOwnedRecordAdmission::OutsideProfile
        ));

        let mut at_depth = ResolvedType::Bytes;
        for _ in 0..MAX_NESTED_OWNED_RECORD_DEPTH {
            at_depth = ResolvedType::Nominal {
                declaration: box_id.clone(),
                arguments: vec![at_depth],
            };
        }
        assert!(matches!(
            classify_nested_owned_byte_record(&program.declarations, &at_depth),
            NestedOwnedRecordAdmission::Admitted(_)
        ));
        let one_deeper = ResolvedType::Nominal {
            declaration: box_id,
            arguments: vec![at_depth],
        };
        assert!(matches!(
            classify_nested_owned_byte_record(&program.declarations, &one_deeper),
            NestedOwnedRecordAdmission::LimitExceeded
        ));
    }
}

#[cfg(test)]
mod leaf_saved;
#[cfg(test)]
mod leaf_tests;

#[cfg(test)]
mod nominal_saved;
#[cfg(test)]
mod nominal_tests;
