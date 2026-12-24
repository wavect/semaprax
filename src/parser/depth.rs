//! The one bound on source nesting. `validate_program` applies it exactly to
//! the finished tree; `Levels` applies it while the tree grows, because a flat
//! chain (`a + b + …`, `else if …`) nests without any nested delimiter and
//! would exhaust the native stack in the parser, a visitor or `Drop`.

use crate::ast::{Program, Span, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;

use super::Parser;

pub(crate) const MAX_SOURCE_NESTING: usize = 128;

/// The nesting that delimiters do not show, tracked during the parse.
#[derive(Default)]
pub(super) struct Levels {
    /// Expressions known to enclose the cursor through `else if` and unary
    /// chains. Never more than the real depth.
    pub(super) descent: usize,
    /// Operator and postfix levels of the expression parsed last. A postfix
    /// step such as a call may count once more than the tree nests, so this
    /// admits twice the bound and leaves the exact answer to
    /// `validate_program`.
    pub(super) height: usize,
}

pub(super) fn exceeded(span: Span, path: &str) -> Diagnostic {
    Diagnostic::error(
        "SPX-P207",
        format!("source nesting depth exceeds the admitted maximum ({MAX_SOURCE_NESTING})"),
        span,
    )
    .at_path(path)
    .with_help("split the expression or block into named helper functions")
}

impl Parser {
    /// Parse what `levels` more expressions enclose.
    pub(super) fn below<T>(
        &mut self,
        levels: usize,
        parse: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        let outer = self.levels.descent;
        let result = self.descend(levels).and_then(|()| parse(self));
        self.levels.descent = outer;
        result
    }

    /// Like `below`, for a caller that restores `descent` itself.
    pub(super) fn descend(&mut self, levels: usize) -> Result<(), Diagnostic> {
        self.levels.descent += levels;
        if self.levels.descent >= MAX_SOURCE_NESTING {
            return Err(exceeded(self.current().span, &self.path));
        }
        Ok(())
    }

    /// The expression just parsed is now `levels` below its new root.
    pub(super) fn raise(&mut self, levels: usize) -> Result<(), Diagnostic> {
        self.levels.height += levels;
        if self.levels.height > 2 * MAX_SOURCE_NESTING {
            return Err(exceeded(self.current().span, &self.path));
        }
        Ok(())
    }
}

pub(super) fn validate_program(program: Program) -> Result<Program, Diagnostic> {
    let mut roots = Vec::new();
    for function in program
        .functions
        .iter()
        .chain(
            program
                .types
                .iter()
                .flat_map(|declaration| match &declaration.kind {
                    TypeDeclarationKind::Class { methods, .. } => methods.iter(),
                    _ => [].iter(),
                }),
        )
    {
        roots.extend(function.requires.iter());
        roots.extend(function.ensures.iter());
        roots.push(&function.body);
    }
    let mut pending = roots
        .into_iter()
        .map(|expression| (expression, 1usize))
        .collect::<Vec<_>>();
    while let Some((expression, depth)) = pending.pop() {
        if depth > MAX_SOURCE_NESTING {
            return Err(exceeded(expression.span, &program.path));
        }
        expression.for_each_child(|child| pending.push((child, depth + 1)));
    }
    Ok(program)
}

#[cfg(test)]
mod tests;
