//! Items and expressions of the language itself. No source declares them, so
//! they have no rename site; the arguments and operands inside them may.
use super::*;
use crate::ast::loop_invariants;

/// An operation the compiler declares. The command operations include clock,
/// process, environment, file and network ones.
pub(crate) fn is_language_operation(id: &str) -> bool {
    crate::string_ops::by_id(id).is_some()
        || crate::str_ops::by_id(id).is_some()
        || crate::byte_ops::by_id(id).is_some()
        || crate::vec_ops::by_id(id).is_some()
        || crate::box_ops::by_id(id).is_some()
        || crate::map_ops::by_id(id).is_some()
        || crate::list_ops::by_id(id).is_some()
        || crate::iterator_ops::by_id(id).is_some()
        || crate::host_io_ops::by_id(id).is_some()
        || crate::command_io_ops::by_id(id).is_some()
        || crate::stdin_stream_ops::pure_by_id(id).is_some()
}

/// The place that an operation lends a view of. The bytes of a `string` are
/// one checked view, `str_as_bytes(string_as_str(place))`.
pub(super) fn viewed<'a>(
    id: &str,
    name: &str,
    type_arguments: &[Type],
    args: &'a [Expr],
) -> Option<&'a Expr> {
    use crate::byte_ops::{by_id, ByteOp};
    let expected = if id == crate::stdin_stream_ops::CHUNK_ID {
        "stdin_stream_chunk"
    } else {
        by_id(id)?.name()
    };
    let [place] = args else {
        return None;
    };
    if name != expected || !type_arguments.is_empty() {
        return None;
    }
    match &place.kind {
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if by_id(id) == Some(ByteOp::StrAsBytes)
            && name == ByteOp::StringAsStr.name()
            && type_arguments.is_empty() =>
        {
            let [place] = args.as_slice() else {
                return None;
            };
            Some(place)
        }
        _ => Some(place),
    }
}

pub(super) fn is_language_type(id: &str) -> bool {
    crate::map_ops::is_declaration(id)
        || id == crate::prelude::VEC_ID
        || id == crate::prelude::BOX_ID
        || matches!(
            id,
            crate::prelude::OPTION_ID
                | crate::prelude::RESULT_ID
                | crate::list_ops::LIST_ID
                | crate::list_ops::STEP_ID
                | crate::iterator_ops::ITER_ID
                | crate::iterator_ops::STEP_ID
                | crate::stdin_stream_ops::READER_ID
        )
}

pub(super) fn is_language_member(id: &str) -> bool {
    matches!(
        id,
        crate::prelude::OPTION_NONE_ID
            | crate::prelude::OPTION_SOME_ID
            | crate::prelude::OPTION_SOME_VALUE_ID
            | crate::prelude::RESULT_OK_ID
            | crate::prelude::RESULT_OK_VALUE_ID
            | crate::prelude::RESULT_ERR_ID
            | crate::prelude::RESULT_ERR_ERROR_ID
            | crate::list_ops::NIL_CASE_ID
            | crate::list_ops::CONS_CASE_ID
            | crate::list_ops::HEAD_ID
            | crate::list_ops::TAIL_ID
            | crate::iterator_ops::DONE_ID
            | crate::iterator_ops::YIELD_ID
            | crate::iterator_ops::ITEM_ID
            | crate::iterator_ops::REST_ID
    )
}

/// The occurrences in the arguments of a language form with its own checked
/// expression. Every other pair refuses the proof.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    program: &Program,
    source: &Expr,
    resolved: &hir::ResolvedExpr,
    tokens: &[crate::lexer::Token],
    owner: &str,
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Result<(), Vec<Diagnostic>> {
    if let ExprKind::Uint32(value) = &source.kind {
        return match &resolved.kind {
            hir::ResolvedExprKind::Uint32(word)
                if value == word
                    && resolved.ty == hir::ResolvedType::U32
                    && resolved.ownership == hir::OwnershipMode::Value =>
            {
                Ok(())
            }
            _ => Err(operation_sidecar_disagreement()),
        };
    }
    if let Some(result) = classes::collect(
        program,
        source,
        resolved,
        tokens,
        owner,
        declaration_index,
        import_index,
        declarations,
        imports,
    ) {
        return result;
    }
    if let Some(result) = functions::collect(
        program,
        source,
        resolved,
        tokens,
        owner,
        declaration_index,
        import_index,
        declarations,
        imports,
    ) {
        return result;
    }
    if let Some(value) = invariants::authored_value(source, resolved) {
        return collect_operation_expr_occurrences(
            program,
            source,
            value,
            tokens,
            owner,
            declaration_index,
            import_index,
            declarations,
            imports,
        );
    }
    if matches!(resolved.kind, hir::ResolvedExprKind::VecFieldRead { .. }) {
        return rows::field_read(
            program,
            source,
            resolved,
            tokens,
            owner,
            declaration_index,
            import_index,
            declarations,
            imports,
        );
    }
    // No name of a declaration is in the name of a row.
    if rows::is_row_name(source, resolved) {
        return Ok(());
    }
    let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &source.kind
    else {
        return Err(operation_sidecar_disagreement());
    };
    let (args, resolved_args) = match &resolved.kind {
        // The template is the first authored argument and a literal.
        hir::ResolvedExprKind::LiteralFormat {
            template,
            args: resolved_args,
        } if name == crate::literal_format::NAME => match args.split_first() {
            Some((first, rest)) if matches!(&first.kind, ExprKind::String(text) if text == template) => {
                (rest, resolved_args)
            }
            _ => return Err(operation_sidecar_disagreement()),
        },
        hir::ResolvedExprKind::HostCommandCall(call)
            if name == crate::command_io_ops::name(call.operation) =>
        {
            (args.as_slice(), &call.args)
        }
        _ => return Err(operation_sidecar_disagreement()),
    };
    if !type_arguments.is_empty() || args.len() != resolved_args.len() {
        return Err(operation_sidecar_disagreement());
    }
    for (argument, resolved_argument) in args.iter().zip(resolved_args) {
        collect_operation_expr_occurrences(
            program,
            argument,
            resolved_argument,
            tokens,
            owner,
            declaration_index,
            import_index,
            declarations,
            imports,
        )?;
    }
    Ok(())
}

/// The clause that the check of a loop invariant takes, as written and as
/// checked, when `source` is the call of one. Nothing is inside it for the
/// check at entry: the one after a pass has the same text.
#[allow(clippy::type_complexity)]
pub(super) fn invariant_clause<'a>(
    source: &'a Expr,
    resolved: &'a hir::ResolvedExpr,
) -> Option<Option<(&'a Expr, &'a hir::ResolvedExpr)>> {
    let (
        ExprKind::Call { args, .. },
        hir::ResolvedExprKind::Call {
            callee,
            args: resolved_args,
            ..
        },
    ) = (&source.kind, &resolved.kind)
    else {
        return None;
    };
    let check = loop_invariants::check(callee.as_str())?;
    Some(match check.step {
        loop_invariants::Step::Entry => None,
        loop_invariants::Step::Pass => args.first().zip(resolved_args.first()),
    })
}

#[test]
fn staged_u32_occurrence_requires_the_exact_word_type_and_ownership() {
    let program = crate::parse(
        r#"module words; @id("main") fn main()->i64 {0}"#,
        "words.spx",
    )
    .unwrap();
    // Reuse a real expression identity. Only the local occurrence relation
    // is under test here, independent of workspace entry-point admission.
    let mut resolved = hir::resolve(&program).unwrap().functions.remove(0).body;
    let source = Expr {
        kind: ExprKind::Uint32(u32::MAX),
        span: resolved.span,
    };
    let occurrences = |node: &hir::ResolvedExpr| {
        super::collect_operation_expr_occurrences(
            &program,
            &source,
            node,
            &[],
            "main",
            &BTreeMap::new(),
            &BTreeMap::new(),
            &mut [],
            &mut [],
        )
    };
    resolved.kind = hir::ResolvedExprKind::Uint32(u32::MAX);
    resolved.ty = hir::ResolvedType::U32;
    resolved.ownership = hir::OwnershipMode::Value;
    occurrences(&resolved).unwrap();
    for ty in [hir::ResolvedType::Usize, hir::ResolvedType::I32] {
        resolved.ty = ty;
        assert_eq!(occurrences(&resolved).unwrap_err()[0].code, "SPX-G173");
    }
    resolved.ty = hir::ResolvedType::U32;
    resolved.ownership = hir::OwnershipMode::Own;
    assert_eq!(occurrences(&resolved).unwrap_err()[0].code, "SPX-G173");
    resolved.ownership = hir::OwnershipMode::Value;
    resolved.kind = hir::ResolvedExprKind::Uint32(0);
    assert_eq!(occurrences(&resolved).unwrap_err()[0].code, "SPX-G173");
}
