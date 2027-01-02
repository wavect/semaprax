//! Symbolic byte-slice provenance derivation.
//!
//! Resolves every byte-slice value back to its canonical authenticated
//! root before any consumer may trust a view.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;

use super::expr_nodes::{
    ResolvedExpr, ResolvedExprKind, ResolvedMatchPattern, ResolvedRecordMatchFieldPattern,
    ResolvedRecordMatchPatternField, ResolvedStatement,
};
use super::ids::ValueId;
use super::nodes::{
    ByteSliceExtent, ByteSliceProvenance, ByteSliceRangeStep, ByteSliceRootKind, OwnershipMode,
    ResolvedBinding, ResolvedFunction, ResolvedHostCommandCall, ResolvedHostCommandOperation,
    ResolvedMatchMode, ResolvedType,
};
use super::{hir_error, DeclarationIndex, Place, PlaceProjection};

mod inline_range;
mod vec_field;

const MAX_PATTERN_ORIGIN_FIELDS: usize = 64;

fn resolve_pattern_origin(
    mut place: Place,
    origins: &BTreeMap<ValueId, Place>,
) -> Result<Place, Diagnostic> {
    let mut seen = BTreeSet::new();
    while let Some(parent) = origins.get(&place.root) {
        if !seen.insert(place.root.clone()) {
            return Err(hir_error(
                "borrowed record-pattern provenance contains a cycle",
            ));
        }
        let field_count = parent
            .projections
            .len()
            .checked_add(place.projections.len())
            .ok_or_else(|| hir_error("borrowed record-pattern field path overflows"))?;
        if field_count > MAX_PATTERN_ORIGIN_FIELDS {
            return Err(hir_error(
                "borrowed record-pattern field path exceeds the 64-field limit",
            ));
        }
        let mut projections = Vec::with_capacity(field_count);
        projections.extend(parent.projections.iter().cloned());
        projections.extend(place.projections);
        place = Place {
            root: parent.root.clone(),
            projections,
        };
    }
    Ok(place)
}

fn register_pattern_binding_type(
    root_types: &mut BTreeMap<ValueId, ResolvedType>,
    binding: &ResolvedBinding,
) -> Result<(), Diagnostic> {
    if root_types
        .insert(binding.id.clone(), binding.ty.clone())
        .is_some()
    {
        return Err(hir_error(
            "resolved match pattern contains a duplicate binding identity",
        ));
    }
    Ok(())
}

fn inventory_record_pattern_bindings(
    pattern: &ResolvedMatchPattern,
    mode: ResolvedMatchMode,
    origin: Option<Place>,
    declarations: &DeclarationIndex,
    root_types: &mut BTreeMap<ValueId, ResolvedType>,
    borrowed_origins: &mut BTreeMap<ValueId, Place>,
) -> Result<(), Diagnostic> {
    enum Frame<'a> {
        Record {
            record: &'a super::DeclarationId,
            instance: &'a ResolvedType,
            fields: &'a [ResolvedRecordMatchPatternField],
            origin: Option<Place>,
        },
    }

    match pattern {
        ResolvedMatchPattern::Record {
            record,
            instance,
            fields,
        } => {
            let mut pending = vec![Frame::Record {
                record,
                instance,
                fields,
                origin,
            }];
            let mut visited_fields = 0usize;
            while let Some(Frame::Record {
                record,
                instance,
                fields,
                origin,
            }) = pending.pop()
            {
                let ResolvedType::Nominal {
                    declaration,
                    arguments,
                } = instance
                else {
                    return Err(hir_error(
                        "resolved record-pattern provenance has a non-record instance",
                    ));
                };
                if declaration != record
                    || declarations
                        .declaration(record)
                        .is_none_or(|item| item.kind != super::DeclarationKind::Record)
                {
                    return Err(hir_error(
                        "resolved record-pattern provenance references a foreign record",
                    ));
                }
                let declared = declarations.record_fields(record).ok_or_else(|| {
                    hir_error("resolved record-pattern provenance has no field inventory")
                })?;
                if fields.len() != declared.len() {
                    return Err(hir_error(
                        "resolved record-pattern provenance has an incomplete field inventory",
                    ));
                }
                let mut seen = BTreeSet::new();
                for field in fields.iter().rev() {
                    visited_fields = visited_fields
                        .checked_add(1)
                        .ok_or_else(|| hir_error("record-pattern provenance work overflowed"))?;
                    if visited_fields > 4_096 {
                        return Err(hir_error(
                            "record-pattern provenance exceeds the 4,096-field limit",
                        ));
                    }
                    let declaration = declared
                        .iter()
                        .find(|candidate| candidate.id == field.field)
                        .ok_or_else(|| {
                            hir_error("resolved record-pattern provenance contains a foreign field")
                        })?;
                    if !seen.insert(field.field.clone()) {
                        return Err(hir_error(
                            "resolved record-pattern provenance contains a duplicate field",
                        ));
                    }
                    let field_ty = super::substitute_type(&declaration.ty, record, arguments)?;
                    let field_origin = if let Some(origin) = &origin {
                        if origin.projections.len() >= MAX_PATTERN_ORIGIN_FIELDS {
                            return Err(hir_error(
                                "borrowed record-pattern field path exceeds the 64-field limit",
                            ));
                        }
                        let mut projected = origin.clone();
                        projected
                            .projections
                            .push(PlaceProjection::Field(field.field.clone()));
                        Some(projected)
                    } else {
                        None
                    };
                    match &field.pattern {
                        ResolvedRecordMatchFieldPattern::Binding(binding) => {
                            if binding.ty != field_ty {
                                return Err(hir_error(
                                    "resolved record-pattern binding type disagrees with its field",
                                ));
                            }
                            register_pattern_binding_type(root_types, binding)?;
                            if mode == ResolvedMatchMode::Borrow {
                                let facts =
                                    declarations.type_facts(&binding.ty).ok_or_else(|| {
                                        hir_error(
                                        "resolved record-pattern binding has no exact type facts",
                                    )
                                    })?;
                                let expected = if facts.needs_drop {
                                    OwnershipMode::Borrow
                                } else {
                                    OwnershipMode::Value
                                };
                                if binding.ownership != expected {
                                    return Err(hir_error(
                                        "resolved borrowed record-pattern binding has the wrong ownership",
                                    ));
                                }
                                if binding.ownership == OwnershipMode::Borrow
                                    && borrowed_origins
                                        .insert(
                                            binding.id.clone(),
                                            field_origin.ok_or_else(|| {
                                                hir_error(
                                                    "borrowed record-pattern binding lacks an exact scrutinee origin",
                                                )
                                            })?,
                                        )
                                        .is_some()
                                {
                                    return Err(hir_error(
                                        "borrowed record-pattern binding has duplicate provenance",
                                    ));
                                }
                            }
                        }
                        ResolvedRecordMatchFieldPattern::Record {
                            record,
                            instance,
                            fields,
                        } => {
                            if instance != &field_ty {
                                return Err(hir_error(
                                    "nested record-pattern provenance has the wrong instance",
                                ));
                            }
                            pending.push(Frame::Record {
                                record,
                                instance,
                                fields,
                                origin: field_origin,
                            });
                        }
                        ResolvedRecordMatchFieldPattern::Wildcard => {}
                    }
                }
            }
        }
        ResolvedMatchPattern::Variant { fields, .. } => {
            for field in fields {
                register_pattern_binding_type(root_types, &field.binding)?;
            }
        }
        ResolvedMatchPattern::Binding(binding) => {
            register_pattern_binding_type(root_types, binding)?;
        }
        ResolvedMatchPattern::Or(alternatives) => {
            for alternative in alternatives {
                inventory_record_pattern_bindings(
                    alternative,
                    mode,
                    None,
                    declarations,
                    root_types,
                    borrowed_origins,
                )?;
            }
        }
        ResolvedMatchPattern::Wildcard | ResolvedMatchPattern::Literal(_) => {}
    }
    Ok(())
}

fn projected_field_type(
    declarations: &DeclarationIndex,
    root: &ResolvedType,
    projections: &[PlaceProjection],
) -> Option<ResolvedType> {
    let mut ty = root.clone();
    for projection in projections {
        let PlaceProjection::Field(field) = projection else {
            return None;
        };
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        ty = declarations
            .record_fields(declaration)?
            .iter()
            .find(|candidate| candidate.id == *field)?
            .ty
            .clone();
    }
    Some(ty)
}

pub(super) fn derive_byte_slice_provenance(
    functions: &[ResolvedFunction],
    declarations: &DeclarationIndex,
) -> Result<BTreeMap<ValueId, ByteSliceProvenance>, Diagnostic> {
    derive_byte_slice_provenance_from(&mut functions.iter(), declarations)
}

// Share the complete derivation across borrowed ordered sequences. The iterator
// lends original bodies; it creates no owning function or attachment projection.
pub(super) fn derive_byte_slice_provenance_from(
    functions: &mut dyn Iterator<Item = &ResolvedFunction>,
    declarations: &DeclarationIndex,
) -> Result<BTreeMap<ValueId, ByteSliceProvenance>, Diagnostic> {
    let mut facts = BTreeMap::new();
    let mut root_types = BTreeMap::<ValueId, ResolvedType>::new();
    let command_argument_root =
        ValueId::intrinsic_parameter(crate::command_io_ops::ARG_UTF8_ID, usize::MAX);
    let environment_root =
        ValueId::intrinsic_parameter(crate::environment_ops::ARENA_ID, usize::MAX);
    let mut environment_views = BTreeSet::<ValueId>::new();
    let mut environment_aliases = Vec::new();
    let mut command_argument_views = BTreeSet::<ValueId>::new();
    let mut borrowed_pattern_origins = BTreeMap::<ValueId, Place>::new();
    let mut aliases = Vec::<(&ResolvedBinding, bool, &ResolvedExpr)>::new();
    let mut vector_strings = Vec::new();
    for function in functions {
        for parameter in &function.params {
            root_types.insert(parameter.id.clone(), parameter.ty.clone());
            if parameter.ty == ResolvedType::SliceU8 {
                facts.insert(
                    parameter.id.clone(),
                    ByteSliceProvenance {
                        vector_field: None,
                        root: parameter.id.clone(),
                        projections: Vec::new(),
                        projected_type: ResolvedType::SliceU8,
                        root_kind: ByteSliceRootKind::FunctionParameter,
                        root_length: ByteSliceExtent::ParameterLength,
                        offset: ByteSliceExtent::Constant(0),
                        length: ByteSliceExtent::ParameterLength,
                        producer: None,
                        ranges: Vec::new(),
                    },
                );
            }
        }
        let mut pending = function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .collect::<Vec<_>>();
        let mut remaining_ensures = function.ensures.len();
        while let Some(root) = pending.pop() {
            let in_ensures = remaining_ensures != 0;
            remaining_ensures = remaining_ensures.saturating_sub(1);
            let boundary = pending.len();
            pending.push(root);
            while pending.len() > boundary {
                let expression = pending
                    .pop()
                    .expect("pending expression above root boundary");
                // The current function's exact provisional owner is authenticated
                // by the independent ensures scope, never by a result name/tag.
                if matches!(&expression.kind, ResolvedExprKind::BorrowPlace { place, .. }
                if place.root == function.result_id && place.projections.is_empty())
                    && matches!(
                        function.return_type,
                        ResolvedType::Bytes | ResolvedType::String
                    )
                {
                    if !in_ensures {
                        return Err(hir_error(
                            "provisional result view is outside its postcondition domain",
                        ));
                    }
                    root_types.insert(function.result_id.clone(), function.return_type.clone());
                }
                match &expression.kind {
                    ResolvedExprKind::Closure { captures, .. } => {
                        pending.extend(captures.iter().map(|capture| &capture.value))
                    }
                    ResolvedExprKind::FunctionReference { .. } => {}
                    ResolvedExprKind::Invoke { callable, args } => {
                        pending.push(callable);
                        pending.extend(args);
                    }
                    ResolvedExprKind::Call { args, .. }
                    | ResolvedExprKind::LiteralFormat { args, .. }
                    | ResolvedExprKind::VecFieldRead { args, .. }
                    | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args),
                    ResolvedExprKind::ByteRange {
                        source, start, end, ..
                    } => {
                        pending.push(source);
                        pending.push(start);
                        pending.push(end);
                    }
                    ResolvedExprKind::NativeRustImportCall(call) => pending.extend(&call.args),
                    ResolvedExprKind::HostCommandCall(call) => pending.extend(&call.args),
                    ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
                    ResolvedExprKind::Unary { value, .. }
                    | ResolvedExprKind::Try { operand: value, .. }
                    | ResolvedExprKind::TryOption { operand: value, .. }
                    | ResolvedExprKind::Project { base: value, .. }
                    | ResolvedExprKind::Upcast { source: value }
                    | ResolvedExprKind::Yield { request: value } => pending.push(value),
                    ResolvedExprKind::Binary { left, right, .. } => {
                        pending.push(left);
                        pending.push(right);
                    }
                    ResolvedExprKind::Block { statements, tail }
                    | ResolvedExprKind::VecConstructor {
                        statements, tail, ..
                    } => {
                        pending.push(tail);
                        for statement in statements {
                            if let ResolvedStatement::Let {
                                binding,
                                mutable,
                                value,
                                ..
                            } = statement
                            {
                                root_types.insert(binding.id.clone(), binding.ty.clone());
                                if matches!(
                                    &value.kind,
                                    ResolvedExprKind::HostCommandCall(ResolvedHostCommandCall {
                                        operation: ResolvedHostCommandOperation::ArgUtf8,
                                        ..
                                    })
                                ) {
                                    command_argument_views.insert(binding.id.clone());
                                }
                                if matches!(&value.kind, ResolvedExprKind::HostCommandCall(call) if crate::environment_ops::is_lookup(call.operation))
                                {
                                    environment_views.insert(binding.id.clone());
                                }
                                if binding.ty == ResolvedType::Str {
                                    vector_strings.push((binding, *mutable, value));
                                    if let ResolvedExprKind::Place(place) = &value.kind {
                                        if place.projections.is_empty() {
                                            environment_aliases
                                                .push((binding.id.clone(), place.root.clone()));
                                        }
                                    }
                                }
                                if binding.ty == ResolvedType::SliceU8 {
                                    aliases.push((binding, *mutable, value));
                                }
                            }
                            for index in 0..statement.child_count() {
                                pending.push(
                                    statement
                                        .child(index)
                                        .expect("statement child count is canonical"),
                                );
                            }
                        }
                    }
                    ResolvedExprKind::If {
                        condition,
                        then_branch,
                        else_branch,
                    } => {
                        pending.push(condition);
                        pending.push(then_branch);
                        pending.push(else_branch);
                    }
                    ResolvedExprKind::ConstructRecord { fields, .. }
                    | ResolvedExprKind::ConstructVariant { fields, .. } => {
                        pending.extend(fields.iter().map(|field| &field.value));
                    }
                    ResolvedExprKind::Match {
                        mode,
                        scrutinee,
                        arms,
                    } => {
                        let origin = if *mode == ResolvedMatchMode::Borrow {
                            let ResolvedExprKind::Place(place) = &scrutinee.kind else {
                                return Err(hir_error(
                                    "borrowed record pattern lacks an exact place scrutinee",
                                ));
                            };
                            Some(resolve_pattern_origin(
                                place.clone(),
                                &borrowed_pattern_origins,
                            )?)
                        } else {
                            None
                        };
                        pending.push(scrutinee);
                        for arm in arms {
                            inventory_record_pattern_bindings(
                                &arm.pattern,
                                *mode,
                                origin.clone(),
                                declarations,
                                &mut root_types,
                                &mut borrowed_pattern_origins,
                            )?;
                            if let Some(guard) = &arm.guard {
                                pending.push(guard);
                            }
                            pending.push(&arm.value);
                        }
                    }
                    ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                        pending.push(base);
                        pending.extend(fields.iter().map(|field| &field.value));
                    }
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
        }
    }
    // Resolve only aliases already authenticated as immutable borrowed-str
    // bindings by HIR validation. Each successful pass adds a retained binding;
    // cycles or unrelated roots gain no environment origin.
    loop {
        let before = environment_views.len();
        for (binding, source) in &environment_aliases {
            if environment_views.contains(source) {
                environment_views.insert(binding.clone());
            }
        }
        if before == environment_views.len() {
            break;
        }
    }
    let vector_string_origins = vec_field::string_origins(&vector_strings, declarations);
    let mut unresolved = aliases;
    loop {
        let mut static_error = None;
        let before = unresolved.len();
        unresolved.retain(|(binding, mutable, value)| {
            let mut static_origin = None;
            if !*mutable {
                if let Some(provenance) =
                    vec_field::origin(value, declarations, &vector_string_origins)
                {
                    facts.insert(binding.id.clone(), provenance);
                    return false;
                }
            }
            if let ResolvedExprKind::BorrowPlace { operation, place } = &value.kind {
                if *mutable {
                    return true;
                }
                let Ok(place) = resolve_pattern_origin(place.clone(), &borrowed_pattern_origins)
                else {
                    return true;
                };
                let Some(root_ty) = root_types.get(&place.root) else {
                    return true;
                };
                let (root_kind, root_length, projected_type) = match root_ty {
                    ty if crate::stdin_stream_ops::is_reader(ty)
                        && place.projections.is_empty() =>
                    {
                        (
                            ByteSliceRootKind::StdinStreamReader,
                            ByteSliceExtent::ValueLength,
                            ty.clone(),
                        )
                    }
                    ResolvedType::Bytes => (
                        ByteSliceRootKind::OwnedBytes,
                        ByteSliceExtent::ValueLength,
                        ResolvedType::Bytes,
                    ),
                    ResolvedType::String
                        if operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                            && place.projections.is_empty() =>
                    {
                        (
                            ByteSliceRootKind::OwnedString,
                            ByteSliceExtent::ValueLength,
                            ResolvedType::String,
                        )
                    }
                    ResolvedType::ArrayU8(length) => (
                        ByteSliceRootKind::FixedArray,
                        ByteSliceExtent::Constant(u64::from(*length)),
                        root_ty.clone(),
                    ),
                    ResolvedType::Str => {
                        match super::static_text::str_origin(&place.root, &vector_strings) {
                            Ok(origin) => static_origin = origin,
                            Err(error) => {
                                static_error = Some(error);
                                return true;
                            }
                        }
                        if let Some(origin) = &static_origin {
                            (
                                ByteSliceRootKind::SourceExprStatic,
                                ByteSliceExtent::Constant(origin.length),
                                ResolvedType::Str,
                            )
                        } else if command_argument_views.contains(&place.root) {
                            (
                                ByteSliceRootKind::CommandArguments,
                                ByteSliceExtent::ValueLength,
                                ResolvedType::Str,
                            )
                        } else {
                            (
                                ByteSliceRootKind::BorrowedStr,
                                ByteSliceExtent::ValueLength,
                                ResolvedType::Str,
                            )
                        }
                    }
                    ResolvedType::Nominal { arguments, .. }
                        if arguments.is_empty() && !place.projections.is_empty() =>
                    {
                        let projected =
                            projected_field_type(declarations, root_ty, &place.projections);
                        let (kind, ty) = if projected == Some(ResolvedType::Bytes) {
                            (ByteSliceRootKind::OwnedBytes, ResolvedType::Bytes)
                        } else if operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                            && super::projected_string_view::admitted(
                                declarations,
                                root_ty,
                                &place.projections,
                            )
                        {
                            (ByteSliceRootKind::OwnedString, ResolvedType::String)
                        } else {
                            return true;
                        };
                        (kind, ByteSliceExtent::ValueLength, ty)
                    }
                    _ => return true,
                };
                if !crate::stdin_stream_ops::is_reader(root_ty)
                    && place.projections.is_empty()
                        != !matches!(root_ty, ResolvedType::Nominal { .. })
                {
                    return true;
                }
                let expected_operation = match &projected_type {
                    ty if crate::stdin_stream_ops::is_reader(ty) => {
                        crate::stdin_stream_ops::CHUNK_ID
                    }
                    ResolvedType::Bytes => crate::byte_ops::BYTES_AS_SLICE_ID,
                    ResolvedType::String => crate::byte_ops::STR_AS_BYTES_ID,
                    ResolvedType::ArrayU8(_) => crate::byte_ops::ARRAY_AS_SLICE_ID,
                    ResolvedType::Str => crate::byte_ops::STR_AS_BYTES_ID,
                    _ => return true,
                };
                if operation.as_str() != expected_operation {
                    return true;
                }
                facts.insert(
                    binding.id.clone(),
                    ByteSliceProvenance {
                        vector_field: None,
                        root: if let Some(origin) = &static_origin {
                            origin.descriptor.clone()
                        } else if environment_views.contains(&place.root) {
                            environment_root.clone()
                        } else if root_kind == ByteSliceRootKind::CommandArguments {
                            command_argument_root.clone()
                        } else {
                            place.root.clone()
                        },
                        projections: place.projections.clone(),
                        projected_type,
                        root_kind,
                        root_length,
                        offset: ByteSliceExtent::Constant(0),
                        length: root_length,
                        producer: Some(
                            static_origin
                                .as_ref()
                                .map_or(&value.id, |origin| origin.producer)
                                .clone(),
                        ),
                        ranges: Vec::new(),
                    },
                );
                return false;
            }
            if let ResolvedExprKind::ByteRange {
                operation,
                source,
                start,
                end,
            } = &value.kind
            {
                if *mutable
                    || operation.as_str() != crate::byte_ops::RANGE_ID
                    || value.ty != ResolvedType::SliceU8
                    || value.ownership != OwnershipMode::Borrow
                    || start.ty != ResolvedType::Usize
                    || end.ty != ResolvedType::Usize
                    || start.ownership != OwnershipMode::Value
                    || end.ownership != OwnershipMode::Value
                {
                    return true;
                }
                if source.ty != ResolvedType::SliceU8 || source.ownership != OwnershipMode::Borrow {
                    return true;
                }
                let (source_root, mut provenance) = match &source.kind {
                    ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                        let Some(provenance) = facts.get(&place.root).cloned() else {
                            return true;
                        };
                        (place.root.clone(), provenance)
                    }
                    _ => {
                        let Some(provenance) = inline_range::origin(source, &root_types) else {
                            return true;
                        };
                        (provenance.root.clone(), provenance)
                    }
                };
                if provenance.ranges.len() >= crate::byte_ops::MAX_RANGE_DEPTH {
                    // This source is known. Retrying it as an unresolved alias
                    // would discard both the limit and the authored call span.
                    static_error.get_or_insert_with(|| {
                        hir_error(format!(
                            "a byte view cannot exceed {} range steps",
                            crate::byte_ops::MAX_RANGE_DEPTH
                        ))
                        .refused_at(value.span)
                        .with_help("derive the view from an earlier slice with fewer range steps")
                    });
                    return true;
                }
                provenance.producer = Some(value.id.clone());
                provenance.ranges.push(ByteSliceRangeStep {
                    source: source_root,
                    producer: value.id.clone(),
                    start: start.id.clone(),
                    end: end.id.clone(),
                });
                facts.insert(binding.id.clone(), provenance);
                return false;
            }
            let ResolvedExprKind::Place(place) = &value.kind else {
                return true;
            };
            if *mutable || !place.projections.is_empty() {
                return true;
            }
            let Some(source) = facts.get(&place.root).cloned() else {
                return true;
            };
            facts.insert(binding.id.clone(), source);
            false
        });
        if let Some(error) = static_error {
            return Err(error);
        }
        if unresolved.is_empty() {
            return Ok(facts);
        }
        if unresolved.len() == before {
            return Err(hir_error(
                "byte-slice alias lacks a canonical symbolic parameter root",
            ));
        }
    }
}

#[cfg(test)]
mod borrowed_sequence_tests;
