//! Evaluate operands that read their collection before a method update takes it.
//! Work on recognized methods and parsed operands, so field names, commas in
//! generic arguments and unrelated user methods cannot change the lowering.

use super::{text_spellings::At, Parser};
use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement, Type};

fn reads(value: &Expr, name: &str) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        found |= matches!(&node.kind, ExprKind::Var(word) if word == name);
    });
    found
}

impl Parser {
    /// Stage the prefix through the last read in source order. A bare receiver
    /// or an assignment to it is not a read. Leave those to ownership checking.
    pub(super) fn stage_collection_reads(
        &mut self,
        name: &str,
        args: &mut [Expr],
        types: &[Type],
    ) -> Vec<Statement> {
        let mut prefix = Vec::new();
        let Some(last) = args.iter().rposition(|arg| reads(arg, name)) else {
            return prefix;
        };
        if args.iter().any(|arg| {
            matches!(&arg.kind, ExprKind::Var(word) if word == name)
                || crate::loop_calls::body_assigns(arg, name)
        }) {
            return prefix;
        }
        let map = args.len() == 2;
        for (index, arg) in args[..=last].iter_mut().enumerate() {
            let at = At(arg.span);
            let mut value = std::mem::replace(arg, at.int(0));
            if types[index] == Type::String {
                self.own_text(&mut value);
                // Map keys are borrowed. Snapshot a named key without moving
                // it, even when the value changes the key's binding.
                if map
                    && index == 0
                    && matches!(value.kind, ExprKind::Var(_) | ExprKind::Project { .. })
                {
                    let view = at.call("string_as_str", vec![value]);
                    value = at.call("string_from_str", vec![view]);
                }
            }
            *arg = self.bind(value, &mut prefix);
        }
        prefix
    }

    /// Keep the temporaries in this statement's scope. For a growing push
    /// evaluation must also precede the reserve, which may relocate the list.
    pub(super) fn staged_update(
        &mut self,
        mut prefix: Vec<Statement>,
        update: Statement,
        span: Span,
    ) -> Statement {
        if prefix.is_empty() {
            return update;
        }
        prefix.push(update);
        let at = At(span);
        self.discard(span, at.block(prefix, at.int(0)), None, LetSyntax::Authored)
    }
}
