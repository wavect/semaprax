//! `for name in names { body }` over a `Vec<string>`: parse-level sugar for the
//! indexed loop that reads each element as a `str` view.
//!
//! ```text
//! let mut _if1 = 0usize;
//! let _if2 = vec_len<string>(names);
//! while _if1 < _if2 {
//!     let name = vec_str_at(names, _if1);
//!     _if1 = _if1 + 1usize;
//!     body
//! }
//! ```
//!
//! A body that assigns `names`, as `names.push(x);` and `names.sort();` do, is
//! `SPX-T284`, as in a loop over scalars.
//!
//! Only a name that the source declares as `Vec<string>` qualifies. Any other
//! source stays an ordinary traversal with its own diagnostic.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::vec_ops::string_slot::NAME as STR_AT;

use super::{for_loop::binary, Parser};

/// Whether `values` is a name the source declares as `Vec<string>`.
pub(super) fn admits(parser: &Parser, values: &Expr) -> bool {
    matches!(&values.kind, ExprKind::Var(name)
        if parser.strings.element(name, parser.cursor) == Some(&Type::String))
}

pub(super) fn parse(
    parser: &mut Parser,
    statements: &mut Vec<Statement>,
    start: Span,
    (item, item_span): (String, Span),
    names: Expr,
) -> Result<(), Diagnostic> {
    let counter = parser.discard_name();
    let limit = parser.discard_name();
    parser.declare_parameters(std::iter::once((item.as_str(), &Type::Str)));
    let mut body = parser.loop_body("`for` body")?;
    parser.refuse_changed(&body, &names)?;
    let span = start.merge(body.span);
    let at = |kind| Expr {
        kind,
        span: names.span,
    };
    let var = |name: &str| at(ExprKind::Var(name.to_owned()));
    let call = |name: &str, type_arguments, args| {
        at(ExprKind::Call {
            name: name.to_owned(),
            type_arguments,
            args,
        })
    };
    let bind = |name: &str, name_span, mutable, value| Statement::Let {
        syntax: LetSyntax::RangeFor,
        name: name.to_owned(),
        name_span,
        mutable,
        declared: None,
        value,
        span,
    };
    let ExprKind::Block {
        statements: items, ..
    } = &mut body.kind
    else {
        unreachable!("loop bodies always parse as blocks");
    };
    let element = call(STR_AT, Vec::new(), vec![names.clone(), var(&counter)]);
    let advance = Statement::Assign {
        name: counter.clone(),
        name_span: names.span,
        field: None,
        value: binary(BinaryOp::Add, var(&counter), at(ExprKind::Usize(1))),
        span,
    };
    items.splice(0..0, [bind(&item, item_span, false, element), advance]);
    let length = call(
        crate::vec_ops::LEN_NAME,
        vec![Type::String],
        vec![names.clone()],
    );
    statements.push(bind(&counter, names.span, true, at(ExprKind::Usize(0))));
    statements.push(bind(&limit, names.span, false, length));
    statements.push(Statement::While {
        condition: Box::new(binary(BinaryOp::Lt, var(&counter), var(&limit))),
        body: Box::new(body),
        span,
    });
    Ok(())
}
