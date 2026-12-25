//! Invariant clauses of a record. The checked module keeps them apart from
//! its functions, so their names are joined with the declaration itself: a
//! clause sees the fields by name, and the functions of the source.
use super::*;
use hir::{ResolvedExprKind as R, ResolvedStatement, ResolvedType};

type Checked<T> = Result<T, Vec<Diagnostic>>;

#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    program: &Program,
    record: &crate::ast::TypeDeclaration,
    fields: &[crate::ast::FieldDeclaration],
    tokens: &[crate::lexer::Token],
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Checked<()> {
    let owner = record.stable_id.as_str();
    let field = |name: &str| fields.iter().find(|field| field.name == name);
    let mut pending = record.invariants().iter().collect::<Vec<_>>();
    while let Some(clause) = pending.pop() {
        let (name, is_call) = match &clause.kind {
            ExprKind::Var(name) => (name, false),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() && field(name).is_none() => (name, true),
            ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::If { .. }
            | ExprKind::Bool(_)
            | ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_) => {
                clause.for_each_child(|child| pending.push(child));
                continue;
            }
            ExprKind::Block { statements, tail } if statements.is_empty() => {
                pending.push(tail);
                continue;
            }
            // A clause that binds a name or selects a member needs a type
            // that no checked expression gives here.
            _ => return Err(operation_sidecar_disagreement()),
        };
        clause.for_each_child(|child| pending.push(child));
        if let Some(field) = field(name) {
            push_member_operation_occurrence(
                program,
                &field.stable_id,
                clause.span,
                tokens,
                owner,
                None,
                declaration_index,
                declarations,
            )?;
            continue;
        }
        let Some(function) = function_id(program, name) else {
            // The checker knows every other name of a call: an operation.
            if is_call {
                continue;
            }
            return Err(operation_sidecar_disagreement());
        };
        let span = find_identifier_token(tokens, name, clause.span.start, clause.span.end)?;
        push_bound_operation_occurrence(
            program,
            function,
            ModuleUseKind::Function,
            span,
            Some(owner),
            declaration_index,
            import_index,
            declarations,
            imports,
        )?;
    }
    Ok(())
}

fn function_id<'a>(program: &'a Program, name: &str) -> Option<&'a str> {
    let local = program.functions.iter().find(|item| item.name == name);
    local.map(|item| item.stable_id.as_str()).or_else(|| {
        program
            .module_uses
            .iter()
            .find(|item| item.kind == ModuleUseKind::Function && item.alias == name)
            .map(|item| item.persistent_id.as_str())
    })
}

/// The checked form of the authored value inside the code that the compiler
/// adds for an invariant: `Name#check(value)` around a production, and a block
/// that checks the whole record before a field assignment.
pub(super) fn authored_value<'a>(
    source: &Expr,
    resolved: &'a hir::ResolvedExpr,
) -> Option<&'a hir::ResolvedExpr> {
    let hidden = |statement: &'a ResolvedStatement, name: &str| match statement {
        ResolvedStatement::Let { binding, value, .. } if binding.name == name => Some(value),
        _ => None,
    };
    match &resolved.kind {
        R::Call { callee, args, .. } => {
            let [value] = args.as_slice() else {
                return None;
            };
            let production = matches!(
                source.kind,
                ExprKind::ConstructRecord { .. } | ExprKind::UpdateRecord { .. }
            );
            let ResolvedType::Nominal { declaration, .. } = &value.ty else {
                return None;
            };
            (production && callee.as_str().strip_suffix("#check") == Some(declaration.as_str()))
                .then_some(value)
        }
        R::Block { statements, .. } => {
            let [value, record] = statements.as_slice() else {
                return None;
            };
            hidden(record, "#record")?;
            hidden(value, "#value")
        }
        _ => None,
    }
}
