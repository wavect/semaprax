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

/// A copy the parser made because a text is given away and read again later
/// (`docs/STRING-PLUS-V1.md`): the whole call stands at the place of the name.
pub(super) struct Kept {
    pub(super) span: Span,
    pub(super) name: String,
    /// The function of the file that takes the text, and its parameter.
    callee: Option<(String, String)>,
}

impl Kept {
    pub(super) fn warning(&self) -> Diagnostic {
        let name = &self.name;
        let help = match &self.callee {
            Some((callee, parameter)) => format!(
                "if `{callee}` only reads the text, declare `{parameter}: borrow str`: the call \
                 `{callee}({name})` then lends the text and nothing is copied"
            ),
            None => format!(
                "the last use of `{name}` gives the text itself: give it away after the other \
                 reads, or keep the copy"
            ),
        };
        Diagnostic::warning(
            "SPX-LINT022",
            format!("`{name}` is copied here, because it is given away and read again later"),
            self.span,
        )
        .with_help(help)
    }
}

/// The name in `string_from_str(string_as_str(name))` that stands where the
/// source has only the name, or the field `owner.field` in that place.
fn kept_name(expression: &Expr) -> Option<String> {
    let owner = argument(argument(expression, "string_from_str")?, "string_as_str")?;
    let name = match &owner.kind {
        ExprKind::Var(name) => name.clone(),
        ExprKind::Project { base, field, .. } => match &base.kind {
            ExprKind::Var(owner) => format!("{owner}.{field}"),
            _ => return None,
        },
        _ => return None,
    };
    (expression.span.end - expression.span.start == name.len()
        && !semaprax::ast::expression_statement::is_generated_name(&name))
    .then_some(name)
}

pub(super) fn kept(program: &Program) -> BTreeMap<Location, Kept> {
    let mut found = BTreeMap::new();
    let mut add = |value: &Expr, callee: Option<(String, String)>| {
        if let Some(name) = kept_name(value) {
            found.insert(
                location(value.span),
                Kept {
                    span: value.span,
                    name,
                    callee,
                },
            );
        }
    };
    // A line that prints copies the name it is given (`parser/println.rs`),
    // with the same shape: that copy is no finding. It is the value of a
    // generated name, or a direct value of the sum or template that is.
    let mut printed = std::collections::BTreeSet::new();
    for function in &program.functions {
        function.body.visit_all_nodes(&mut |expr| {
            let ExprKind::Block { statements, .. } = &expr.kind else {
                return;
            };
            for statement in statements {
                let Statement::Let { name, value, .. } = statement else {
                    continue;
                };
                if !semaprax::ast::expression_statement::is_generated_name(name) {
                    continue;
                }
                // The line itself, the sum that ends it with a line feed and
                // the template in that sum: `string_concat(string_format("{}!",
                // copy), "\n")` for `println("{name}!")`.
                let mut pending = vec![value];
                while let Some(line) = pending.pop() {
                    match &line.kind {
                        ExprKind::Block { tail, .. } => pending.push(tail),
                        ExprKind::Call { name, args, .. }
                            if matches!(name.as_str(), "string_concat" | "string_format") =>
                        {
                            pending.extend(args);
                        }
                        _ if kept_name(line).is_some() => {
                            printed.insert(location(line.span));
                        }
                        _ => {}
                    }
                }
            }
        });
    }
    let mut add = |value: &Expr, callee: Option<(String, String)>| {
        if !printed.contains(&location(value.span)) {
            add(value, callee);
        }
    };
    for function in &program.functions {
        function.body.visit_all_nodes(&mut |expr| match &expr.kind {
            ExprKind::ConstructVariant { fields, .. } => {
                for field in fields {
                    add(&field.value, None);
                }
            }
            ExprKind::Call { name, args, .. } => {
                let mut declared = program.functions.iter().filter(|f| f.name == *name);
                let callee = declared.next().filter(|_| declared.next().is_none());
                for (index, value) in args.iter().enumerate() {
                    let parameter = callee
                        .and_then(|callee| callee.params.get(index))
                        .map(|parameter| (name.clone(), parameter.name.clone()));
                    add(value, parameter);
                }
            }
            ExprKind::ConstructRecord { fields, .. } => {
                for field in fields {
                    add(&field.value, None);
                }
            }
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    if let Statement::Let { value, .. } | Statement::Assign { value, .. } =
                        statement
                    {
                        add(value, None);
                    }
                }
            }
            _ => {}
        });
    }
    found
}
