//! Reconstruct only a complete parser-minted scoped binding. The parser
//! chooses temporary names from identifiers in the *whole* file, so a
//! statement-local resemblance alone cannot justify hiding a name.
use crate::ast::{
    Expr, ExprKind, LetSyntax, ParamMode, Program, Span, Statement, Type, SCOPED_PAIR,
};

fn plain(name: &str) -> bool {
    !name.is_empty()
        && name != "_"
        && !name.starts_with("_if")
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn projection<'a>(
    statement: &'a Statement,
    temporary: &str,
    side: &str,
    source: Span,
) -> Option<(&'a str, Span)> {
    let Statement::Let {
        syntax: LetSyntax::Authored,
        name,
        name_span,
        mutable: false,
        declared: None,
        value,
        span,
    } = statement
    else {
        return None;
    };
    let ExprKind::Project {
        base,
        field,
        field_span,
    } = &value.kind
    else {
        return None;
    };
    (plain(name)
        && name_span == span
        && span.start.checked_add(name.len()) == Some(span.end)
        && value.span == source
        && *field_span == source
        && base.span == source
        && field == side
        && matches!(&base.kind, ExprKind::Var(root) if root == temporary))
    .then_some((name, *span))
}

pub(in super::super) fn binding(statements: &[Statement]) -> Option<(&str, &str, &Expr)> {
    let [Statement::Let {
        syntax: LetSyntax::ScopedPair(marker),
        name,
        name_span,
        mutable: false,
        declared: None,
        value,
        span,
    }, first, second, ..] = statements
    else {
        return None;
    };
    let ExprKind::ConstructRecord {
        type_name,
        type_span,
        type_arguments,
        fields,
    } = &value.kind
    else {
        return None;
    };
    let (a, left) = projection(first, name, "left", value.span)?;
    let (b, right) = projection(second, name, "right", value.span)?;
    (a != b
        && marker.matches(left.start, right.start)
        && span.start < left.start
        && left.end < right.start
        && right.end < value.span.start
        && value.span.end < span.end
        && *name_span == value.span
        && *type_span == value.span
        && type_name == SCOPED_PAIR
        && type_arguments.is_empty()
        && matches!(fields.as_slice(), [l, r] if l.name == "left" && r.name == "right"
            && value.span.start < l.span.start && l.span.end < r.span.start
            && r.span.end < value.span.end))
    .then_some((a, b, value))
}

// No nested declarations, hidden discards, name-bearing types or additional
// rewrites in this profile. Bound recursion even when handed an edited AST.
fn scalar(expr: &Expr, depth: usize) -> bool {
    if depth >= 32 {
        return false;
    }
    let child = |value: &Expr| scalar(value, depth + 1);
    match &expr.kind {
        ExprKind::Var(name) => plain(name),
        ExprKind::Int(_) | ExprKind::Bool(_) => true,
        ExprKind::Unary { value, .. } => child(value),
        ExprKind::Binary { left, right, .. } => child(left) && child(right),
        ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => child(condition) && child(then_branch) && child(else_branch),
        ExprKind::Block { statements, tail } => statements.is_empty() && child(tail),
        _ => false,
    }
}

fn calls(program: &Program, pair: &Expr) -> bool {
    let ExprKind::ConstructRecord { fields, .. } = &pair.kind else {
        return false;
    };
    fields.iter().all(|field| {
        let ExprKind::Call { name, args, type_arguments } = &field.value.kind else {
            return false;
        };
        field.span == field.value.span
            && field.name_span == field.span
            && type_arguments.is_empty()
            && matches!(args.as_slice(), [arg] if matches!(arg.kind, ExprKind::Int(_) | ExprKind::Var(_))
                && scalar(arg, 0))
            && program.functions.iter().any(|f| f.name == *name
                && f.params.len() == 1
                && matches!(&f.body.kind, ExprKind::Block { statements, .. } if statements.is_empty()))
    })
}

fn record(program: &Program) -> bool {
    let [ty] = program.types.as_slice() else {
        return false;
    };
    let crate::ast::TypeDeclarationKind::Record { fields } = &ty.kind else {
        return false;
    };
    ty.name == SCOPED_PAIR
        && ty.stable_id.strip_suffix(".scoped_pair") == Some(program.module.as_str())
        && ty.explicit_id
        && ty.name_span == ty.span
        && ty.extends.is_none()
        && ty.invariants.is_none()
        && ty.type_parameters.is_empty()
        && fields.len() == 2
        && fields.iter().zip(["left", "right"]).all(|(f, name)| {
            f.name == name
                && f.ty == Type::I64
                && f.explicit_id
                && f.span == ty.span
                && f.name_span == ty.span
                && f.stable_id.rsplit_once('.') == Some((ty.stable_id.as_str(), name))
        })
}

/// Require exactly the sequence the parser will generate after hiding these
/// temporaries. Any other possible use of the namespace keeps *all* names
/// explicit, including a reference introduced by a subsequent repair.
pub(in super::super) fn eligible(program: &Program) -> bool {
    if !record(program)
        || !program.module_uses.is_empty()
        || !program.permits.is_empty()
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
        || !program.module.split('.').all(plain)
        || program.functions.len() > 32
    {
        return false;
    }
    let mut ordinal = 0usize;
    for f in &program.functions {
        let ExprKind::Block { statements, tail } = &f.body.kind else {
            return false;
        };
        if !plain(&f.name)
            || f.name == "parallel"
            || crate::ast::loop_invariants::is_check(f)
            || f.follows.is_some()
            || f.yields.is_some()
            || !f.effects.is_empty()
            || !f.type_parameters.is_empty()
            || f.return_type != Type::I64
            || !f
                .params
                .iter()
                .all(|p| p.mode == ParamMode::Value && p.ty == Type::I64 && plain(&p.name))
            || !f.requires.iter().chain(&f.ensures).all(|e| scalar(e, 0))
            || !scalar(tail, 0)
        {
            return false;
        }
        let mut rest = statements.as_slice();
        while let Some(statement) = rest.first() {
            if let Some((_, _, value)) = binding(rest) {
                if ordinal == 0 && value.span != program.types[0].span {
                    return false;
                }
                ordinal += 1;
                let Some(digits) = statement.name().strip_prefix("_if") else {
                    return false;
                };
                if !digits.bytes().all(|b| b.is_ascii_digit())
                    || digits.starts_with('0')
                    || digits.parse::<usize>() != Ok(ordinal)
                    || !calls(program, value)
                {
                    return false;
                }
                rest = &rest[3..];
            } else if matches!(statement, Statement::Let {
                syntax: LetSyntax::Authored, name, mutable: false, declared: None, value, ..
            } if plain(name) && scalar(value, 0))
            {
                rest = &rest[1..];
            } else {
                return false;
            }
        }
    }
    ordinal != 0
}
