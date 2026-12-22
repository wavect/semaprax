//! Parsing `for ch in text { body }` into the normal form of
//! `crate::ast::text_for`.

use crate::ast::text_for::TextFor;
use crate::ast::{Expr, ExprKind, Span, Statement};
use crate::diagnostic::Diagnostic;

use super::string_plus::Text;
use super::Parser;

pub(super) fn parse(
    parser: &mut Parser,
    statements: &mut Vec<Statement>,
    start: Span,
    (item, item_span): (String, Span),
    source: Expr,
    text: Text,
) -> Result<(), Diagnostic> {
    let named = matches!(source.kind, ExprKind::Var(_));
    let owned = text == Text::Owned;
    let mut form = TextFor {
        item,
        item_span,
        source,
        owner: (owned && !named).then(|| parser.discard_name()),
        view: (owned || !named).then(|| parser.discard_name()),
        owned,
        limit: parser.discard_name(),
        offset: parser.discard_name(),
        span: start,
    };
    let mut body = parser.loop_body("`for` body")?;
    form.span = start.merge(body.span);
    let ExprKind::Block {
        statements: authored,
        ..
    } = &mut body.kind
    else {
        unreachable!("loop bodies always parse as blocks");
    };
    authored.splice(0..0, form.head());
    let mut items = form.prologue();
    items.push(Statement::While {
        condition: Box::new(form.condition()),
        body: Box::new(body),
        span: form.span,
    });
    if form.view.is_some() {
        statements.push(parser.lexical_scope(items, form.span));
    } else {
        statements.extend(items);
    }
    Ok(())
}
