//! Result-shell publication for validated nested owned-byte records.

use crate::aggregate_layout::AggregateLayoutCache;
use crate::diagnostic::Diagnostic;
use crate::hir::{DeclarationId, DeclarationKind, ResolvedProgram, ResolvedType};
use std::collections::BTreeSet;

use crate::variant_layout::{VariantFieldValueKind, VariantLayout, VariantLayoutCache};

use super::{backend_error, c_case_symbol, c_field_symbol, variant_declaration_id, COutput};

/// Hidden borrow arguments for a physically materialized, authenticated record.
/// Use the same declaration-order inventory and leaf types as ordinary calls.
pub(in crate::codegen) fn emit_materialized_record_borrow_arguments(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    record_layouts: &AggregateLayoutCache,
    variant_layouts: &VariantLayoutCache,
    ty: &ResolvedType,
    carrier: &str,
) -> Result<(), Diagnostic> {
    if !is_exact_record(program, ty)? {
        return Err(backend_error(
            "materialized borrow adapter requires a record",
        ));
    }
    for path in borrowed_aggregate_byte_paths(program, record_layouts, variant_layouts, ty)? {
        borrowed_leaf_pointer_type(program, record_layouts, variant_layouts, ty, &path)?;
        write!(output, ", &(({carrier})")
            .expect("writing materialized record arguments cannot fail");
        for field in &path {
            write!(output, ".{}", c_field_symbol(field))
                .expect("writing materialized record field cannot fail");
        }
        output.push_str(")");
    }
    Ok(())
}

pub(super) fn borrowed_aggregate_byte_paths(
    program: &ResolvedProgram,
    record_layouts: &AggregateLayoutCache,
    variant_layouts: &VariantLayoutCache,
    ty: &ResolvedType,
) -> Result<Vec<Vec<DeclarationId>>, Diagnostic> {
    if is_exact_record(program, ty)? {
        let mut output = Vec::new();
        collect_record_paths(program, record_layouts, ty, &mut output)?;
        return Ok(output);
    }
    if variant_declaration_id(program, ty)?.is_some() {
        let layout = variant_layouts.layout(ty)?;
        layout.validate(program)?;
        let mut output = Vec::new();
        for case in &layout.cases {
            for field in &case.fields {
                let prefix = vec![case.case.clone(), field.field.clone()];
                if matches!(field.ty, ResolvedType::Bytes | ResolvedType::String)
                    || crate::hir::owned_collection_record::vector(&program.declarations, &field.ty)
                {
                    output.push(prefix);
                } else if crate::cleanup::variant_record_field(
                    program,
                    ty,
                    &case.case,
                    &field.field,
                    &field.ty,
                ) {
                    let mut leaves = Vec::new();
                    collect_record_paths(program, record_layouts, &field.ty, &mut leaves)?;
                    output.extend(
                        leaves
                            .into_iter()
                            .map(|path| [prefix.clone(), path].concat()),
                    );
                }
            }
        }
        return Ok(output);
    }
    Ok(Vec::new())
}

pub(super) fn borrowed_aggregate_path_suffix(path: &[DeclarationId]) -> Result<String, Diagnostic> {
    if path.is_empty() {
        return Err(backend_error("borrowed aggregate byte path is empty"));
    }
    if let [case, field] = path {
        return Ok(format!("{}_{}", c_case_symbol(case), c_field_symbol(field)));
    }
    Ok(path
        .iter()
        .map(c_field_symbol)
        .collect::<Vec<_>>()
        .join("_"))
}

fn collect_record_paths(
    program: &ResolvedProgram,
    layouts: &AggregateLayoutCache,
    root: &ResolvedType,
    output: &mut Vec<Vec<DeclarationId>>,
) -> Result<(), Diagnostic> {
    enum Frame {
        Record(ResolvedType, Vec<DeclarationId>, usize),
        Bytes(Vec<DeclarationId>),
        Leave(String),
    }
    let mut pending = vec![Frame::Record(root.clone(), Vec::new(), 1)];
    let mut active = BTreeSet::new();
    let mut fields = 0usize;
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Record(ty, prefix, depth) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
                    || !is_exact_record(program, &ty)?
                {
                    return Err(backend_error(
                        "closed or over-depth record reached borrowed aggregate byte paths",
                    ));
                }
                let layout = layouts.layout(&ty)?;
                layout.validate(program)?;
                let identity = ty.identity_key();
                if !active.insert(identity.clone()) {
                    return Err(backend_error(
                        "cyclic record reached borrowed aggregate byte paths",
                    ));
                }
                fields = fields
                    .checked_add(layout.fields.len())
                    .ok_or_else(|| backend_error("borrowed aggregate field count overflowed"))?;
                if fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return Err(backend_error(
                        "borrowed aggregate byte paths exceed the field limit",
                    ));
                }
                pending.push(Frame::Leave(identity));
                for field in layout.fields.iter().rev() {
                    if super::sealed_outcome::is_sealed(&field.ty) {
                        // No borrow reads the field, so it has no alias.
                        continue;
                    }
                    let mut path = prefix.clone();
                    path.push(field.field.clone());
                    if matches!(field.ty, ResolvedType::Bytes | ResolvedType::String)
                        || crate::map_ops::is_collection(&field.ty)
                        || crate::hir::owned_collection_record::vector(
                            &program.declarations,
                            &field.ty,
                        )
                    {
                        pending.push(Frame::Bytes(path));
                    } else if is_exact_record(program, &field.ty)? {
                        pending.push(Frame::Record(field.ty.clone(), path, depth + 1));
                    } else if matches!(field.ty, ResolvedType::Nominal { .. })
                        && !crate::hir::generic_result::copy_carrier(
                            &program.declarations,
                            &field.ty,
                        )
                    {
                        return Err(backend_error(
                            "non-record nominal reached nested borrowed byte paths",
                        ));
                    }
                }
            }
            Frame::Bytes(path) => {
                if output.len() >= crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return Err(backend_error(
                        "borrowed aggregate byte paths exceed the owned-leaf limit",
                    ));
                }
                output.push(path);
            }
            Frame::Leave(identity) => {
                active.remove(&identity);
            }
        }
    }
    Ok(())
}

pub(super) fn emit_owned_record_shell(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    layouts: &AggregateLayoutCache,
    destination: &str,
    source: &str,
    ty: &ResolvedType,
    _active: &mut BTreeSet<DeclarationId>,
) -> Result<(), Diagnostic> {
    enum Frame {
        Record(String, String, ResolvedType, usize),
        Bytes(String),
        String(String),
        Vec(String),
        Outcome(String, String),
        Scalar(String, String),
        Leave(String),
    }
    let mut pending = vec![Frame::Record(
        destination.to_owned(),
        source.to_owned(),
        ty.clone(),
        1,
    )];
    let mut active = BTreeSet::new();
    let mut fields = 0usize;
    let mut leaves = 0usize;
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Record(destination, source, ty, depth) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH
                    || !is_exact_record(program, &ty)?
                {
                    return Err(backend_error(
                        "closed or over-depth record reached owned result publication",
                    ));
                }
                let layout = layouts.layout(&ty)?;
                layout.validate(program)?;
                let identity = ty.identity_key();
                if !active.insert(identity.clone()) {
                    return Err(backend_error(
                        "cyclic record reached owned result publication",
                    ));
                }
                fields = fields
                    .checked_add(layout.fields.len())
                    .ok_or_else(|| backend_error("owned result field count overflowed"))?;
                if fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return Err(backend_error(
                        "owned result publication exceeds its field limit",
                    ));
                }
                pending.push(Frame::Leave(identity));
                for field in layout.fields.iter().rev() {
                    if field.size == 0 {
                        continue;
                    }
                    let symbol = c_field_symbol(&field.field);
                    let destination = format!("({destination}).{symbol}");
                    let source = format!("({source}).{symbol}");
                    if crate::hir::owned_collection_record::vector(&program.declarations, &field.ty)
                    {
                        pending.push(Frame::Vec(destination));
                    } else if super::sealed_outcome::is_sealed(&field.ty) {
                        pending.push(Frame::Outcome(
                            destination,
                            super::c_variant_symbol(&field.ty),
                        ));
                    } else if field.ty == ResolvedType::String
                        || crate::map_ops::is_collection(&field.ty)
                    {
                        pending.push(Frame::String(destination));
                    } else if field.ty == ResolvedType::Bytes {
                        pending.push(Frame::Bytes(destination));
                    } else if is_exact_record(program, &field.ty)? {
                        pending.push(Frame::Record(
                            destination,
                            source,
                            field.ty.clone(),
                            depth + 1,
                        ));
                    } else if matches!(field.ty, ResolvedType::Nominal { .. })
                        && !crate::hir::generic_result::copy_carrier(
                            &program.declarations,
                            &field.ty,
                        )
                    {
                        return Err(backend_error(
                            "closed field kind reached nested owned result publication",
                        ));
                    } else {
                        pending.push(Frame::Scalar(destination, source));
                    }
                }
            }
            Frame::String(destination) => {
                writeln!(output, "    {destination} = NULL;").expect("writing to string");
            }
            Frame::Vec(destination) => {
                writeln!(output, "    {destination} = (spx_vec_v1) {{0}};")
                    .expect("writing to string");
            }
            Frame::Outcome(destination, symbol) => {
                writeln!(output, "    {destination} = (struct {symbol}) {{0}};")
                    .expect("writing to string");
            }
            Frame::Bytes(destination) => {
                leaves = leaves
                    .checked_add(1)
                    .ok_or_else(|| backend_error("owned result leaf count overflowed"))?;
                if leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return Err(backend_error(
                        "owned result publication exceeds its owned-leaf limit",
                    ));
                }
                writeln!(output, "    {destination} = (spx_bytes_v1) {{0}};")
                    .expect("writing to a string cannot fail");
            }
            Frame::Scalar(destination, source) => {
                writeln!(output, "    {destination} = {source};")
                    .expect("writing to a string cannot fail");
            }
            Frame::Leave(identity) => {
                active.remove(&identity);
            }
        }
    }
    Ok(())
}

pub(super) fn emit_owned_variant_shell(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    record_layouts: &AggregateLayoutCache,
    layout: &VariantLayout,
    destination: &str,
    source: &str,
) -> Result<(), Diagnostic> {
    layout.validate(program)?;
    writeln!(
        output,
        "    if (({source}).spx_tag >= UINT32_C({})) spx_runtime_invariant_failure(\"invalid owned variant result tag\");",
        layout.cases.len()
    )
    .expect("writing to a string cannot fail");
    writeln!(
        output,
        "    memset((uint8_t *)&({destination}) + sizeof(({destination}).spx_tag), 0, sizeof({destination}) - sizeof(({destination}).spx_tag));"
    )
    .expect("writing to a string cannot fail");
    for case in &layout.cases {
        writeln!(
            output,
            "    if (({source}).spx_tag == UINT32_C({})) {{",
            case.tag
        )
        .expect("writing to a string cannot fail");
        for field in &case.fields {
            if field.size == 0
                || matches!(
                    field.value_kind,
                    VariantFieldValueKind::OwnedBytes
                        | VariantFieldValueKind::OwnedString
                        | VariantFieldValueKind::OwnedVec
                )
            {
                continue;
            }
            let case_symbol = c_case_symbol(&case.case);
            let field_symbol = c_field_symbol(&field.field);
            if field.value_kind == VariantFieldValueKind::OwnedRecord {
                emit_owned_record_shell(
                    output,
                    program,
                    record_layouts,
                    &format!("({destination}).spx_payload.{case_symbol}.{field_symbol}"),
                    &format!("({source}).spx_payload.{case_symbol}.{field_symbol}"),
                    &field.ty,
                    &mut BTreeSet::new(),
                )?;
                continue;
            }
            writeln!(
                output,
                "        ({destination}).spx_payload.{case_symbol}.{field_symbol} = ({source}).spx_payload.{case_symbol}.{field_symbol};"
            )
            .expect("writing to a string cannot fail");
        }
        output.push_str("    }\n");
    }
    Ok(())
}

fn is_exact_record(program: &ResolvedProgram, ty: &ResolvedType) -> Result<bool, Diagnostic> {
    if crate::map_ops::is_collection(ty)
        || crate::hir::owned_collection_record::vector(&program.declarations, ty)
    {
        return Ok(false);
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return Ok(false);
    };
    let item = program
        .declarations
        .declaration(declaration)
        .ok_or_else(|| backend_error(format!("unknown native type `{declaration}`")))?;
    Ok(program
        .declarations
        .type_parameters(declaration)
        .is_some_and(|parameters| parameters.len() == arguments.len())
        && item.kind == DeclarationKind::Record)
}

/// Exact pointer type for a borrowed projected owner. The nominal shell has
/// inert owned fields; these aliases retain the caller's authenticated leaves.
pub(super) fn borrowed_leaf_pointer_type(
    program: &ResolvedProgram,
    layouts: &AggregateLayoutCache,
    variants: &VariantLayoutCache,
    root: &ResolvedType,
    path: &[DeclarationId],
) -> Result<&'static str, Diagnostic> {
    let mut ty = root.clone();
    let remainder = if variant_declaration_id(program, &ty)?.is_some() {
        let [case, field, remainder @ ..] = path else {
            return Err(backend_error("invalid borrowed variant leaf path"));
        };
        ty = variants
            .layout(root)?
            .case(case)
            .and_then(|case| case.field(field))
            .ok_or_else(|| backend_error("borrowed variant leaf is absent"))?
            .ty
            .clone();
        remainder
    } else {
        path
    };
    for field in remainder {
        ty = layouts
            .layout(&ty)?
            .field(field)
            .ok_or_else(|| backend_error("borrowed record leaf is absent"))?
            .ty
            .clone();
    }
    match ty {
        ResolvedType::Bytes => Ok("const spx_bytes_v1 *"),
        ResolvedType::String => Ok("char * const *"),
        ResolvedType::StringMap => Ok("spx_map_v1 * const *"),
        ref ty if crate::map_ops::is_typed_collection(ty) => Ok("spx_map_v2 * const *"),
        ref ty if crate::hir::owned_collection_record::vector(&program.declarations, ty) => {
            Ok("const spx_vec_v1 *")
        }
        _ => Err(backend_error(
            "borrowed aggregate path is not an owning leaf",
        )),
    }
}
