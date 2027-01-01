//! Internal ordinary calls over explicitly imported resource-free byte records.
//! Public Project descriptors and scalar linker signatures remain independent.
use super::diagnostics::{GENERIC_FUNCTION_HELP, PROJECT_SIGNATURE_HELP};
use super::*;
mod text_collections;

pub(super) fn admitted_with_layout(
    caller: &Program,
    target: &AuthoredDeclaration<'_>,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    layout: &super::expected_projection::private_layout::LayoutClosure<'_>,
) -> bool {
    if let Some(function) = target.function {
        // The private layout owner index has no fact for a compiler generic
        // result, so this exact signature is decided before it is consulted.
        if owned_byte_outcome(&function.return_type) {
            return outcome_signature(caller, target, function, authored, programs);
        }
    }
    match text_collections::admitted(caller, target, authored, programs, layout) {
        Ok(true) => return true,
        Err(()) => return false,
        Ok(false) => {}
    }
    let Some(function) = target.function else {
        return false;
    };
    if !function.type_parameters.is_empty() {
        return false;
    }
    let record = |ty: &Type| record_slot(target.module, ty, caller, authored, programs);
    let uses_record = record(&function.return_type)
        || function
            .params
            .iter()
            .any(|parameter| record(&parameter.ty));
    let copy_result = function.params.iter().any(|parameter| {
        (parameter.mode == ParamMode::Own && parameter.ty == Type::Bytes)
            || (matches!(parameter.mode, ParamMode::Own | ParamMode::Borrow)
                && record(&parameter.ty))
    }) && (record_kind(
        target.module,
        &function.return_type,
        caller,
        authored,
        programs,
    ) == Some(false)
        || copy_variant_result(
            target.module,
            &function.return_type,
            caller,
            authored,
            programs,
            // The predicate above requires an owner or a borrowed byte
            // record. Excluding transfers leaves only record observers.
            function.params.iter().all(|p| p.mode != ParamMode::Own),
        ));
    uses_record
        && (copy_result
            || scalar(&function.return_type)
            || function.return_type == Type::Bytes
            || record(&function.return_type))
        && function.params.iter().all(|parameter| {
            (parameter.mode == ParamMode::Value && scalar(&parameter.ty))
                || (parameter.mode == ParamMode::Own && parameter.ty == Type::Bytes)
                || (parameter.mode == ParamMode::Borrow
                    && matches!(parameter.ty, Type::Str | Type::SliceU8))
                || (matches!(parameter.mode, ParamMode::Own | ParamMode::Borrow)
                    && record(&parameter.ty))
        })
}
/// The two compiler outcomes an internal import may return while they own
/// `Bytes`. This is a shape only; `outcome_signature` decides admission.
pub(super) fn owned_byte_outcome(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
    if matches!(
        (name.as_str(), arguments.as_slice()),
        ("Option", [Type::Bytes]) | ("Result", [Type::Bytes, Type::I64])
    ))
}
/// Admit an owned outcome result over Copy scalars, `own Bytes`, borrowed byte
/// or text views, and directly imported byte records. The result owns its
/// payload, so no borrowed parameter can escape through it.
fn outcome_signature(
    caller: &Program,
    target: &AuthoredDeclaration<'_>,
    function: &Function,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
) -> bool {
    let Type::Named { name, .. } = &function.return_type else {
        return false;
    };
    target.explicit
        && function.explicit_id
        && function.type_parameters.is_empty()
        && function.yields.is_none()
        && function.follows.is_none()
        // An authored type of the same name is not the compiler outcome.
        && resolve_type_id(target.module, name, programs).is_none()
        && resolve_type_id(&caller.module, name, programs).is_none()
        && function
            .params
            .iter()
            .all(|parameter| match (parameter.mode, &parameter.ty) {
                (ParamMode::Value, ty) => scalar(ty),
                (ParamMode::Own, Type::Bytes)
                | (ParamMode::Borrow, Type::Str | Type::SliceU8) => true,
                (ParamMode::Own | ParamMode::Borrow, ty) => {
                    record_slot(target.module, ty, caller, authored, programs)
                }
                _ => false,
            })
}
pub(super) fn text_record_import(
    caller: &Program,
    target: &AuthoredDeclaration<'_>,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
) -> bool {
    text_collections::record_import(caller, target, authored, programs)
}
/// A closed variant is a Copy result when it carries only its case tag or, for
/// calls that only borrow owned records, direct Copy scalar case fields. Keep
/// the direct type-import requirement and exclude every other payload,
/// including nested, owned and borrowed ones, from this function-import lane.
fn copy_variant_result(
    module: &str,
    ty: &Type,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    scalar_payloads: bool,
) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    if !arguments.is_empty() {
        return false;
    }
    let Some(id) = resolve_type_id(module, name, programs) else {
        return false;
    };
    let Some(target) = authored.get(id.as_str()) else {
        return false;
    };
    let Some(TypeDeclaration {
        kind: TypeDeclarationKind::Variant { cases },
        type_parameters,
        ..
    }) = target.ty
    else {
        return false;
    };
    !cases.is_empty()
        && type_parameters.is_empty()
        && cases
            .iter()
            .flat_map(|case| &case.fields)
            .all(|field| scalar_payloads && scalar(&field.ty))
        && signature_type_is_admitted(module, ty, caller, authored, programs, &mut BTreeSet::new())
}
fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Char
            | Type::F32
            | Type::F64
            | Type::Bool
    )
}
#[cfg(test)]
thread_local! {
    static LEGACY_RECORD_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(in crate::workspace_graph) fn with_legacy_record_scans<T>(
    operation: impl FnOnce() -> T,
) -> (T, usize) {
    LEGACY_RECORD_SCANS.with(|count| {
        let previous = count.replace(0);
        let result = operation();
        let observed = count.replace(previous);
        (result, observed)
    })
}

fn record_slot(
    module: &str,
    ty: &Type,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
) -> bool {
    record_kind(module, ty, caller, authored, programs) == Some(true)
}
fn record_kind(
    module: &str,
    ty: &Type,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
) -> Option<bool> {
    #[cfg(test)]
    LEGACY_RECORD_SCANS.with(|count| count.set(count.get().checked_add(1).unwrap()));
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    if !arguments.is_empty() {
        return None;
    }
    let id = resolve_type_id(module, name, programs)?;
    let target = authored.get(id.as_str())?;
    let declaration = target.ty?;
    let owns_bytes = record_shape(
        target.module,
        declaration,
        authored,
        programs,
        &mut BTreeSet::new(),
        &mut BTreeMap::new(),
    )?;
    signature_type_is_admitted(module, ty, caller, authored, programs, &mut BTreeSet::new())
        .then_some(owns_bytes)
}
/// Re-derive the complete explicit record closure. No resources, views, generic
/// substitutions, variants, classes, or callable storage enter this lane.
fn record_shape(
    module: &str,
    declaration: &TypeDeclaration,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    visiting: &mut BTreeSet<String>,
    memo: &mut BTreeMap<String, bool>,
) -> Option<bool> {
    if let Some(result) = memo.get(&declaration.stable_id) {
        return Some(*result);
    }
    if visiting.len() >= MAX_CHECKED_VALUE_DEPTH {
        return None;
    }
    if !declaration.explicit_id
        || !declaration.type_parameters.is_empty()
        || !visiting.insert(declaration.stable_id.clone())
    {
        return None;
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    let mut owns_bytes = false;
    for field in fields {
        if field.ty == Type::Bytes {
            owns_bytes = true;
        } else if !scalar(&field.ty) {
            let Type::Named { name, arguments } = &field.ty else {
                return None;
            };
            if !arguments.is_empty() {
                return None;
            }
            let id = resolve_type_id(module, name, programs)?;
            let target = authored.get(id.as_str())?;
            owns_bytes |= record_shape(
                target.module,
                target.ty?,
                authored,
                programs,
                visiting,
                memo,
            )?;
        }
    }
    visiting.remove(&declaration.stable_id);
    memo.insert(declaration.stable_id.clone(), owns_bytes);
    Some(owns_bytes)
}

/// Diagnose the first absent nominal signature identity from authenticated
/// declarations. This is help only: it grants no import or type authority.
fn missing_signature_import(
    module: &str,
    ty: &Type,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    visiting: &mut BTreeSet<String>,
) -> Option<String> {
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    if visiting.len() >= MAX_CHECKED_VALUE_DEPTH {
        return None;
    }
    // Diagnostic discovery only: the existing admission route independently
    // authenticates the builtin vector and its declared element layout.
    // A authored nominal shadow or another generic never supplies this hint.
    if name == "Vec"
        && arguments.len() == 1
        && resolve_type_id(module, name, programs).is_none()
        && matches!(&arguments[0], Type::Named { arguments, .. } if arguments.is_empty())
    {
        return missing_signature_import(
            module,
            &arguments[0],
            caller,
            authored,
            programs,
            visiting,
        );
    }
    if !arguments.is_empty() {
        return None;
    }
    let id = resolve_type_id(module, name, programs)?;
    if !visiting.insert(id.clone()) {
        return None;
    }
    let target = authored.get(id.as_str())?;
    let declaration = target.ty?;
    if !target.explicit || !declaration.explicit_id {
        return None;
    }
    if !caller
        .module_uses
        .iter()
        .any(|item| item.kind == ModuleUseKind::Type && item.persistent_id == id)
    {
        return Some(crate::bounded_output::budgeted_format(format_args!(
            "missing direct nominal type import: use type @id(\"{id}\") from {} as {};",
            target.module, declaration.name
        )));
    }
    let mut inspect = |field: &crate::ast::FieldDeclaration| {
        missing_signature_import(
            target.module,
            &field.ty,
            caller,
            authored,
            programs,
            visiting,
        )
    };
    match &declaration.kind {
        TypeDeclarationKind::Record { fields } => fields.iter().find_map(&mut inspect),
        TypeDeclarationKind::Variant { cases } => cases
            .iter()
            .flat_map(|case| &case.fields)
            .find_map(&mut inspect),
        // An importer also names the class that an imported class extends.
        TypeDeclarationKind::Class { fields, .. } => {
            fields.iter().find_map(&mut inspect).or_else(|| {
                missing_signature_import(
                    target.module,
                    declaration.extends.as_ref()?,
                    caller,
                    authored,
                    programs,
                    visiting,
                )
            })
        }
        TypeDeclarationKind::Resource { .. } => None,
    }
}

pub(super) fn type_refusal(
    caller: &Program,
    module_use: &ModuleUse,
    target: &AuthoredDeclaration<'_>,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
) -> Result<(), Vec<Diagnostic>> {
    let diagnostic = use_error(
        caller,
        module_use,
        "type target must be an admitted nongeneric value type or flat generic record template without borrowed or nested storage",
    );
    let declaration = target.ty.expect("type target carries a type");
    let ty = Type::Named {
        name: declaration.name.clone(),
        arguments: Vec::new(),
    };
    let diagnostic = match missing_signature_import(
        target.module,
        &ty,
        caller,
        authored,
        programs,
        &mut BTreeSet::new(),
    ) {
        Some(help) => diagnostic.with_help(help),
        None => match &declaration.kind {
            TypeDeclarationKind::Record { fields } => {
                match crate::source_verify::sealed_import_help(fields) {
                    Some(help) => diagnostic.with_help(help),
                    None => diagnostic,
                }
            }
            _ => diagnostic,
        },
    };
    Err(vec![diagnostic])
}

// Closed internal Reader inspections retain a scalar result; no view or owner
// can escape through this signature. The defining body is verified separately.
fn reader_inspection_signature(function: &Function) -> bool {
    function.type_parameters.is_empty()
        && function.effects.is_empty()
        && function.yields.is_none()
        && function.follows.is_none()
        && matches!(function.params.as_slice(), [param] if param.mode == ParamMode::Borrow && crate::stdin_stream_ops::ast_is_reader(&param.ty))
        && matches!(
            function.return_type,
            Type::I64
                | Type::I32
                | Type::Char
                | Type::U8
                | Type::Usize
                | Type::F32
                | Type::F64
                | Type::Bool
        )
}

pub(super) fn validate_imported_function<'a>(
    caller: &Program,
    module_use: &ModuleUse,
    target: &AuthoredDeclaration<'_>,
    authored: &'a BTreeMap<&'a str, AuthoredDeclaration<'a>>,
    programs: &'a [Program],
    layouts: &mut Option<expected_projection::private_layout::LayoutClosure<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    validate_imported_function_with_registry(
        caller, module_use, target, authored, programs, layouts, None,
    )
}
pub(super) fn validate_imported_function_with_registry<'a>(
    caller: &Program,
    module_use: &ModuleUse,
    target: &AuthoredDeclaration<'_>,
    authored: &'a BTreeMap<&'a str, AuthoredDeclaration<'a>>,
    programs: &'a [Program],
    layouts: &mut Option<expected_projection::private_layout::LayoutClosure<'a>>,
    registry: Option<&expected_projection::private_layout::registry::LayoutRegistry<'_>>,
) -> Result<(), Vec<Diagnostic>> {
    let held;
    if registry.is_none() && layouts.is_none() {
        *layouts = Some(expected_projection::private_layout::LayoutClosure::derive(
            caller, authored, programs,
        )?);
    }
    let layout = if let Some(registry) = registry {
        held = registry.get(caller, authored, programs)?;
        &*held
    } else {
        layouts.as_ref().expect("initialized caller layout")
    };
    let function = target.function.expect("function target carries a function");
    let copied_body = programs
        .iter()
        .find(|program| program.module == target.module)
        .is_some_and(|provider| generic_function_import::admitted(caller, provider, function));
    if crate::stdin_stream_ops::ast_forward_signature(function)
        || reader_inspection_signature(function)
        || copied_body
        || admitted_with_layout(caller, target, authored, programs, layout)
    {
        return Ok(());
    }
    if expected_projection::byte_writer_import_authorized(
        function,
        target.module,
        authored,
        programs,
    )? {
        return Ok(());
    }
    let byte_parameter = package::admitted_byte_parameter;
    let borrowed_copy_vec_parameter = |param: &crate::ast::Param| {
        param.mode == ParamMode::Borrow && crate::vec_ops::ast_copy_vec(&param.ty)
    };
    let has_byte_parameter = function.params.iter().any(byte_parameter);
    let scalar_return = matches!(
        function.return_type,
        Type::I64
            | Type::I32
            | Type::Char
            | Type::U8
            | Type::Usize
            | Type::F32
            | Type::F64
            | Type::Bool
    );
    let refusal = |message: &str, scalar_help: bool| {
        let diagnostic = use_error(caller, module_use, message);
        let mut visiting = BTreeSet::new();
        let missing = function
            .params
            .iter()
            .map(|parameter| &parameter.ty)
            .chain(std::iter::once(&function.return_type))
            .find_map(|ty| {
                missing_signature_import(
                    target.module,
                    ty,
                    caller,
                    authored,
                    programs,
                    &mut visiting,
                )
            });
        if let Some(help) = missing {
            diagnostic.with_help(help)
        } else if !function.type_parameters.is_empty() {
            diagnostic.with_help(GENERIC_FUNCTION_HELP)
        } else if scalar_help {
            diagnostic.with_help(PROJECT_SIGNATURE_HELP)
        } else {
            diagnostic.with_help(package::import_help())
        }
    };
    if !function.type_parameters.is_empty()
        || function.params.iter().any(|param| {
            param.mode != ParamMode::Value
                && !byte_parameter(param)
                && !borrowed_copy_vec_parameter(param)
                && !(param.mode == ParamMode::Borrow && param.ty == Type::Str)
        })
        || (has_byte_parameter && !scalar_return)
    {
        let reason = if !function.type_parameters.is_empty() {
            "it is generic".to_owned()
        } else if let Some(param) = function.params.iter().find(|param| {
            param.mode != ParamMode::Value
                && !byte_parameter(param)
                && !borrowed_copy_vec_parameter(param)
                && !(param.mode == ParamMode::Borrow && param.ty == Type::Str)
        }) {
            format!("its parameter is `{}`", parameter_text(param))
        } else {
            "it takes bytes and does not return a scalar".to_owned()
        };
        return Err(vec![refusal(
            &format!(
                "function `{}` cannot be imported here: {reason}",
                function.name
            ),
            false,
        )]);
    }
    for param in &function.params {
        if byte_parameter(param) || borrowed_copy_vec_parameter(param) {
            continue;
        }
        if !signature_type_is_admitted(
            target.module,
            &param.ty,
            caller,
            authored,
            programs,
            &mut BTreeSet::new(),
        ) {
            return Err(vec![refusal(
                &format!(
                    "function `{}` cannot be imported here: its parameter is `{}`",
                    function.name,
                    parameter_text(param)
                ),
                true,
            )]);
        }
    }
    let ty = &function.return_type;
    {
        if !signature_type_is_admitted(
            target.module,
            ty,
            caller,
            authored,
            programs,
            &mut BTreeSet::new(),
        ) {
            let mut returned = String::new();
            crate::format::write_type(&mut returned, ty);
            return Err(vec![refusal(
                &format!(
                    "function `{}` cannot be imported here: it returns `{returned}`",
                    function.name
                ),
                true,
            )]);
        }
    }
    Ok(())
}

/// `x: own Bytes`, as the source writes it.
fn parameter_text(param: &crate::ast::Param) -> String {
    let mut text = format!("{}: {}", param.name, param.mode.source_prefix());
    crate::format::write_type(&mut text, &param.ty);
    text
}

#[cfg(test)]
mod tests;
