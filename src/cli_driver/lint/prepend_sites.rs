//! Places where a loop or a direct self call puts a text behind other text and
//! carries the result: `text = part + text` and `build(n - 1, part + text)`.
//!
//! Every such join copies all of the carried text, so the copied bytes can grow
//! with the square of the number of passes. This is a fact about the shape of
//! the source, not a measurement: the passes or the added text may be few.
//!
//! The analysis reads checked HIR and compares resolved binding identities. It
//! is conservative: a second assignment or self call that may replace the text
//! hides the site. Expression traversal uses explicit stacks, and each
//! expression is visited a constant number of times.
use super::{hir, Span};
use semaprax::hir::{
    LexicalExitKind, ResolvedBinding, ResolvedExpr, ResolvedExprKind, ResolvedStatement,
    ResolvedType, ValueId,
};
use std::collections::BTreeMap;

/// `string_concat`, which is also what `+` and `+=` on texts resolve to.
const CONCAT: &str = "core.string.concat";
const FROM_STR: &str = "core.string.from_str";
const AS_STR: &str = "core.string.as-str";

#[derive(Debug)]
pub(super) struct Site {
    /// The resolved identity of the binding that carries the text.
    pub(super) binding: String,
    pub(super) name: String,
    pub(super) declared: Span,
    /// The whole join that puts the carried text behind other text.
    pub(super) update: Span,
    /// `loop` or `recursion`.
    pub(super) kind: &'static str,
}

/// What an assigned or passed value does to the text that `owner` carries.
#[derive(Default)]
struct Change {
    /// On some path the value does not contain the carried text.
    replaced: bool,
    prepends: Vec<Span>,
}

enum Work<'a> {
    /// An expression and the innermost loop around it.
    Expr(&'a ResolvedExpr, Option<usize>),
    Loop(&'a ResolvedExpr, &'a ResolvedExpr),
    Leave(usize),
}

struct Update<'a> {
    owner: &'a ValueId,
    at: usize,
    span: Span,
}

#[derive(Default)]
struct Loops<'a> {
    /// Loops are numbered as they are entered, so the loops inside loop `n` are
    /// exactly those from `n + 1` to `last[n]`.
    last: Vec<usize>,
    /// Each local with the innermost loop around its declaration.
    declared: BTreeMap<&'a ValueId, (&'a ResolvedBinding, Option<usize>)>,
    /// The innermost loops with an assignment that may replace the text.
    replaced: BTreeMap<&'a ValueId, Vec<usize>>,
    updates: Vec<Update<'a>>,
}

/// The prepends of `function` in source order.
pub(super) fn find(function: &hir::ResolvedFunction) -> Vec<Site> {
    let mut loops = Loops::default();
    let mut kept = vec![true; function.params.len()];
    let mut passed: Vec<(usize, Span)> = Vec::new();
    let mut nested = Vec::new();
    let mut work = vec![Work::Expr(&function.body, None)];
    while let Some(next) = work.pop() {
        let (expression, at) = match next {
            Work::Expr(expression, at) => (expression, at),
            Work::Loop(condition, body) => {
                let index = loops.last.len();
                loops.last.push(index);
                work.push(Work::Leave(index));
                work.push(Work::Expr(body, Some(index)));
                work.push(Work::Expr(condition, Some(index)));
                continue;
            }
            Work::Leave(index) => {
                loops.last[index] = loops.last.len() - 1;
                continue;
            }
        };
        match &expression.kind {
            ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } => {
                loops.read(statements, tail, at);
                work.push(Work::Expr(tail, at));
                for statement in statements.iter().rev() {
                    work.push(match statement {
                        ResolvedStatement::While {
                            condition, body, ..
                        }
                        | ResolvedStatement::LexicalWhile {
                            condition, body, ..
                        } => Work::Loop(condition, body),
                        ResolvedStatement::Let { value, .. }
                        | ResolvedStatement::Assign { value, .. }
                        | ResolvedStatement::CopyDiscard { value, .. } => Work::Expr(value, at),
                        ResolvedStatement::Unsafe { body, .. } => Work::Expr(body, at),
                    });
                }
                continue;
            }
            ResolvedExprKind::Call { callee, args, .. } if *callee == function.id => {
                for (index, (param, value)) in function.params.iter().zip(args).enumerate() {
                    if param.ty == ResolvedType::String {
                        let change = change(value, &param.id);
                        kept[index] &= !change.replaced;
                        passed.extend(change.prepends.into_iter().map(|span| (index, span)));
                    }
                }
            }
            _ => {}
        }
        children(expression, &mut nested);
        work.extend(nested.drain(..).rev().map(|child| Work::Expr(child, at)));
    }
    let mut sites = loops.sites();
    for (index, update) in passed {
        if kept[index] {
            let param = &function.params[index];
            sites.push(Site {
                binding: param.id.as_str().to_owned(),
                name: param.name.clone(),
                declared: param.span,
                update,
                kind: "recursion",
            });
        }
    }
    sites.sort_by_key(|site| (site.update.start, site.update.end));
    sites
}

impl<'a> Loops<'a> {
    /// Records the declarations and the text assignments of one block.
    fn read(
        &mut self,
        statements: &'a [ResolvedStatement],
        tail: &'a ResolvedExpr,
        at: Option<usize>,
    ) {
        // A block that always leaves the loop updates the text at most once.
        let once = leaves_loop(tail)
            || statements.iter().any(|statement| {
                matches!(statement, ResolvedStatement::CopyDiscard { value, .. }
                    | ResolvedStatement::Let { value, .. } if leaves_loop(value))
            });
        for statement in statements {
            match statement {
                ResolvedStatement::Let { binding, .. } => {
                    self.declared.insert(&binding.id, (binding, at));
                }
                ResolvedStatement::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } if binding.ty == ResolvedType::String => {
                    let Some(at) = at else { continue };
                    let owner = &binding.id;
                    let change = change(value, owner);
                    if change.replaced {
                        self.replaced.entry(owner).or_default().push(at);
                    }
                    if !once {
                        let spans = change.prepends.into_iter();
                        self.updates
                            .extend(spans.map(|span| Update { owner, at, span }));
                    }
                }
                _ => {}
            }
        }
    }

    fn sites(mut self) -> Vec<Site> {
        for loops in self.replaced.values_mut() {
            loops.sort_unstable();
        }
        let mut sites = Vec::new();
        for Update { owner, at, span } in self.updates {
            let Some((binding, declared_in)) = self.declared.get(owner) else {
                continue;
            };
            // A local of the loop body starts again in every pass.
            if *declared_in == Some(at) {
                continue;
            }
            let replaced = self.replaced.get(owner).is_some_and(|loops| {
                let first = loops.partition_point(|index| *index < at);
                loops
                    .get(first)
                    .is_some_and(|index| *index <= self.last[at])
            });
            if !replaced {
                sites.push(Site {
                    binding: owner.as_str().to_owned(),
                    name: binding.name.clone(),
                    declared: binding.span,
                    update: span,
                    kind: "loop",
                });
            }
        }
        sites
    }
}

fn leaves_loop(value: &ResolvedExpr) -> bool {
    matches!(
        value.kind,
        ResolvedExprKind::LexicalExit {
            kind: LexicalExitKind::Break | LexicalExitKind::Return,
            ..
        }
    )
}

/// Follows `value` through the tails of blocks and the branches of `if` and
/// `match`. Statements and other calls inside it are read on their own.
fn change(value: &ResolvedExpr, owner: &ValueId) -> Change {
    let mut change = Change::default();
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match &value.kind {
            ResolvedExprKind::Block { tail, .. } => pending.push(tail),
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => pending.extend([&**else_branch, &**then_branch]),
            ResolvedExprKind::Match { arms, .. } => {
                pending.extend(arms.iter().rev().map(|arm| &arm.value));
            }
            // This path assigns or passes nothing.
            ResolvedExprKind::LexicalExit { .. } => {}
            _ if joined(value).is_some() => match carried(value, owner) {
                Carried::Absent => change.replaced = true,
                Carried::Behind => change.prepends.push(value.span),
                Carried::Kept => {}
            },
            _ => change.replaced |= !reads(value, owner),
        }
    }
    change
}

enum Carried {
    Absent,
    /// The text comes first, or only empty literals are added to it.
    Kept,
    Behind,
}

/// Where a join, with the joins that are its own operands, puts the text.
fn carried(join: &ResolvedExpr, owner: &ValueId) -> Carried {
    let mut has_prefix = false;
    let mut pending = vec![join];
    while let Some(operand) = pending.pop() {
        if let ResolvedExprKind::Block { tail, .. } = &operand.kind {
            pending.push(tail);
        } else if let Some(operands) = joined(operand) {
            pending.extend(operands.iter().rev());
        } else if reads(operand, owner) {
            return if has_prefix {
                Carried::Behind
            } else {
                Carried::Kept
            };
        } else if !matches!(&operand.kind, ResolvedExprKind::String(text) if text.is_empty()) {
            has_prefix = true;
        }
    }
    Carried::Absent
}

fn joined(value: &ResolvedExpr) -> Option<&[ResolvedExpr]> {
    match &value.kind {
        ResolvedExprKind::Call { callee, args, .. } if callee.as_str() == CONCAT => Some(args),
        _ => None,
    }
}

/// The whole text of `owner`, or the copy that the parser makes of it.
fn reads(value: &ResolvedExpr, owner: &ValueId) -> bool {
    let place = match &value.kind {
        ResolvedExprKind::Place(place) => place,
        ResolvedExprKind::Call { callee, args, .. } if callee.as_str() == FROM_STR => {
            match args.first().map(|view| &view.kind) {
                Some(ResolvedExprKind::BorrowPlace { operation, place })
                    if operation.as_str() == AS_STR =>
                {
                    place
                }
                _ => return false,
            }
        }
        _ => return false,
    };
    place.projections.is_empty() && place.root == *owner
}

/// The direct operands in source order. Blocks are read by [`find`]. The body
/// of a closure is a separate callable and is not read.
pub(super) fn children<'a>(expression: &'a ResolvedExpr, found: &mut Vec<&'a ResolvedExpr>) {
    match &expression.kind {
        ResolvedExprKind::Closure { captures, .. } => {
            found.extend(captures.iter().map(|capture| &capture.value));
        }
        ResolvedExprKind::Invoke { callable, args } => {
            found.push(callable);
            found.extend(args);
        }
        ResolvedExprKind::Call { args, .. }
        | ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => found.extend(args),
        ResolvedExprKind::NativeRustImportCall(call) => found.extend(&call.args),
        ResolvedExprKind::HostCommandCall(call) => found.extend(&call.args),
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => found.extend([&**source, &**start, &**end]),
        ResolvedExprKind::LexicalExit { value, .. } => found.extend(value.as_deref()),
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => found.push(value),
        ResolvedExprKind::Binary { left, right, .. } => found.extend([&**left, &**right]),
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => found.extend([&**condition, &**then_branch, &**else_branch]),
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => {
            found.extend(fields.iter().map(|field| &field.value));
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            found.push(scrutinee);
            for arm in arms {
                found.extend(arm.guard.as_deref());
                found.push(&arm.value);
            }
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            found.push(base);
            found.extend(fields.iter().map(|field| &field.value));
        }
        ResolvedExprKind::Block { .. }
        | ResolvedExprKind::VecConstructor { .. }
        | ResolvedExprKind::FunctionReference { .. }
        | ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Name, kind and source text of each site in the function `test.subject`.
    fn sites(subject: &str) -> Vec<(String, &'static str, String)> {
        let source = format!(
            "module test.prepends;\n\n@id(\"test.subject\")\n{subject}\n\n\
             @id(\"test.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
        );
        let program = semaprax::parse(&source, "prepends.spx").expect("the source parses");
        let analysis = semaprax::verify::analyze(&program);
        let diagnostics = analysis.diagnostics;
        let resolved = analysis
            .resolved
            .unwrap_or_else(|| panic!("{subject}\n{diagnostics:?}"));
        let function = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == "test.subject")
            .expect("the subject is resolved");
        find(function)
            .into_iter()
            .map(|site| {
                assert!(!site.binding.is_empty());
                assert!(source[site.declared.start..site.declared.end].contains(&site.name));
                let update = source[site.update.start..site.update.end].to_owned();
                (site.name, site.kind, update)
            })
            .collect()
    }

    /// A loop that runs `body` with the outer text `text`.
    fn looped(body: &str) -> Vec<(String, &'static str, String)> {
        sites(&format!(
            "fn subject(count: i64) -> string\n{{\n    let mut text = \"\";\n    \
             let mut left = count;\n    while left > 0 {{\n        {body}\n        \
             left = left - 1;\n        0\n    }}\n    text\n}}"
        ))
    }

    fn recursive(last: &str) -> Vec<(String, &'static str, String)> {
        sites(&format!(
            "fn subject(left: i64, text: string) -> string\n{{\n    \
             if left <= 0 {{ text }} else {{ {last} }}\n}}"
        ))
    }

    #[test]
    fn the_column_product_prepends_each_group_of_digits() {
        let found = sites(
            r#"fn f64_long_product(digits: string, factor: i64) -> string
{
    let mut done = "";
    let mut over = 0;
    let mut end = string_len(digits);
    while end > 0 {
        let start = if end > 9 { end - 9 } else { 0 };
        let part = match string_to_i64(string_slice(digits, start, end)) { Option::Some { value: n } => n, Option::None {} => 0, };
        let grown = part * factor + over;
        over = grown / 1000000000;
        done = string_concat(string_slice(string_from_i64(1000000000 + grown % 1000000000), 1, 10), done);
        end = start;
        0
    }
    string_concat(string_from_i64(over), done)
}"#,
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].0.as_str(), found[0].1), ("done", "loop"));
        assert!(found[0].2.starts_with("string_concat(string_slice("));
    }

    #[test]
    fn both_spellings_of_a_prepend_are_found_in_loops_and_self_calls() {
        for join in ["string_concat(\"x\", text)", "\"x\" + text"] {
            for found in [
                looped(&format!("text = {join};")),
                recursive(&format!("subject(left - 1, {join})")),
            ] {
                assert_eq!(found.len(), 1, "{join}: {found:?}");
                assert_eq!(found[0].0, "text");
            }
        }
        assert_eq!(looped("text = \"x\" + text;")[0].1, "loop");
        let found = recursive("subject(left - 1, \"x\" + text)");
        assert_eq!(found[0].1, "recursion");
    }

    #[test]
    fn a_text_between_two_others_is_behind_the_first() {
        assert_eq!(looped("text = \"<\" + text + \">\";").len(), 1);
    }

    #[test]
    fn appends_and_empty_additions_are_not_prepends() {
        for body in [
            "text = string_concat(text, \"x\");",
            "text = text + \"x\" + \"y\";",
            "text = string_concat(\"\", text);",
            "text = \"\" + text + \"x\";",
        ] {
            assert!(looped(body).is_empty(), "{body}");
        }
        for last in [
            "subject(left - 1, string_concat(text, \"x\"))",
            "subject(left - 1, string_concat(\"\", text))",
            "subject(left - 1, text)",
        ] {
            assert!(recursive(last).is_empty(), "{last}");
        }
    }

    #[test]
    fn replaced_and_unrelated_texts_are_not_growing() {
        for body in [
            "text = \"\"; text = \"x\" + text;",
            "text = \"x\" + text; text = string_slice(text, 0, 1);",
            "text = string_concat(\"x\", \"y\");",
            "let mut part = \"a\"; part = \"b\" + part;",
        ] {
            assert!(looped(body).is_empty(), "{body}");
        }
        assert!(recursive("subject(left - 1, string_concat(\"x\", \"y\"))").is_empty());
    }

    #[test]
    fn an_outer_reset_keeps_the_growth_of_an_inner_loop() {
        let inner =
            "let mut more = left; while more > 0 { text = \"x\" + text; more = more - 1; 0 }";
        assert_eq!(looped(&format!("text = \"\"; {inner}")).len(), 1);
        let reset = "let mut more = left; while more > 0 { text = \"\"; more = more - 1; 0 }";
        assert!(looped(&format!("text = \"x\" + text; {reset}")).is_empty());
    }
}
