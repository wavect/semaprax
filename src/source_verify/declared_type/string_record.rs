//! Additive bounded String/Bytes record admission for private runtime values.
//! Schema-only records outside that executable profile retain SPX-T309.
use super::super::diagnostics::error;
use super::super::type_table::TypeTable;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Span, Type, TypeDeclaration, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;

thread_local! {
    static OWNED_INVARIANTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `verify` for a program whose resolution checks the invariants of records
/// that own a `string`: a single file. The linked workspace does not yet.
pub(in crate::source_verify) fn checking_owned_invariants<T>(verify: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OWNED_INVARIANTS.set(self.0);
        }
    }
    let _restore = Restore(OWNED_INVARIANTS.replace(true));
    verify()
}

pub(in crate::source_verify) fn runtime_admitted(root: &Type, types: &TypeTable<'_>) -> bool {
    admitted(root, types) || super::collection_record::admitted(root, types)
}

/// The first `string`-bearing field of a monomorphic authored record.
fn string_field<'a>(
    ty: &Type,
    types: &TypeTable<'a>,
) -> Option<(&'a str, &'a crate::ast::FieldDeclaration)> {
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    if !arguments.is_empty() {
        return None;
    }
    let declaration = types.declaration(name)?;
    if !declaration.type_parameters.is_empty() {
        return None;
    }
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    fields
        .iter()
        .find(|field| {
            types.contains_string(&field.ty)
                || crate::map_ops::ast_collection(&field.ty)
                || super::sealed_outcome::sealed(&field.ty)
        })
        .map(|field| (declaration.name.as_str(), field))
}

/// Push `SPX-T309` when `ty` is a string-bearing record used as `role`.
pub(in crate::source_verify) fn reject(
    program: &dyn ProgramSource,
    ty: &Type,
    role: &str,
    span: Span,
    types: &TypeTable<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    // A complete existing declaration refusal already owns this shape error.
    // Other roles, parameters and body checks continue through their owners.
    if crate::source_verify::declaration::record_shape::origin(program, types, ty, diagnostics)
        .is_some()
    {
        return true;
    }
    if runtime_admitted(ty, types) {
        return false;
    }
    let Some((record, field)) = string_field(ty, types) else {
        return false;
    };
    // A record that only its `requires` keeps out is told so.
    let blocked = match layout(ty, types) {
        // The clause itself is refused then (`SPX-C104`); one message is enough.
        Some(Some(TypeDeclaration {
            name,
            kind: TypeDeclarationKind::Record { fields },
            ..
        })) if program.types().iter().any(|item| item.name == *name)
            && crate::source_verify::record_invariants::owns_beyond_text(fields, types) =>
        {
            return true;
        }
        Some(Some(declaration)) => declaration
            .invariants()
            .first()
            .map(|clause| (declaration.name.as_str(), crate::format::expr(clause, 0))),
        _ => None,
    };
    // The record can be an appended private layout copy.
    let record = crate::source_verify::private_names::private_label(program, types, record)
        .unwrap_or_else(|| record.to_owned());
    if let Some((stating, clause)) = blocked {
        let stating = crate::source_verify::private_names::private_label(program, types, stating)
            .unwrap_or_else(|| stating.to_owned());
        diagnostics.push(
            error(
                program,
                "SPX-T309",
                format!(
                    "record `{stating}` states `requires {clause}`, which is not checked yet \
                     for a record that owns a `string`, so `{record}` cannot be {role} in \
                     executable code"
                ),
                span,
            )
            .with_help(format!(
                "remove the `requires` of `{stating}` and state the rule on the functions that \
                 take its values, or keep the `string` out of the record"
            )),
        );
        return true;
    }
    let owned = if super::sealed_outcome::sealed(&field.ty) {
        field.ty.to_string()
    } else {
        "string".to_owned()
    };
    let field = &field.name;
    diagnostics.push(
        error(
            program,
            "SPX-T309",
            format!(
                "record `{record}` carries `{owned}` field `{field}`; a string-bearing record \
                 cannot be {role} in executable code"
            ),
            span,
        )
        .with_help(format!(
            "pass the `{owned}` as its own parameter instead (`{field}: {owned}`) and keep \
             Copy fields in the record, or carry it in a variant case taken as `own`"
        )),
    );
    true
}

/// Additive runtime record admission, independent of the frozen Bytes ABI.
pub(in crate::source_verify) fn admitted(root: &Type, types: &TypeTable<'_>) -> bool {
    matches!(layout(root, types), Some(None))
}

/// Whether values of the declared record exist at run time, or would without the
/// `requires` that [`reject`] names where such a value is used.
pub(in crate::source_verify) fn has_layout(
    declaration: &TypeDeclaration,
    types: &TypeTable<'_>,
) -> bool {
    let root = Type::Named {
        name: declaration.name.clone(),
        arguments: Vec::new(),
    };
    layout(&root, types).is_some() || super::collection_record::admitted(&root, types)
}

/// `None` when `root` has no executable string-record layout, whatever it
/// states. Otherwise the first record in it whose `requires` keep it out.
fn layout<'t>(root: &Type, types: &TypeTable<'t>) -> Option<Option<&'t TypeDeclaration>> {
    if !matches!(root, Type::Named { .. }) {
        return None;
    }
    let mut blocked = None;
    enum Frame {
        Enter(Type, usize),
        Leave(String),
    }
    let mut pending = vec![Frame::Enter(root.clone(), 1)];
    let mut active = std::collections::HashSet::new();
    let mut fields = 0usize;
    let mut leaves = 0usize;
    let mut text = false;
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Enter(ty, _) if crate::map_ops::ast_collection(&ty) => {
                text = true;
                leaves += 1;
            }
            Frame::Enter(Type::String, _) => {
                text = true;
                leaves += 1;
            }
            Frame::Enter(Type::Bytes, _) => {
                leaves += 1;
            }
            Frame::Enter(ty, _) if super::sealed_outcome::sealed(&ty) => {
                text = true;
                leaves += 1;
            }
            Frame::Enter(ty, _) if crate::source_verify::variant_guards::copy_field(types, &ty) => {
            }
            Frame::Enter(
                Type::I64
                | Type::I32
                | Type::U8
                | Type::Usize
                | Type::Char
                | Type::F32
                | Type::F64
                | Type::Bool,
                _,
            ) => {}
            Frame::Enter(Type::Named { name, arguments }, depth) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH {
                    return None;
                }
                let Some(declaration) = types.declaration(&name) else {
                    return None;
                };
                if !arguments.is_empty() || !declaration.type_parameters.is_empty() {
                    return None;
                }
                // Checked where produced only when it is the value itself.
                if !declaration.invariants().is_empty()
                    && !(depth == 1
                        && OWNED_INVARIANTS.get()
                        && crate::hir::record_invariants::owned_checkable(declaration))
                {
                    blocked = blocked.or(Some(declaration));
                }
                let TypeDeclarationKind::Record { fields: declared } = &declaration.kind else {
                    return None;
                };
                if !active.insert(name.clone()) {
                    return None;
                }
                fields += declared.len();
                if fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return None;
                }
                pending.push(Frame::Leave(name));
                pending.extend(
                    declared
                        .iter()
                        .rev()
                        .map(|field| Frame::Enter(field.ty.clone(), depth + 1)),
                );
            }
            Frame::Leave(name) => {
                active.remove(&name);
            }
            Frame::Enter(_, _) => return None,
        }
        if leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
            return None;
        }
    }
    text.then_some(blocked)
}
