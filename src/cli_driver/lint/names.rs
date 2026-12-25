//! SPX-LINT022: a name in a pattern that looks like a comparison with a
//! constant, or a local that has the name of a constant. Both only bind.
//!
//! The parser refuses the constants of the same file (`SPX-P106`). A constant
//! of another module arrives as a function without parameters, so only the
//! checked declarations show it.
use super::unread::Functions;
use super::{Advice, Program, Rule};
use semaprax::ast::{
    Expr, ExprKind, MatchPattern, ModuleUseKind, RecordMatchFieldPattern, RecordMatchPatternField,
    Span, Statement,
};
use std::collections::BTreeSet;

pub(super) fn collect(program: &Program, functions: &Functions<'_>, found: &mut Vec<Advice>) {
    let own = program.functions.iter();
    let own = own.filter(|f| f.params.is_empty()).map(|f| f.name.as_str());
    let uses = program.module_uses.iter();
    let imported = uses
        .filter(|item| {
            item.kind == ModuleUseKind::Function && functions.takes_nothing(&item.persistent_id)
        })
        .map(|item| item.alias.as_str());
    let values: BTreeSet<&str> = own.chain(imported).filter(|name| *name != "main").collect();
    if values.is_empty() {
        return;
    }
    let mut add = |name: &str, span: Span, pattern: bool| {
        // `let total = total();` is ordinary; a second `LIMIT` is not.
        if !values.contains(name) || !(pattern || constant_spelling(name)) {
            return;
        }
        let (message, help) = if pattern {
            (
                format!(
                    "`{name}` is a new name in this pattern, so it matches every value and does \
                     not compare with `{name}()`"
                ),
                format!("compare in a guard, `value if value == {name}() => …`, or rename it"),
            )
        } else {
            (
                format!("this local has the name of the constant `{name}()` but another value"),
                format!("rename the local, or call `{name}()` for the constant"),
            )
        };
        found.push(Advice {
            rule: Rule::Name,
            span,
            subject: name.to_owned(),
            message,
            help,
        });
    };
    for function in &program.functions {
        for param in &function.params {
            add(&param.name, param.span, false);
        }
        let clauses = function.requires.iter().chain(&function.ensures);
        for whole in clauses.chain([&function.body]) {
            whole.visit_all_nodes(&mut |expr: &Expr| match &expr.kind {
                ExprKind::Match { arms, .. } => {
                    for arm in arms {
                        pattern(&arm.pattern, &mut |name, span| add(name, span, true));
                    }
                }
                ExprKind::Block { statements, .. } => {
                    for statement in statements {
                        match statement {
                            Statement::Let {
                                name, name_span, ..
                            } => add(name, *name_span, false),
                            Statement::For {
                                item, item_span, ..
                            }
                            | Statement::ForBorrow {
                                item, item_span, ..
                            } => add(item, *item_span, false),
                            _ => {}
                        }
                    }
                }
                _ => {}
            });
        }
    }
}

/// `LIMIT` or `MAX_2`: no small letter and at least one capital.
fn constant_spelling(name: &str) -> bool {
    name.bytes().any(|byte| byte.is_ascii_uppercase())
        && !name.bytes().any(|byte| byte.is_ascii_lowercase())
}

/// The names a pattern binds. A field that binds its own name asks for the
/// field, so it cannot be meant as a comparison.
fn pattern(pattern: &MatchPattern, each: &mut impl FnMut(&str, Span)) {
    match pattern {
        MatchPattern::Binding { name, span } => each(name, *span),
        MatchPattern::Variant { fields, .. } => {
            for field in fields.iter().filter(|field| field.binding != field.name) {
                each(&field.binding, field.binding_span);
            }
        }
        MatchPattern::Record { fields, .. } => record(fields, each),
        MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } | MatchPattern::Or { .. } => {}
    }
}

fn record(fields: &[RecordMatchPatternField], each: &mut impl FnMut(&str, Span)) {
    let mut open = vec![fields];
    while let Some(fields) = open.pop() {
        for field in fields {
            match &field.pattern {
                RecordMatchFieldPattern::Binding { name, span } if *name != field.name => {
                    each(name, *span)
                }
                RecordMatchFieldPattern::Record { fields, .. } => open.push(fields),
                _ => {}
            }
        }
    }
}
