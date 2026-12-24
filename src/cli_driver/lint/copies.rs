//! A loop that copies the whole of one text in every pass.
//!
//! `string_find(view, ",", start)` reads an owned text, so the parser copies the
//! view first. When the view was declared outside the loop, every pass copies
//! the same text and the loop takes quadratic time. The program is correct.
use super::{location, Diagnostic, Location, Span};
use semaprax::ast::{
    Expr, ExprKind, MatchPattern, Program, RecordMatchFieldPattern, RecordMatchPatternField,
    Statement,
};
use std::collections::{BTreeMap, BTreeSet};

/// Operations that read their first operand in full or in part. `string_concat`
/// is absent, because its operands become part of the result.
const READS: [&str; 8] = [
    "string_compare",
    "string_contains",
    "string_find",
    "string_len_chars",
    "string_slice",
    "string_starts_with",
    "string_to_i64",
    "string_trim",
];

pub(super) struct Copy {
    pub(super) span: Span,
    operation: String,
    /// The name that is read. It owns the text or is a view of it.
    pub(super) name: String,
    owner: bool,
}

impl Copy {
    pub(super) fn warning(&self) -> Diagnostic {
        let Self {
            operation, name, ..
        } = self;
        let help = if self.owner {
            format!("pass the `string` itself: `{operation}({name}, …)`")
        } else {
            format!(
                "copy it once before the loop, `let text = string_from_str({name});`, and use \
                 `text` in the loop"
            )
        };
        Diagnostic::warning(
            "SPX-LINT011",
            format!("`{operation}` copies all of `{name}` in every pass of the loop"),
            self.span,
        )
        .with_help(help)
    }
}

/// The copied view in `operation(string_from_str(view), ..)`.
fn repeated(expression: &Expr) -> Option<Copy> {
    let ExprKind::Call { name, args, .. } = &expression.kind else {
        return None;
    };
    if !READS.contains(&name.as_str()) {
        return None;
    }
    let view = argument(args.first()?, "string_from_str")?;
    let (source, owner) = match argument(view, "string_as_str") {
        Some(owner) => (owner, true),
        None => (view, false),
    };
    let ExprKind::Var(read) = &source.kind else {
        return None;
    };
    // Its author did not write a generated name and cannot act on it.
    if semaprax::ast::expression_statement::is_generated_name(read) {
        return None;
    }
    Some(Copy {
        span: view.span,
        operation: name.clone(),
        name: read.clone(),
        owner,
    })
}

fn argument<'a>(value: &'a Expr, callee: &str) -> Option<&'a Expr> {
    match &value.kind {
        ExprKind::Call { name, args, .. } if name == callee => args.first(),
        _ => None,
    }
}

/// Names that a pass of the loop binds or assigns.
fn changed(expression: &Expr, names: &mut BTreeSet<String>) {
    expression.visit_all_nodes(&mut |expr| match &expr.kind {
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                if let Statement::Let { name, .. } | Statement::Assign { name, .. } = statement {
                    names.insert(name.clone());
                }
            }
        }
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                bound(&arm.pattern, names);
            }
        }
        ExprKind::Closure { params, .. } => {
            names.extend(params.iter().map(|param| param.name.clone()));
        }
        _ => {}
    });
}

fn bound(pattern: &MatchPattern, names: &mut BTreeSet<String>) {
    match pattern {
        MatchPattern::Binding { name, .. } => {
            names.insert(name.clone());
        }
        MatchPattern::Variant { fields, .. } => {
            names.extend(fields.iter().map(|field| field.binding.clone()));
        }
        MatchPattern::Record { fields, .. } => bound_fields(fields, names),
        MatchPattern::Or { alternatives, .. } => {
            for alternative in alternatives {
                bound(alternative, names);
            }
        }
        MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
    }
}

fn bound_fields(fields: &[RecordMatchPatternField], names: &mut BTreeSet<String>) {
    for field in fields {
        match &field.pattern {
            RecordMatchFieldPattern::Binding { name, .. } => {
                names.insert(name.clone());
            }
            RecordMatchFieldPattern::Record { fields, .. } => bound_fields(fields, names),
            RecordMatchFieldPattern::Wildcard { .. } => {}
        }
    }
}

pub(super) fn collect(program: &Program) -> BTreeMap<Location, Copy> {
    let mut copies = BTreeMap::new();
    for function in &program.functions {
        function.body.visit_all_nodes(&mut |expr| {
            let ExprKind::Block { statements, .. } = &expr.kind else {
                return;
            };
            for statement in statements {
                let Statement::While {
                    condition, body, ..
                } = statement
                else {
                    continue;
                };
                let mut names = BTreeSet::new();
                changed(condition, &mut names);
                changed(body, &mut names);
                for part in [condition, body] {
                    part.visit_all_nodes(&mut |expr| {
                        // Copying a `string` through its view is never needed,
                        // also when the loop changes that `string`.
                        if let Some(copy) = repeated(expr) {
                            if copy.owner || !names.contains(&copy.name) {
                                copies.insert(location(copy.span), copy);
                            }
                        }
                    });
                }
            }
        });
    }
    copies
}
