//! A push that is certain to fail: `vec_push` onto a vector that a list
//! literal built and that nothing gave room (#3020).
//!
//! A list literal has room for its elements only, and `vec_push` fails with
//! `semaprax.vec.v1` code 1 when the capacity is used up. The statement
//! `v.push(x);` reserves room first where the element has a reserve that
//! every place admits (`parser::method_calls::growing_push`): a Copy scalar,
//! a `string`, or a record of scalars and texts. Every other push onto a
//! literal-built vector is the plain function, and the first one that runs
//! fails. Such a program is refused here with the form to write, so that it
//! does not verify and then fail.
//!
//! The rule is syntactic and certain: within one function, the only `let` of
//! the name is a `let mut` with a list literal, and every assignment to the
//! name is `name = vec_push<T>(name, x);`. A name that is also reserved,
//! cleared, replaced or bound in another way is left to the run.

use std::collections::BTreeMap;

use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Span, Statement, Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::vec_ops::PUSH_NAME;

/// What one function does with a name.
#[derive(Default)]
struct Uses {
    /// The element type of the literal of its `let mut`.
    literal: Option<Type>,
    /// Bound or assigned in a way that may give it room.
    other: bool,
    /// The first push onto it.
    push: Option<Span>,
}

fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::F64
            | Type::F32
            | Type::Bool
            | Type::Char
    )
}

/// Whether `v.push(x);` makes room on a vector of `element`: the rule of
/// `Parser::reserve_of` over the declared types.
fn grows(program: &dyn ProgramSource, element: &Type) -> bool {
    match element {
        Type::String => true,
        Type::Named { name, arguments } if arguments.is_empty() => {
            program.types().iter().any(|declared| {
                declared.name == *name
                    && matches!(&declared.kind, TypeDeclarationKind::Record { fields }
                        if !fields.is_empty()
                            && fields.iter().all(|field| scalar(&field.ty) || field.ty == Type::String))
            })
        }
        other => scalar(other),
    }
}

fn record(uses: &mut BTreeMap<String, Uses>, statement: &Statement) {
    match statement {
        Statement::Let {
            name,
            mutable,
            value,
            ..
        } => {
            let entry = uses.entry(name.clone()).or_default();
            match &value.kind {
                ExprKind::VecConstructor { element, .. } if *mutable && entry.literal.is_none() => {
                    entry.literal = Some(element.clone());
                }
                _ => entry.other = true,
            }
        }
        Statement::Assign {
            name,
            field,
            value,
            span,
            ..
        } => {
            let entry = uses.entry(name.clone()).or_default();
            let pushes = field.is_none()
                && matches!(&value.kind, ExprKind::Call { name: callee, args, .. }
                    if callee == PUSH_NAME
                        && matches!(args.first().map(|first| &first.kind),
                            Some(ExprKind::Var(pushed)) if pushed == name));
            if pushes {
                entry.push.get_or_insert(*span);
            } else {
                entry.other = true;
            }
        }
        _ => {}
    }
}

fn refusals(program: &dyn ProgramSource, body: &Expr, found: &mut Vec<Diagnostic>) {
    let mut uses = BTreeMap::new();
    body.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            for statement in statements {
                record(&mut uses, statement);
            }
        }
    });
    for (name, entry) in uses {
        let (Some(element), false, Some(push)) = (entry.literal, entry.other, entry.push) else {
            continue;
        };
        let help = if grows(program, &element) {
            format!(
                "write `{name}.push(…);`, which makes room as it goes; the function \
                 `vec_push` needs the room first, as `let mut {name}: Vec<{element}> = \
                 vec_with_capacity<{element}>(64usize);` gives it"
            )
        } else {
            format!(
                "declare the room first and push every element: `let mut {name}: \
                 Vec<{element}> = vec_with_capacity<{element}>(64usize);` then \
                 `{name}.push(…);`, with a capacity up to 8192 that covers the most \
                 elements the vector will hold"
            )
        };
        found.push(
            crate::source_verify::diagnostics::error(
                program,
                "SPX-T281",
                format!(
                    "`{name}` is built from a list literal, which has room for its elements \
                     only: this `vec_push` fails when it runs"
                ),
                push,
            )
            .with_help(help),
        );
    }
}

/// Add the refusal of this module for every function of `program`.
pub(super) fn refuse(program: &dyn ProgramSource, diagnostics: &mut Vec<Diagnostic>) {
    for function in program.functions().iter() {
        refusals(program, &function.body, diagnostics);
    }
}
