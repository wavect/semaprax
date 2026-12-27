//! Deterministic target layouts for executable variants.
//!
//! Tags are declaration-order `u32` ordinals. Every variant reserves an
//! aligned maximum-payload region, including one inert byte for unit-only
//! payloads. Backends validate an independently reconstructed layout before
//! consuming it. Layout support for an owned leaf records ownership explicitly.
//! Copy Aggregate Variant Payload v1 additionally widens the Copy-variant
//! profile to a direct, monomorphic, drop-free nested `record` field, laid
//! out by delegating to the same canonical `AggregateLayout` every plain
//! record field already uses; it stays `VariantFieldValueKind::Copy` since
//! the nested record can never itself carry an owned leaf.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use crate::aggregate_layout::{
    owned_bytes_size_align, scalar_size_align, AggregateLayout, AggregateTarget,
};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    substitute_type, DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedType,
    ResolvedTypeDeclarationKind, ResolvedVariantCaseDeclaration,
};

const VARIANT_LAYOUT_DOMAIN: &[u8] = b"semaprax.variant-layout.v2\0";

pub(crate) type VariantTarget = AggregateTarget;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VariantFieldLayout {
    pub(crate) field: DeclarationId,
    pub(crate) template_ty: ResolvedType,
    pub(crate) ty: ResolvedType,
    /// Fixed carrier layout is independent of semantic Copy admission.
    pub(crate) value_kind: VariantFieldValueKind,
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) align: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VariantFieldValueKind {
    Copy,
    OwnedBytes,
    OwnedString,
    OwnedIterator,
    OwnedRecord,
    OwnedVec,
    /// The address of an immutable node (`recursive_variants`).
    Node,
    /// The view of a text that the store of these nodes owns.
    Text,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VariantCaseLayout {
    pub(crate) case: DeclarationId,
    pub(crate) tag: u32,
    pub(crate) size: u32,
    pub(crate) align: u32,
    pub(crate) fields: Vec<VariantFieldLayout>,
}

impl VariantCaseLayout {
    pub(crate) fn field(&self, field: &DeclarationId) -> Option<&VariantFieldLayout> {
        self.fields.iter().find(|item| item.field == *field)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VariantLayout {
    pub(crate) target: VariantTarget,
    pub(crate) variant: DeclarationId,
    pub(crate) instance: ResolvedType,
    pub(crate) size: u32,
    pub(crate) align: u32,
    pub(crate) tag_size: u32,
    pub(crate) payload_offset: u32,
    pub(crate) payload_size: u32,
    pub(crate) cases: Vec<VariantCaseLayout>,
    digest: [u8; 32],
}

impl VariantLayout {
    #[cfg(test)]
    pub(crate) fn for_variant(
        program: &ResolvedProgram,
        target: VariantTarget,
        variant: &DeclarationId,
    ) -> Result<Self, Diagnostic> {
        Self::for_type(
            program,
            target,
            &ResolvedType::Nominal {
                declaration: variant.clone(),
                arguments: Vec::new(),
            },
        )
    }

    pub(crate) fn for_type(
        program: &ResolvedProgram,
        target: VariantTarget,
        instance: &ResolvedType,
    ) -> Result<Self, Diagnostic> {
        let ResolvedType::Nominal {
            declaration: variant,
            arguments,
        } = instance
        else {
            return Err(layout_error(format!(
                "variant layout requires a nominal instance, found `{}`",
                instance.identity_key()
            )));
        };
        let declaration = unique_variant(program, variant)?;
        let ResolvedTypeDeclarationKind::Variant { cases } = &declaration.kind else {
            return Err(layout_error(format!("`{variant}` is not a variant")));
        };
        let compiler_byte_option = variant.as_str() == crate::prelude::OPTION_ID
            && matches!(
                arguments.as_slice(),
                [ResolvedType::U8 | ResolvedType::Usize]
            );
        let compiler_owned_byte_algebra =
            crate::hir::admitted_owned_byte_prelude_instance(variant, arguments);
        let compiler_owned_string_algebra =
            crate::hir::ResolvedImportResultKind::is_owned_container_type(
                instance,
                &program.declarations,
            ) || crate::hir::admitted_ri06_regex_result(program, instance);
        let compiler_iterator_step = crate::iterator_ops::is_step(instance);
        let authored_generic_owned =
            crate::hir::is_admitted_concrete_owned_byte_variant(&program.declarations, instance);
        if (compiler_owned_byte_algebra
            || compiler_owned_string_algebra
            || authored_generic_owned
            || compiler_iterator_step)
            && (program.declarations.type_parameters(variant)
                != Some(declaration.type_parameters.as_slice())
                || program.declarations.variant_cases(variant) != Some(cases.as_slice()))
        {
            return Err(layout_error(format!(
                "variant `{variant}` declaration disagrees with its authenticated index"
            )));
        }
        if arguments.len() != declaration.type_parameters.len()
            || (!compiler_byte_option
                && !compiler_owned_byte_algebra
                && !compiler_owned_string_algebra
                && !authored_generic_owned
                && !compiler_iterator_step
                && arguments
                    .iter()
                    .any(|argument| !crate::hir::variant_argument(variant, argument)))
        {
            return Err(layout_error(format!(
                "variant `{variant}` has invalid concrete arguments"
            )));
        }
        if cases
            .iter()
            .flat_map(|case| &case.fields)
            .any(|field| field.ty == ResolvedType::String)
            && !crate::hir::is_admitted_owned_string_variant(&program.declarations, instance)
        {
            return Err(layout_error(
                "string-bearing variant is outside Owned String Variants v1",
            ));
        }
        if cases.is_empty() {
            return Err(layout_error(format!(
                "variant `{variant}` has no executable cases"
            )));
        }
        let mut seen = BTreeSet::new();
        let mut layouts = Vec::with_capacity(cases.len());
        let mut payload_size = 1_u32;
        let mut payload_align = 1_u32;
        for (ordinal, case) in cases.iter().enumerate() {
            let tag = u32::try_from(ordinal)
                .map_err(|_| layout_error(format!("variant `{variant}` has too many cases")))?;
            if case.index != tag {
                return Err(layout_error(format!(
                    "variant `{variant}` case tags are not declaration-order canonical"
                )));
            }
            if !seen.insert(case.id.clone()) {
                return Err(layout_error(format!(
                    "variant `{variant}` repeats case `{}`",
                    case.id
                )));
            }
            let layout = layout_case(program, target, variant, arguments, case, tag)?;
            payload_size = payload_size.max(layout.size);
            payload_align = payload_align.max(layout.align);
            layouts.push(layout);
        }
        let tag_size = 4_u32;
        let payload_offset = align_up(tag_size, payload_align)?;
        let align = 4_u32.max(payload_align);
        let size = align_up(
            payload_offset
                .checked_add(payload_size)
                .ok_or_else(|| layout_error("variant payload end overflows u32"))?,
            align,
        )?;
        let digest = digest_layout(
            target,
            variant,
            instance,
            size,
            align,
            tag_size,
            payload_offset,
            payload_size,
            &layouts,
        );
        Ok(Self {
            target,
            variant: variant.clone(),
            instance: instance.clone(),
            size,
            align,
            tag_size,
            payload_offset,
            payload_size,
            cases: layouts,
            digest,
        })
    }

    pub(crate) fn validate(&self, program: &ResolvedProgram) -> Result<(), Diagnostic> {
        let _scope = crate::program_scope::check(program);
        let expected = Self::for_type(program, self.target, &self.instance)?;
        if *self != expected {
            return Err(layout_error(format!(
                "variant `{}` layout is not the canonical {:?} layout",
                self.variant, self.target
            )));
        }
        Ok(())
    }

    pub(crate) fn has_payload(&self) -> bool {
        self.cases.iter().any(|case| !case.fields.is_empty())
    }

    pub(crate) fn case(&self, case: &DeclarationId) -> Option<&VariantCaseLayout> {
        self.cases.iter().find(|item| item.case == *case)
    }

    pub(crate) const fn digest(&self) -> [u8; 32] {
        self.digest
    }

    #[cfg(test)]
    fn digest_hex(&self) -> String {
        crate::digest_hex::encode_bytes(&self.digest)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VariantLayoutCache {
    target: VariantTarget,
    layouts: BTreeMap<ResolvedType, VariantLayout>,
}

impl VariantLayoutCache {
    /// A selected backend profile that has already rejected every nominal
    /// type needs no whole-program layout discovery. Any accidental nominal
    /// lookup still fails through the ordinary missing-layout check.
    pub(crate) fn for_scalar_only(target: VariantTarget) -> Self {
        Self {
            target,
            layouts: BTreeMap::new(),
        }
    }

    pub(crate) fn build(
        program: &ResolvedProgram,
        target: VariantTarget,
    ) -> Result<Self, Diagnostic> {
        Self::build_for_functions(
            program,
            target,
            program.functions.iter().chain(
                program
                    .function_instances
                    .iter()
                    .map(|instance| &instance.function),
            ),
        )
    }

    /// Exact selected closure layout discovery; unselected declarations cannot
    /// introduce layouts, refusals, or artifact drift in a closed profile.
    pub(crate) fn build_for_functions<'a>(
        program: &ResolvedProgram,
        target: VariantTarget,
        functions: impl IntoIterator<Item = &'a crate::hir::ResolvedFunction>,
    ) -> Result<Self, Diagnostic> {
        let mut instances = BTreeSet::new();
        for function in functions {
            for parameter in &function.params {
                collect_variant_type(program, &parameter.ty, &mut instances)?;
            }
            collect_variant_type(program, &function.return_type, &mut instances)?;
            for contract in &function.requires {
                collect_expr_variant_types(program, contract, &mut instances)?;
            }
            collect_expr_variant_types(program, &function.body, &mut instances)?;
            for contract in &function.ensures {
                collect_expr_variant_types(program, contract, &mut instances)?;
            }
        }
        let mut layouts = BTreeMap::new();
        for instance in instances {
            let layout = VariantLayout::for_type(program, target, &instance)?;
            layout.validate(program)?;
            if layouts.insert(instance, layout).is_some() {
                return Err(layout_error("duplicate concrete variant instance"));
            }
        }
        Ok(Self { target, layouts })
    }

    pub(crate) fn layout(&self, instance: &ResolvedType) -> Result<&VariantLayout, Diagnostic> {
        self.layouts.get(instance).ok_or_else(|| {
            layout_error(format!(
                "missing {:?} layout for concrete variant `{}`",
                self.target,
                instance.identity_key()
            ))
        })
    }

    pub(crate) fn layouts(&self) -> impl ExactSizeIterator<Item = &VariantLayout> {
        self.layouts.values()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.layouts.is_empty()
    }
}

fn layout_case(
    program: &ResolvedProgram,
    target: VariantTarget,
    variant: &DeclarationId,
    arguments: &[ResolvedType],
    case: &ResolvedVariantCaseDeclaration,
    tag: u32,
) -> Result<VariantCaseLayout, Diagnostic> {
    let mut seen = BTreeSet::new();
    let mut offset = u32::from(case.fields.is_empty());
    let mut align = 1_u32;
    let mut fields = Vec::with_capacity(case.fields.len());
    for (ordinal, field) in case.fields.iter().enumerate() {
        let expected = u32::try_from(ordinal)
            .map_err(|_| layout_error(format!("variant case `{}` has too many fields", case.id)))?;
        if field.index != expected {
            return Err(layout_error(format!(
                "variant case `{}` field indices are not declaration-order canonical",
                case.id
            )));
        }
        if !seen.insert(field.id.clone()) {
            return Err(layout_error(format!(
                "variant case `{}` repeats field `{}`",
                case.id, field.id
            )));
        }
        let concrete_ty = substitute_type(&field.ty, variant, arguments)?;
        let compiler_iterator_item = variant.as_str() == crate::iterator_ops::STEP_ID
            && case.id.as_str() == crate::iterator_ops::YIELD_ID
            && field.id.as_str() == crate::iterator_ops::ITEM_ID;
        let (size, field_align, value_kind) = if crate::list_ops::is_step_tail_field(
            variant, &case.id, field,
        ) && crate::list_ops::is_list(&concrete_ty)
        {
            (
                match target {
                    VariantTarget::Native64 => 8,
                    VariantTarget::Wasm32 => 4,
                },
                match target {
                    VariantTarget::Native64 => 8,
                    VariantTarget::Wasm32 => 4,
                },
                VariantFieldValueKind::Copy,
            )
        } else if concrete_ty == ResolvedType::Bytes {
            let (size, align) = owned_bytes_size_align(target);
            (size, align, VariantFieldValueKind::OwnedBytes)
        } else if crate::hir::collection_outcome::runtime_admitted(
            &program.declarations,
            &ResolvedType::Nominal {
                declaration: variant.clone(),
                arguments: arguments.to_vec(),
            },
        ) && crate::hir::collection_outcome::field_admitted(
            &program.declarations,
            &concrete_ty,
        ) {
            (
                if target == VariantTarget::Native64 {
                    40
                } else {
                    8
                },
                8,
                VariantFieldValueKind::OwnedVec,
            )
        } else if crate::hir::collection_outcome::nested::record_field(
            &program.declarations,
            &ResolvedType::Nominal {
                declaration: variant.clone(),
                arguments: arguments.to_vec(),
            },
            &case.id,
            &field.id,
            &concrete_ty,
        ) {
            let nested = AggregateLayout::for_type(program, target, &concrete_ty)?;
            (
                nested.size,
                nested.align,
                VariantFieldValueKind::OwnedRecord,
            )
        } else if concrete_ty == ResolvedType::String {
            (8, 8, VariantFieldValueKind::OwnedString)
        } else if crate::iterator_ops::is_iter(&concrete_ty) {
            (
                match target {
                    VariantTarget::Native64 => 48,
                    VariantTarget::Wasm32 => 16,
                },
                8,
                VariantFieldValueKind::OwnedIterator,
            )
        } else if compiler_iterator_item
            && crate::iterator_ops::resolved_element_is_admitted(&concrete_ty)
        {
            // IterStep reserves one canonical eight-byte item-bits slot for
            // every admitted scalar, independent of the scalar's load width.
            (8, 8, VariantFieldValueKind::Copy)
        } else if compiler_iterator_item && crate::vec_ops::resolved_copy_vec(&concrete_ty) {
            // One row of a nested vector: the ordinary scalar Vec carrier.
            (
                if target == VariantTarget::Native64 {
                    40
                } else {
                    8
                },
                8,
                VariantFieldValueKind::OwnedVec,
            )
        } else if compiler_iterator_item
            && crate::hir::owned_leaf_collection::runtime_element(
                &program.declarations,
                &concrete_ty,
            )
        {
            let nested =
                AggregateLayout::for_type(program, target, &concrete_ty).map_err(|_| {
                    layout_error("iterator record item has an invalid aggregate layout")
                })?;
            (
                nested.size,
                nested.align,
                VariantFieldValueKind::OwnedRecord,
            )
        } else if crate::recursive_variants::is_node(&program.declarations, &concrete_ty) {
            // Recursive Variants v1: the address of an immutable node.
            let size = match target {
                VariantTarget::Native64 => 8,
                VariantTarget::Wasm32 => 4,
            };
            (size, size, VariantFieldValueKind::Node)
        } else if field.ty == ResolvedType::Str {
            // The address and the length of a text of the node store.
            let size = match target {
                VariantTarget::Native64 => 16,
                VariantTarget::Wasm32 => 8,
            };
            (size, 8, VariantFieldValueKind::Text)
        } else if matches!(concrete_ty, ResolvedType::Nominal { ref arguments, .. } if arguments.is_empty())
            && crate::hir::is_admitted_copy_aggregate_variant_field(
                &program.declarations,
                &concrete_ty,
            )
        {
            // Copy Aggregate Variant Payload v1: a direct, monomorphic,
            // drop-free nested record reuses the exact canonical aggregate
            // layout every plain record field already uses. It stays a Copy
            // leaf because the admission predicate above already proved the
            // whole nested closure carries no owned `Bytes`/`string`.
            let nested = AggregateLayout::for_type(program, target, &concrete_ty).map_err(|_| {
                layout_error(format!(
                    "variant `{variant}` case `{}` field `{}` has an invalid nested Copy aggregate layout",
                    case.id, field.id
                ))
            })?;
            (nested.size, nested.align, VariantFieldValueKind::Copy)
        } else {
            let (size, align) = scalar_size_align(target, &concrete_ty).map_err(|_| {
                layout_error(format!(
                    "variant `{variant}` case `{}` field `{}` is not a direct Copy scalar or owned Bytes leaf",
                    case.id, field.id
                ))
            })?;
            (size, align, VariantFieldValueKind::Copy)
        };
        offset = align_up(offset, field_align)?;
        fields.push(VariantFieldLayout {
            field: field.id.clone(),
            template_ty: field.ty.clone(),
            ty: concrete_ty,
            value_kind,
            offset,
            size,
            align: field_align,
        });
        offset = offset
            .checked_add(size)
            .ok_or_else(|| layout_error("variant case field end overflows u32"))?;
        align = align.max(field_align);
    }
    let size = align_up(offset, align)?;
    Ok(VariantCaseLayout {
        case: case.id.clone(),
        tag,
        size,
        align,
        fields,
    })
}

fn unique_variant<'a>(
    program: &'a ResolvedProgram,
    variant: &DeclarationId,
) -> Result<&'a crate::hir::ResolvedTypeDeclaration, Diagnostic> {
    let (item, repeated) = crate::program_scope::unique_type(program, variant)
        .ok_or_else(|| layout_error(format!("unknown variant `{variant}`")))?;
    if repeated {
        return Err(layout_error(format!(
            "variant `{variant}` has duplicate declarations"
        )));
    }
    Ok(item)
}

fn align_up(value: u32, align: u32) -> Result<u32, Diagnostic> {
    if !align.is_power_of_two() {
        return Err(layout_error("variant alignment is not a power of two"));
    }
    let mask = align - 1;
    value
        .checked_add(mask)
        .map(|aligned| aligned & !mask)
        .ok_or_else(|| layout_error("variant alignment overflows u32"))
}

#[allow(clippy::too_many_arguments)]
fn digest_layout(
    target: VariantTarget,
    variant: &DeclarationId,
    instance: &ResolvedType,
    size: u32,
    align: u32,
    tag_size: u32,
    payload_offset: u32,
    payload_size: u32,
    cases: &[VariantCaseLayout],
) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(VARIANT_LAYOUT_DOMAIN);
    digest.update([match target {
        VariantTarget::Native64 => 1,
        VariantTarget::Wasm32 => 2,
    }]);
    digest_string(&mut digest, variant.as_str());
    digest_string(&mut digest, &instance.identity_key());
    for value in [size, align, tag_size, payload_offset, payload_size] {
        digest.update(value.to_le_bytes());
    }
    digest.update(u32::try_from(cases.len()).unwrap_or(u32::MAX).to_le_bytes());
    for case in cases {
        digest_string(&mut digest, case.case.as_str());
        for value in [case.tag, case.size, case.align] {
            digest.update(value.to_le_bytes());
        }
        digest.update(
            u32::try_from(case.fields.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        for field in &case.fields {
            digest_string(&mut digest, field.field.as_str());
            digest_string(&mut digest, &field.template_ty.identity_key());
            digest_string(&mut digest, &field.ty.identity_key());
            for value in [field.offset, field.size, field.align] {
                digest.update(value.to_le_bytes());
            }
        }
    }
    digest.finalize().into()
}

fn collect_variant_type(
    program: &ResolvedProgram,
    ty: &ResolvedType,
    instances: &mut BTreeSet<ResolvedType>,
) -> Result<(), Diagnostic> {
    let mut pending = vec![ty.clone()];
    let mut seen = BTreeSet::new();
    while let Some(ty) = pending.pop() {
        if !seen.insert(ty.clone()) {
            continue;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            continue;
        };
        pending.extend(arguments.iter().cloned());
        let item = program
            .type_declaration(declaration)
            .ok_or_else(|| layout_error(format!("unknown concrete type `{declaration}`")))?;
        match &item.kind {
            ResolvedTypeDeclarationKind::Variant { cases } => {
                let index = &program.declarations;
                pending.extend(
                    cases
                        .iter()
                        .flat_map(|case| &case.fields)
                        .filter(|field| crate::recursive_variants::is_recursive(index, &field.ty))
                        .map(|field| field.ty.clone()),
                );
                instances.insert(ty.clone());
            }
            ResolvedTypeDeclarationKind::Record { fields }
            | ResolvedTypeDeclarationKind::Class { fields, .. } => {
                for field in fields {
                    pending.push(substitute_type(&field.ty, declaration, arguments)?);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn collect_expr_variant_types(
    program: &ResolvedProgram,
    expression: &ResolvedExpr,
    instances: &mut BTreeSet<ResolvedType>,
) -> Result<(), Diagnostic> {
    enum Work<'a> {
        Expression(&'a ResolvedExpr),
        Type(&'a ResolvedType),
    }

    let mut pending = vec![Work::Expression(expression)];
    while let Some(work) = pending.pop() {
        let Work::Expression(expression) = work else {
            let Work::Type(ty) = work else { unreachable!() };
            collect_variant_type(program, ty, instances)?;
            continue;
        };
        collect_variant_type(program, &expression.ty, instances)?;
        match &expression.kind {
            ResolvedExprKind::Closure { captures, body, .. } => {
                pending.push(Work::Expression(body));
                pending.extend(
                    captures
                        .iter()
                        .rev()
                        .map(|capture| Work::Expression(&capture.value)),
                );
            }
            ResolvedExprKind::FunctionReference { .. } => {}
            ResolvedExprKind::Invoke { callable, args } => {
                pending.extend(args.iter().rev().map(Work::Expression));
                pending.push(Work::Expression(callable));
            }
            ResolvedExprKind::Call { args, .. }
            | ResolvedExprKind::LiteralFormat { args, .. }
            | ResolvedExprKind::VecFieldRead { args, .. }
            | ResolvedExprKind::RowLoan { args, .. } => {
                pending.extend(args.iter().rev().map(Work::Expression));
            }
            ResolvedExprKind::NativeRustImportCall(call) => {
                pending.extend(call.args.iter().rev().map(Work::Expression));
            }
            ResolvedExprKind::HostCommandCall(call) => {
                pending.extend(call.args.iter().rev().map(Work::Expression));
            }
            ResolvedExprKind::ByteRange {
                source, start, end, ..
            } => {
                pending.push(Work::Expression(end));
                pending.push(Work::Expression(start));
                pending.push(Work::Expression(source));
            }
            ResolvedExprKind::LexicalExit { value, .. } => {
                pending.extend(value.as_deref().map(Work::Expression))
            }
            ResolvedExprKind::Unary { value, .. }
            | ResolvedExprKind::Project { base: value, .. }
            | ResolvedExprKind::Upcast { source: value }
            | ResolvedExprKind::Yield { request: value } => {
                pending.push(Work::Expression(value));
            }
            ResolvedExprKind::Try {
                operand,
                residual_type,
                ..
            }
            | ResolvedExprKind::TryOption {
                operand,
                residual_type,
                ..
            } => {
                pending.push(Work::Type(residual_type));
                pending.push(Work::Expression(operand));
            }
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(Work::Expression(right));
                pending.push(Work::Expression(left));
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                pending.push(Work::Expression(tail));
                for statement in statements.iter().rev() {
                    for index in (0..statement.child_count()).rev() {
                        if let Some(child) = statement.child(index) {
                            pending.push(Work::Expression(child));
                        }
                    }
                    if let crate::hir::ResolvedStatement::Let { binding, .. } = statement {
                        pending.push(Work::Type(&binding.ty));
                    }
                }
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push(Work::Expression(else_branch));
                pending.push(Work::Expression(then_branch));
                pending.push(Work::Expression(condition));
            }
            ResolvedExprKind::ConstructRecord { fields, .. }
            | ResolvedExprKind::ConstructVariant { fields, .. } => {
                pending.extend(
                    fields
                        .iter()
                        .rev()
                        .map(|field| Work::Expression(&field.value)),
                );
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => {
                for arm in arms.iter().rev() {
                    pending.push(Work::Expression(&arm.value));
                    if let Some(guard) = &arm.guard {
                        pending.push(Work::Expression(guard));
                    }
                    if let crate::hir::ResolvedMatchPattern::Variant { fields, .. } = &arm.pattern {
                        pending.extend(
                            fields
                                .iter()
                                .rev()
                                .map(|field| Work::Type(&field.binding.ty)),
                        );
                    }
                }
                pending.push(Work::Expression(scrutinee));
            }
            ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                pending.extend(
                    fields
                        .iter()
                        .rev()
                        .map(|field| Work::Expression(&field.value)),
                );
                pending.push(Work::Expression(base));
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::ArrayU8(_)
            | ResolvedExprKind::RepeatArrayU8 { .. }
            | ResolvedExprKind::BorrowPlace { .. }
            | ResolvedExprKind::Place(_) => {}
        }
    }
    Ok(())
}

fn digest_string(digest: &mut Sha256, value: &str) {
    digest.update(u64::try_from(value.len()).unwrap_or(u64::MAX).to_le_bytes());
    digest.update(value.as_bytes());
}

fn layout_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-H006", message)
}

#[cfg(test)]
#[path = "variant_layout/tests.rs"]
mod tests;
