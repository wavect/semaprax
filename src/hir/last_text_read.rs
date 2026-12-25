//! Which reads of an owned `string` are its last ones.
//!
//! An owned read of a name copies the text, because the name keeps it. When no
//! path reads the name again before it gets a new value, nobody can tell the
//! copy from the text itself, so an engine may hand over the text. A helper that
//! takes a text, appends to it and returns it then takes time for what it
//! appends and not for the whole text.
//!
//! The answer is conservative: a name that a view, a closure or a postcondition
//! can still reach has no last read here. The interpreter and native C11 both
//! use this one classification. The semantic graph and the cleanup plan keep the
//! copy, whose slot is then empty.
use std::collections::BTreeSet;

use super::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedMatchArm,
    ResolvedStatement, ResolvedType, ValueId,
};
use crate::ast::LexicalExitKind;

type Names<'h> = BTreeSet<&'h ValueId>;

/// The last owned reads of the `string` parameters and variables of `function`.
pub(crate) fn sites(function: &ResolvedFunction) -> Vec<&ResolvedExpr> {
    // A suspended frame is stored and read again.
    if function.yields.is_some() {
        return Vec::new();
    }
    // A failed postcondition reports every parameter.
    let mut names: Names<'_> = (function.params.iter())
        .filter(|param| function.ensures.is_empty() && owns_text(&param.ty, param.ownership))
        .map(|param| &param.id)
        .collect();
    let mut kept = Names::new();
    let mut pending = vec![&function.body];
    let mut children = Vec::new();
    while let Some(expression) = pending.pop() {
        for statement in statements(expression) {
            if let ResolvedStatement::Let { binding, .. } = statement {
                if owns_text(&binding.ty, binding.ownership) {
                    names.insert(&binding.id);
                }
            }
        }
        super::push_resolved_expression_children_in_authored_order(expression, &mut children);
        let ends = ends_views(expression);
        for child in children.drain(..) {
            if !ends {
                kept.extend(view_root(child));
            }
            pending.push(child);
        }
    }
    names.retain(|name| !kept.contains(name));
    if names.is_empty() {
        return Vec::new();
    }
    let mut reads = Reads {
        names,
        loops: Vec::new(),
        sites: Vec::new(),
    };
    reads.visit(&function.body, &mut Names::new());
    reads.sites
}

fn owns_text(ty: &ResolvedType, ownership: OwnershipMode) -> bool {
    *ty == ResolvedType::String && ownership == OwnershipMode::Own
}

fn statements(expression: &ResolvedExpr) -> &[ResolvedStatement] {
    match &expression.kind {
        ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } => statements,
        _ => &[],
    }
}

/// The name that `expression` views without a copy.
fn view_root(expression: &ResolvedExpr) -> Option<&ValueId> {
    match &expression.kind {
        ResolvedExprKind::BorrowPlace { place, .. } => Some(&place.root),
        ResolvedExprKind::Place(place) if expression.ownership != OwnershipMode::Own => {
            Some(&place.root)
        }
        _ => None,
    }
}

/// Whether no view that `expression` gets outlives it: a call whose result can
/// hold none.
fn ends_views(expression: &ResolvedExpr) -> bool {
    matches!(
        expression.kind,
        ResolvedExprKind::Call { .. } | ResolvedExprKind::HostCommandCall(_)
    ) && matches!(
        expression.ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Char
            | ResolvedType::F32
            | ResolvedType::F64
            | ResolvedType::Bool
            | ResolvedType::String
    )
}

struct Reads<'h> {
    names: Names<'h>,
    /// What may still be read after an iteration, for each loop around the
    /// visited place.
    loops: Vec<Names<'h>>,
    sites: Vec<&'h ResolvedExpr>,
}

impl<'h> Reads<'h> {
    /// Add every name that `expression` reads anywhere.
    fn mentions(&self, expression: &'h ResolvedExpr, live: &mut Names<'h>) {
        let mut pending = vec![expression];
        while let Some(expression) = pending.pop() {
            if let ResolvedExprKind::Place(place) | ResolvedExprKind::BorrowPlace { place, .. } =
                &expression.kind
            {
                if self.names.contains(&place.root) {
                    live.insert(&place.root);
                }
            }
            super::push_resolved_expression_children_in_authored_order(expression, &mut pending);
        }
    }

    /// Walk backwards. `live` holds the names that are read after `expression`,
    /// and then those that are read from its start on.
    fn visit(&mut self, expression: &'h ResolvedExpr, live: &mut Names<'h>) {
        match &expression.kind {
            ResolvedExprKind::Place(place) => {
                if self.names.contains(&place.root) {
                    if place.projections.is_empty()
                        && owns_text(&expression.ty, expression.ownership)
                        && !live.contains(&place.root)
                    {
                        self.sites.push(expression);
                    }
                    live.insert(&place.root);
                }
            }
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                self.visit(tail, live);
                for statement in statements.iter().rev() {
                    self.visit_statement(statement, live);
                }
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let mut other = live.clone();
                self.visit(then_branch, live);
                self.visit(else_branch, &mut other);
                live.append(&mut other);
                self.visit(condition, live);
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } => self.visit_match(scrutinee, arms, live),
            ResolvedExprKind::LexicalExit { kind, value, .. } => {
                // `return` reads nothing of this frame after its value; the
                // others go on at or after a loop.
                let mut after = Names::new();
                if *kind != LexicalExitKind::Return {
                    after.extend(live.iter().copied());
                    after.extend(self.loops.iter().flatten().copied());
                }
                if let Some(value) = value {
                    self.visit(value, &mut after);
                }
                live.append(&mut after);
            }
            ResolvedExprKind::Closure { .. }
            | ResolvedExprKind::Invoke { .. }
            | ResolvedExprKind::RowLoan { .. }
            | ResolvedExprKind::ByteRange { .. }
            | ResolvedExprKind::NativeRustImportCall(_)
            | ResolvedExprKind::HostCommandCall(_)
            | ResolvedExprKind::Yield { .. } => self.mentions(expression, live),
            _ => self.visit_operands(expression, live),
        }
    }

    fn visit_statement(&mut self, statement: &'h ResolvedStatement, live: &mut Names<'h>) {
        match statement {
            ResolvedStatement::Let { binding, value, .. }
            | ResolvedStatement::Assign {
                binding,
                field: None,
                value,
                ..
            } => {
                live.remove(&binding.id);
                self.visit(value, live);
            }
            ResolvedStatement::Assign { value, .. }
            | ResolvedStatement::CopyDiscard { value, .. } => self.visit(value, live),
            ResolvedStatement::Unsafe { body, .. } => self.visit(body, live),
            ResolvedStatement::While {
                condition, body, ..
            }
            | ResolvedStatement::LexicalWhile {
                condition, body, ..
            } => {
                // The next iteration reads everything again that this one does,
                // except what it declares itself.
                self.mentions(condition, live);
                let mut inside = Names::new();
                self.mentions(body, &mut inside);
                let mut pending = vec![&**body];
                while let Some(expression) = pending.pop() {
                    for statement in statements(expression) {
                        if let ResolvedStatement::Let { binding, .. } = statement {
                            inside.remove(&binding.id);
                        }
                    }
                    super::push_resolved_expression_children_in_authored_order(
                        expression,
                        &mut pending,
                    );
                }
                live.append(&mut inside);
                self.loops.push(live.clone());
                self.visit(body, &mut live.clone());
                self.visit(condition, &mut live.clone());
                self.loops.pop();
            }
        }
    }

    fn visit_match(
        &mut self,
        scrutinee: &'h ResolvedExpr,
        arms: &'h [ResolvedMatchArm],
        live: &mut Names<'h>,
    ) {
        let after = live.clone();
        for arm in arms.iter().rev() {
            let mut inside = after.clone();
            self.visit(&arm.value, &mut inside);
            // A guard that does not hold goes on with the later arms.
            live.append(&mut inside);
            if let Some(guard) = &arm.guard {
                self.visit(guard, live);
            }
        }
        self.visit(scrutinee, live);
    }

    /// Operands in any order. An engine may read a named text where it is, and
    /// only when every operand is ready, so a name that two operands reach has
    /// no last read in either.
    fn visit_operands(&mut self, expression: &'h ResolvedExpr, live: &mut Names<'h>) {
        let mut operands = Vec::new();
        super::push_resolved_expression_children_in_authored_order(expression, &mut operands);
        let after = live.clone();
        let reads: Vec<Names<'h>> = (operands.iter())
            .map(|&operand| {
                let mut reads = Names::new();
                self.mentions(operand, &mut reads);
                reads
            })
            .collect();
        for (at, &operand) in operands.iter().enumerate() {
            if let ResolvedExprKind::BorrowPlace { place, .. } = &operand.kind {
                if self.names.contains(&place.root) {
                    live.insert(&place.root);
                }
                continue;
            }
            let mut inside = after.clone();
            for (_, other) in reads.iter().enumerate().filter(|(other, _)| *other != at) {
                inside.extend(other.iter().copied());
            }
            self.visit(operand, &mut inside);
            live.append(&mut inside);
        }
    }
}

#[cfg(test)]
mod tests {
    /// The last reads of `function` in the source `body` of a helper with the
    /// parameters `out: string, n: i64`, as `name@offset in body`.
    fn last_reads(body: &str) -> Vec<String> {
        let source = format!(
            "module test.reads;\n@id(\"keep\") fn keep(text: string) -> string {{ text }}\n\
             @id(\"emit\") fn emit(out: string, n: i64) -> string\n{{\n{body}\n}}\n\
             @id(\"main\") fn main() -> i64 {{ 0 }}\n"
        );
        let start = source.find(body).unwrap();
        let program = crate::hir::resolve(&crate::check(&source, "reads.spx").unwrap()).unwrap();
        let emit = (program.functions.iter())
            .find(|function| function.id.as_str() == "emit")
            .unwrap();
        let mut found: Vec<_> = super::sites(emit)
            .into_iter()
            .map(|site| {
                (
                    site.span.start - start,
                    &source[site.span.start..site.span.end],
                )
            })
            .collect();
        found.sort_unstable();
        found
            .into_iter()
            .map(|(at, name)| format!("{name}@{at}"))
            .collect()
    }

    #[test]
    fn a_text_that_a_helper_takes_and_returns_is_read_last_once() {
        assert_eq!(last_reads("out + \"a\" + \"b\""), ["out@0"]);
        assert_eq!(
            last_reads("let mut text = out;\ntext = text + \"a\";\ntext"),
            ["out@15", "text@27", "text@39"]
        );
    }

    #[test]
    fn an_assignment_ends_the_old_text_in_every_iteration() {
        assert_eq!(
            last_reads("let mut text = \"\";\nfor i in 0..n { text = keep(text); }\ntext + out"),
            ["text@47", "text@56", "out@63"]
        );
    }

    #[test]
    fn a_text_that_is_read_again_is_kept() {
        // The next iteration reads `out` again, and so does the second operand.
        assert_eq!(
            last_reads("let mut all = \"\";\nfor i in 0..n { all = keep(out); }\nall"),
            ["all@53"]
        );
        assert_eq!(
            last_reads("let copy = keep(out);\ncopy + out"),
            ["copy@22", "out@29"]
        );
    }

    #[test]
    fn a_branch_that_leaves_does_not_keep_the_text_for_the_other() {
        assert_eq!(
            last_reads("if n == 0 { return out; }\nout + \"a\""),
            ["out@19", "out@26"]
        );
    }

    #[test]
    fn a_view_keeps_the_text_that_it_reads() {
        assert!(last_reads(
            "let view = string_as_str(out);\nlet size = byte_len(str_as_bytes(view));\nout + string_from_usize(size)"
        )
        .is_empty());
    }
}
