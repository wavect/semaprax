//! An explicit pair of scoped calls lowers to an ordered Copy record.
//! The ordinary verifier still resolves and type-checks both calls.
use super::*;
use crate::ast::{Type, SCOPED_PAIR};
use std::collections::BTreeSet;

pub(super) const FIELDS: [&str; 2] = ["left", "right"];

fn leaf(function: &Function) -> bool {
    if !matches!(
        function.params.as_slice(),
        [Param {
            mode: ParamMode::Value,
            ty: Type::I64,
            ..
        }]
    ) || function.return_type != Type::I64
        || !function.effects.is_empty()
        || !function.type_parameters.is_empty()
        || function.yields.is_some()
        || function.follows.is_some()
    {
        return false;
    }
    let mut admitted = true;
    for root in function
        .requires
        .iter()
        .chain(&function.ensures)
        .chain([&function.body])
    {
        root.visit_all_nodes(&mut |expr| {
            admitted &= match &expr.kind {
                ExprKind::Int(_)
                | ExprKind::Bool(_)
                | ExprKind::Var(_)
                | ExprKind::Unary { .. }
                | ExprKind::Binary { .. }
                | ExprKind::If { .. } => true,
                ExprKind::Block { statements, .. } => statements.is_empty(),
                _ => false,
            };
        });
    }
    admitted
}

fn child(expr: &Expr, targets: &BTreeSet<String>) -> bool {
    let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &expr.kind
    else {
        return false;
    };
    targets.contains(name)
        && type_arguments.is_empty()
        && matches!(
            args.as_slice(),
            [Expr {
                kind: ExprKind::Int(_) | ExprKind::Var(_),
                ..
            }]
        )
}

fn rewrite(
    expr: &mut Expr,
    targets: &BTreeSet<String>,
    first: &mut Option<Span>,
) -> Result<(), Span> {
    if let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &mut expr.kind
    {
        if name == "parallel" {
            if !type_arguments.is_empty()
                || args.len() != 2
                || !args.iter().all(|arg| child(arg, targets))
            {
                return Err(expr.span);
            }
            first.get_or_insert(expr.span);
            expr.kind = ExprKind::ConstructRecord {
                type_name: SCOPED_PAIR.to_owned(),
                type_span: expr.span,
                type_arguments: Vec::new(),
                fields: FIELDS
                    .into_iter()
                    .zip(std::mem::take(args))
                    .map(|(name, value)| FieldInitializer {
                        name: name.to_owned(),
                        name_span: value.span,
                        span: value.span,
                        value,
                    })
                    .collect(),
            };
            return Ok(());
        }
    }
    let mut result = Ok(());
    super::inferred::each_child(expr, &mut |child| {
        if result.is_ok() {
            result = rewrite(child, targets, first);
        }
    });
    result
}

pub(super) fn imported(uses: &[ModuleUse]) -> bool {
    uses.iter()
        .any(|u| u.kind == ModuleUseKind::Function && u.alias == "parallel")
}

pub(super) fn lower(program: &mut Program, tokens: &[Token]) -> Result<(), Diagnostic> {
    let mut found = false;
    for token in tokens {
        if let TokenKind::Ident(name) = &token.kind {
            if name == SCOPED_PAIR {
                return Err(Diagnostic::error(
                    "SPX-P198",
                    "SpxScopedPair is reserved for parallel calls",
                    token.span,
                )
                .at_path(&program.path));
            }
            found |= name == "parallel";
        }
    }
    // Keep an imported function call intact for resolution by persistent ID.
    if !found
        || program.functions.iter().any(|f| f.name == "parallel")
        || imported(&program.module_uses)
    {
        return Ok(());
    }
    let targets = program
        .functions
        .iter()
        .filter(|f| leaf(f))
        .map(|f| f.name.clone())
        .collect();
    let mut first = None;
    for function in &mut program.functions {
        rewrite(&mut function.body, &targets, &mut first).map_err(|span| {
            Diagnostic::error("SPX-P198", "parallel needs two pure i64 leaf calls with one literal or variable each", span)
                .at_path(&program.path)
                .with_help("use parallel(f(x), g(y)) with two expression-only functions and read .left and .right")
        })?;
    }
    let Some(span) = first else { return Ok(()) };
    let stable_id = format!("{}.scoped_pair", program.module);
    program.types.push(TypeDeclaration {
        name: SCOPED_PAIR.to_owned(),
        explicit_id: true,
        name_span: span,
        span,
        type_parameters: Vec::new(),
        extends: None,
        invariants: None,
        kind: TypeDeclarationKind::Record {
            fields: FIELDS
                .into_iter()
                .map(|name| FieldDeclaration {
                    stable_id: format!("{stable_id}.{name}"),
                    explicit_id: true,
                    name: name.to_owned(),
                    name_span: span,
                    span,
                    ty: Type::I64,
                })
                .collect(),
        },
        stable_id,
    });
    Ok(())
}
