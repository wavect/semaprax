//! Methods of a list that has no name (#3058): a list written in place, a list
//! in a field, and a list read through `iter()`.
//!
//! ```text
//! [3, 1].contains(3)        { let list = [3, 1]; vec_index_of_i64(list, 3) >= 0 }
//! row.scores.sum()          vec_sum_i64(row.scores)
//! v.iter().sum()            v.sum()
//! v.iter().count()          v.len()
//! v.iter().max()            if vec_len<i64>(v) == 0usize { Option<i64>::None {} }
//!                           else { Option<i64>::Some { value: vec_max_i64(v) } }
//! ```
//!
//! `v.max()` requires an element and gives it. After `iter()` the largest
//! element is an `Option`, as in the language the spelling comes from, so an
//! empty list is `None` and `.unwrap_or(0)` reads it.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Type};
use crate::vec_ops::LEN_NAME;

use super::super::list_syntax::vec_element;
use super::super::prelude_constructor::positional;
use super::super::text_spellings::{lists, statistics, At};
use super::super::Parser;
use super::{call, named};

/// What reads a list as the list.
const VIEWS: [&str; 4] = ["iter", "into_iter", "copied", "cloned"];

/// The provided function that is `method` of a list of `element`, or `""` for
/// its length. `viewed` after `iter()`.
fn function(method: &str, count: usize, element: &Type, viewed: bool) -> Option<&'static str> {
    match (method, count) {
        ("len" | "is_empty", 0) if !viewed => Some(""),
        ("count", 0) if viewed => Some(""),
        ("contains" | "index_of", 1) => lists::index_of(element),
        ("sum", 0) => lists::sum(element),
        ("min" | "max", 0) => statistics::named(method, 0, element),
        _ => None,
    }
}

/// The `Option<T>` that both branches of an `if` construct: `if empty {
/// Option<T>::None {} } else { Option<T>::Some { value: … } }`.
pub(in crate::parser) fn optional(value: &Expr) -> Option<Type> {
    let built = |branch: &Expr| {
        let mut branch = branch;
        while let ExprKind::Block { statements, tail } = &branch.kind {
            if !statements.is_empty() {
                return None;
            }
            branch = tail;
        }
        match &branch.kind {
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } if type_name == "Option" && type_arguments.len() == 1 => Some(Type::Named {
                name: type_name.clone(),
                arguments: type_arguments.clone(),
            }),
            _ => None,
        }
    };
    match &value.kind {
        ExprKind::Block { tail, .. } => optional(tail),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            let ty = built(then_branch)?;
            (built(else_branch)? == ty).then_some(ty)
        }
        _ => None,
    }
}

impl Parser {
    /// `receiver.method(args)` where the receiver is a list written in place,
    /// a list in a field or a list behind `iter()`, or `None` for every other
    /// receiver.
    pub(super) fn in_place_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        let mut list = receiver;
        let mut viewed = false;
        while let ExprKind::MethodCall {
            receiver: inner,
            method: view,
            type_arguments,
            args: none,
            ..
        } = &list.kind
        {
            if !VIEWS.contains(&view.as_str()) || !none.is_empty() || !type_arguments.is_empty() {
                return None;
            }
            list = inner.as_ref();
            viewed = true;
        }
        let literal = matches!(list.kind, ExprKind::VecConstructor { .. });
        let field = matches!(list.kind, ExprKind::Project { .. });
        // A named list has its methods; so has the length of a field.
        let known = (named(list) || field && matches!(method, "len" | "is_empty")) && !viewed;
        if known || !(literal || field || named(list)) {
            return None;
        }
        let element = if field {
            vec_element(&self.field_list(list)?)?.clone()
        } else {
            self.list_element(list)?
        };
        let name = function(method, args.len(), &element, viewed)?;
        if !name.is_empty() {
            self.strings.text_methods.read(name, span);
        }
        let at = At(span);
        if !literal {
            return Some(ended(
                at,
                list.clone(),
                name,
                method,
                args,
                &element,
                viewed,
            ));
        }
        // The list is made once, under a name that the function borrows.
        let bound = self.discard_name();
        let value = ended(at, at.var(&bound), name, method, args, &element, viewed);
        Some(at.block(vec![at.bind(&bound, false, list.clone())], value))
    }
}

/// `method` of `list`, which is a name or a field.
fn ended(
    at: At,
    list: Expr,
    name: &str,
    method: &str,
    args: &[Expr],
    element: &Type,
    viewed: bool,
) -> Expr {
    let span = at.0;
    let length = |list: Expr| call(LEN_NAME, vec![element.clone()], vec![list], span);
    let empty = |list: Expr| at.binary(BinaryOp::Eq, length(list), at.at(ExprKind::Usize(0)));
    if name.is_empty() {
        return match method {
            "is_empty" => empty(list),
            _ => length(list),
        };
    }
    let mut values = vec![list.clone()];
    values.extend_from_slice(args);
    let found = call(name, Vec::new(), values, span);
    match method {
        "contains" => at.binary(BinaryOp::Ge, found, at.int(0)),
        "min" | "max" if viewed => {
            let option = |case_name: &str, fields| {
                at.at(ExprKind::ConstructVariant {
                    type_name: "Option".to_owned(),
                    type_span: span,
                    type_arguments: vec![element.clone()],
                    case_name: case_name.to_owned(),
                    case_span: span,
                    fields,
                })
            };
            let some = option("Some", vec![positional("value", found)]);
            at.choose(empty(list), option("None", Vec::new()), some)
        }
        _ => found,
    }
}
