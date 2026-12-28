//! `let (a, b) = line.split(",");` and `let [a, b] = values;`: a name for each
//! element of a list (`docs/TUPLES-V1.md`, names for a list).
//!
//! ```text
//! let (a, b) = t.split(",");   let _v: Vec<string> = string_split(t, ",");
//!                              let _c = list_fits_names(vec_len<string>(_v), 2usize);
//!                              let a = vec_str_at(_v, 0usize); let b = vec_str_at(_v, 1usize);
//! ```
//!
//! The list decides at run time how many elements it has, so another number is
//! a failure of the contract of `list_fits_names`, which names both numbers. A
//! named list is read in place, and a text is a view unless its name is `mut`.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::vec_ops::LEN_NAME;

use super::super::text_spellings::filled::FITS;
use super::super::Parser;
use super::Target;

impl Parser {
    /// The statements of one destructuring of the list `value`, whose elements
    /// are of the type `element`.
    pub(super) fn name_elements(
        &mut self,
        statements: &mut Vec<Statement>,
        span: Span,
        value: Expr,
        element: &Type,
        targets: Vec<Target>,
    ) -> Result<(), Diagnostic> {
        let at = value.span;
        let mut list = self.named_source(statements, value);
        if !matches!(list.kind, ExprKind::Var(_)) {
            // Only the written type shows the list, and it is evaluated once.
            list = self.bind(list, statements);
            if let Some(Statement::Let { declared, .. }) = statements.last_mut() {
                *declared = Some(Type::Named {
                    name: "Vec".to_owned(),
                    arguments: vec![element.clone()],
                });
            }
        }
        let node = |kind| Expr { kind, span: at };
        let position = |index: usize| node(ExprKind::Usize(index as u64));
        let call = |name: &str, type_arguments, args| {
            node(ExprKind::Call {
                name: name.to_owned(),
                type_arguments,
                args,
            })
        };
        let length = call(LEN_NAME, vec![element.clone()], vec![list.clone()]);
        let fits = call(FITS, Vec::new(), vec![length, position(targets.len())]);
        self.strings.text_methods.read(FITS, span);
        self.bind(fits, statements);
        for (index, target) in targets.into_iter().enumerate() {
            if target.name == "_" {
                continue;
            }
            let view = !target.mutable && *element == Type::String;
            let read = |taken| self.element_at(&list, element, position(index), taken, at);
            let Some(read) = read(!view).or_else(|| read(true)) else {
                return Err(Diagnostic::error(
                    "SPX-P106",
                    format!("names do not read the elements of a `Vec<{element}>`"),
                    at,
                )
                .at_path(&self.path)
                .with_help("visit the list: `for item in items { … }`"));
            };
            let ty = if view { Type::Str } else { element.clone() };
            self.declare_type(&target.name, Some(ty));
            statements.push(Statement::Let {
                syntax: LetSyntax::Authored,
                name: target.name,
                name_span: target.span,
                mutable: target.mutable,
                declared: None,
                value: read,
                span: target.span,
            });
        }
        Ok(())
    }

    /// `let [a, b] = value;` where the source shows no list.
    pub(super) fn names_without_list(&self, value: &Expr) -> Diagnostic {
        Diagnostic::error(
            "SPX-P106",
            "`let [a, b]` names the elements of a list, and the source does not show one",
            value.span,
        )
        .at_path(&self.path)
        .with_help(
            "declare the list first: `let parts: Vec<string> = …;` and then `let [a, b] = parts;`; \
             the elements of a tuple are `let (a, b) = pair;`",
        )
    }
}
