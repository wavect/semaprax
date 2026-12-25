//! The key form for a sort that was given a comparison function, a field that
//! the record lacks, or no text at all. The key is the field that the
//! function reads, in its order, where it is one comparison.

use crate::ast::program_source::ProgramSource;
use crate::ast::{BinaryOp, Expr, ExprKind, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::vec_ops::sort_keys::NAME;

const METHODS: [&str; 4] = ["sort_by", "sort_by_key", "sorted_by", "sortBy"];

/// The record a sort names, its selector and the vector it sorts.
struct Sort {
    record: Option<String>,
    selector: Option<Expr>,
    vector: String,
}

fn named(ty: Option<&Type>) -> Option<String> {
    match ty {
        Some(Type::Named { name, .. }) => Some(name.clone()),
        _ => None,
    }
}

fn sort(expression: &Expr) -> Option<Sort> {
    let (record, vector, selector) = match &expression.kind {
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == NAME => (named(type_arguments.first()), args.first()?, args.get(1)),
        ExprKind::MethodCall {
            receiver,
            method,
            args,
            ..
        } if METHODS.contains(&method.as_str()) => (None, receiver.as_ref(), args.first()),
        _ => return None,
    };
    Some(Sort {
        record: record.or_else(|| match &selector?.kind {
            ExprKind::Closure { params, .. } => named(params.first().map(|param| &param.ty)),
            _ => None,
        }),
        selector: selector.cloned(),
        vector: match &vector.kind {
            ExprKind::Var(name) => name.clone(),
            _ => "v".to_owned(),
        },
    })
}

/// The field that a comparison function reads first, and whether its order is
/// from large to small.
fn read(function: &Expr) -> Option<(String, bool)> {
    let ExprKind::Closure { params, body, .. } = &function.kind else {
        return None;
    };
    let mut value = body.as_ref();
    while let ExprKind::Block { statements, tail } = &value.kind {
        if !statements.is_empty() {
            break;
        }
        value = tail;
    }
    let side = |value: &Expr| match &value.kind {
        ExprKind::Project { base, field, .. } => match &base.kind {
            ExprKind::Var(name) => Some((name.clone(), field.clone())),
            _ => None,
        },
        _ => None,
    };
    if let ExprKind::Binary { op, left, .. } = &value.kind {
        if let Some((name, field)) = side(left) {
            let first = params.first().is_some_and(|param| param.name == name);
            let falls = matches!(op, BinaryOp::Gt | BinaryOp::Ge);
            return Some((field, falls == first));
        }
    }
    let mut found = None;
    value.visit_all_nodes(&mut |node| {
        if found.is_none() {
            found = side(node).map(|(_, field)| (field, false));
        }
    });
    found
}

fn help(program: &dyn ProgramSource, sort: &Sort, record: &str) -> Option<String> {
    let types = program.types();
    let declared = types.iter().find(|declared| declared.name == record)?;
    let TypeDeclarationKind::Record { fields } = &declared.kind else {
        return None;
    };
    let known = |name: &str| fields.iter().any(|field| field.name == name);
    let chosen = sort.selector.as_ref().and_then(read);
    let (key, falls) = chosen
        .filter(|(field, _)| known(field))
        .or_else(|| Some((fields.first()?.name.clone(), false)))?;
    let order = if falls { "desc" } else { "asc" };
    let vector = &sort.vector;
    let write = format!(
        "write `{vector}.sort_by(\"{key}:{order}\");` on a `let mut` name, which is `{vector} = \
         vec_sort_by<{record}>({vector}, \"{key}:{order}\");`"
    );
    let literal = matches!(
        sort.selector.as_ref().map(|value| &value.kind),
        Some(ExprKind::String(_))
    );
    let names: Vec<String> = (fields.iter())
        .map(|field| format!("`{}`", field.name))
        .collect();
    Some(format!(
        "{}{write}; each key is a field of `{record}` ({}) with `:asc` or `:desc`, and a comma \
         without a space divides up to eight of them",
        if literal {
            ""
        } else {
            "a sort takes no comparison function, only the fields to sort by: "
        },
        names.join(", ")
    ))
}

pub(super) fn settle(program: &dyn ProgramSource, diagnostics: &mut [Diagnostic]) {
    for row in diagnostics.iter_mut() {
        let refused = row.code == "SPX-T311" && row.help.is_none();
        let method = row.code == "SPX-T203"
            && METHODS
                .iter()
                .any(|name| row.message.starts_with(&format!("method `{name}` ")));
        let Some(span) = row.span.filter(|_| refused || method) else {
            continue;
        };
        let mut found = None;
        for function in program.functions().iter() {
            if function.span.start > span.start || function.span.end < span.end {
                continue;
            }
            function.body.visit_all_nodes(&mut |expression| {
                if expression.span.start <= span.start && span.end <= expression.span.end {
                    // The innermost one is read last.
                    found = sort(expression).or(found.take());
                }
            });
        }
        let Some(found) = found else {
            continue;
        };
        // The help of the method table names the element of the vector.
        let record = found.record.clone().or_else(|| {
            let help = row.help.as_deref()?;
            let (_, rest) = help.split_once("vec_sort_by<")?;
            Some(rest.split_once('>')?.0.to_owned())
        });
        if let Some(help) = record.and_then(|record| help(program, &found, &record)) {
            row.help = Some(help);
        }
    }
}
