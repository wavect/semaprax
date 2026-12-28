//! Statement `if`: `if <condition> { <statements> }`, optionally followed by
//! `else if` and `else` branches, in statement position.
//!
//! This is parse-level semantic sugar with parser-minted canonical syntax provenance.
//! A statement `if` lowers to the value discard agents had to spell by hand,
//! `let _if1 = if <condition> { <statements>; 0 } else { 0 };`. The binding
//! is an ordinary immutable `i64` local, because a block admits no shadowing:
//! each discard takes the next `_if<n>` name that no identifier in the file
//! already spells. Canonical text preserves statement spelling and parses back to
//! the same normalized program. A branch that
//! ends without a value receives the `i64` tail `0`, and a missing `else`
//! becomes `else { 0 }`, so resolution, both verifiers, cleanup plans, the
//! semantic graph, the interpreter, and native and Wasm code see exactly the
//! value `if` they already admit. A branch that does end with a value keeps an
//! integer literal tail as is and otherwise discards it with `let _if<n> = <value>;`
//! before the `0`, so branches never disagree on the discarded type.
//!
//! A chain in which every branch ends with a value and a final `else` exists
//! is an ordinary value `if`: it stays the block's final expression when `}`,
//! `;`, or an operator follows it, and is discarded as a statement only when
//! another statement follows. One exception: a chain containing a parsed
//! lexical exit, followed directly by `;` and another item, is that same
//! statement discard; canonical text drops the `;`. The `if` is parsed once;
//! no input that parsed before changes meaning.
//!
//! An `if let` arm of a chain follows the same rules and becomes a `match`.

use std::collections::BTreeSet;

use crate::ast::{
    BranchTail, Expr, ExprKind, LetSyntax, MatchPattern, Span, Statement, StatementIfSyntax,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::expression_statement::BlockContents;
use super::Parser;

/// The `_if<n>` discard names handed out while parsing one file.
#[derive(Default)]
pub(super) struct DiscardNames {
    next: usize,
    /// Every identifier the file spells, gathered on first use.
    taken: Option<BTreeSet<String>>,
    /// Only provisional names from a selective legacy-first parse attempt.
    provisional: Vec<usize>,
    recording: bool,
    /// The file is read: only rewrites build statements now.
    read: bool,
    /// A rewrite built a statement whose name no text shows.
    late: bool,
}

impl DiscardNames {
    /// Whether a rewrite built a statement after the file was read, so that
    /// the names of the statements are those of the printed text no longer.
    pub(super) fn built_later(&self) -> bool {
        self.late
    }
    /// A rewrite gave names in another order than the printed text has them.
    pub(super) fn rewritten(&mut self) {
        self.late = true;
    }
    pub(super) fn file_is_read(&mut self) {
        self.read = true;
    }
    pub(super) fn needs_inventory(&self) -> bool {
        self.taken.is_none()
    }
    pub(super) fn constructor_provisional_target(&self, additional: usize) -> Option<usize> {
        if !self.recording
            || self
                .provisional
                .capacity()
                .saturating_sub(self.provisional.len())
                >= additional
        {
            return Some(0);
        }
        self.provisional.len().checked_add(additional)
    }
    pub(super) fn prepare_constructor_provisional(&mut self, target: usize) -> bool {
        target == 0
            || (self
                .provisional
                .try_reserve_exact(target - self.provisional.len())
                .is_ok()
                && self.provisional.capacity() <= target)
    }
}

/// What an `if` at the start of a block item turned out to be.
pub(super) enum IfItem {
    /// A statement `if`, already lowered to `let _if<n> = if …;`.
    Statement(Statement),
    /// A value `if` that is (the start of) the block's final expression.
    Value(Expr),
}

/// A branch body before the chain decides whether it carries a value.
struct Branch {
    statements: Vec<Statement>,
    tail: Option<Expr>,
    /// Whether the last item is a value, here or in a nested final `if`.
    ends_with_value: bool,
    span: Span,
}

struct Arm {
    start: Span,
    test: IfTest,
    body: Branch,
}

/// What stands between `if` and its branch.
pub(super) enum IfTest {
    Condition(Expr),
    /// `let pattern = scrutinee`
    Let(MatchPattern, Expr),
}

/// A statement `if` chain suspended while the block of one of its branches is
/// parsed. Branch blocks are explicit frames (`Parser::block_contents`), not
/// native recursion, so nested statement `if`s hold their pending arms on the
/// heap until the source nesting bound refuses them.
pub(super) struct OpenChain {
    start: Span,
    arms: Vec<Arm>,
    arm_start: Span,
    /// The test of the open branch's arm; `None` while `else` is open.
    test: Option<IfTest>,
    branch_start: Span,
    /// `Levels::descent` outside the chain.
    descent: usize,
}

impl Parser {
    /// The `if` keyword and condition of a block item, through the `{` of its
    /// first branch.
    pub(super) fn statement_if_open(&mut self) -> Result<OpenChain, Diagnostic> {
        let start = self.keyword("if")?.span;
        let test = self.if_test()?;
        self.open_chain(start, test)
    }

    pub(super) fn statement_if_after_test(
        &mut self,
        start: Span,
        test: IfTest,
    ) -> Result<IfItem, Diagnostic> {
        let chain = self.open_chain(start, test)?;
        self.settle_statement_if(chain)
    }

    /// The condition, or the `let` pattern and value, after `if`.
    pub(super) fn if_test(&mut self) -> Result<IfTest, Diagnostic> {
        if self.at_keyword("let") {
            let (pattern, scrutinee) = self.if_let_header()?;
            return Ok(IfTest::Let(pattern, scrutinee));
        }
        let condition = self.expression_with_record_literals(0, false)?;
        Ok(IfTest::Condition(condition))
    }

    fn open_chain(&mut self, start: Span, test: IfTest) -> Result<OpenChain, Diagnostic> {
        let branch_start = self.open_branch("`if` condition")?;
        Ok(OpenChain {
            start,
            arms: Vec::new(),
            arm_start: start,
            test: Some(test),
            branch_start,
            descent: self.levels.descent,
        })
    }

    /// Resume a chain with the contents of the branch block it opened. `None`
    /// means the `{` of the next `else if` or `else` branch was consumed and
    /// its block contents come next; otherwise the whole chain is finished.
    pub(super) fn statement_if_resume(
        &mut self,
        chain: &mut OpenChain,
        contents: Result<BlockContents, Diagnostic>,
    ) -> Result<Option<IfItem>, Diagnostic> {
        let descent = std::mem::replace(&mut self.levels.descent, chain.descent);
        let description = if chain.test.is_some() {
            "`if` condition"
        } else {
            "`else`"
        };
        let (statements, tail, end) =
            contents.map_err(|diagnostic| Self::attach_block_help(diagnostic, description))?;
        let body = Branch {
            ends_with_value: self.ends_with_value(tail.as_ref()),
            statements,
            tail,
            span: chain.branch_start.merge(end),
        };
        let Some(test) = chain.test.take() else {
            let arms = std::mem::take(&mut chain.arms);
            return self
                .statement_if_finish(chain.start, arms, Some(body))
                .map(Some);
        };
        chain.arms.push(Arm {
            start: chain.arm_start,
            test,
            body,
        });
        if !self.at_keyword("else") {
            let arms = std::mem::take(&mut chain.arms);
            return self.statement_if_finish(chain.start, arms, None).map(Some);
        }
        self.bump();
        if self.at_keyword("if") {
            chain.arm_start = self.bump().span;
            self.levels.descent = descent;
            self.descend(2)?;
            chain.test = Some(self.if_test()?);
            chain.branch_start = self.open_branch("`if` condition")?;
        } else {
            self.levels.descent = descent;
            chain.branch_start = self.open_branch("`else`")?;
        }
        Ok(None)
    }

    fn statement_if_finish(
        &mut self,
        start: Span,
        arms: Vec<Arm>,
        otherwise: Option<Branch>,
    ) -> Result<IfItem, Diagnostic> {
        let valued = otherwise
            .as_ref()
            .is_some_and(|branch| branch.tail.is_some())
            && arms.iter().all(|arm| arm.body.tail.is_some());
        let discards = arms
            .iter()
            .map(|arm| &arm.body)
            .chain(&otherwise)
            .any(|branch| branch.ends_with_value);
        let (expression, syntax) = self.assemble_chain(arms, otherwise, valued);
        if valued && crate::ast::has_no_normal_completion(&expression) {
            self.skip_implied_zero();
            if !self.at(&TokenKind::RBrace) {
                return Err(self.error_here(
                    "SPX-P209",
                    "code after an unconditional lexical exit is unreachable",
                ));
            }
            return Ok(IfItem::Value(expression));
        }
        if valued {
            let before = self.cursor;
            let expression = self.postfix(expression, true)?;
            let expression = self.binary_continuation(expression, 0, true)?;
            if self.cursor == before && self.at_exit_guard_terminator(&expression) {
                let end = self.bump().span;
                return Ok(IfItem::Statement(self.discard(
                    start,
                    expression,
                    Some(end),
                    syntax,
                )));
            }
            if self.cursor != before
                || self.at(&TokenKind::RBrace)
                || self.at(&TokenKind::Semicolon)
            {
                return Ok(IfItem::Value(expression));
            }
            self.final_discard(discards)?;
            return Ok(IfItem::Statement(
                self.discard(start, expression, None, syntax),
            ));
        }
        self.final_discard(discards)?;
        let end = self
            .take(&TokenKind::Semicolon)
            .then(|| self.previous_span());
        Ok(IfItem::Statement(
            self.discard(start, expression, end, syntax),
        ))
    }

    /// A bare valued exit guard may close with `;` when another block item
    /// follows. Only a parsed exit selects this; ordinary valued `if`s keep the
    /// scalar expression statement, and a final `;` keeps `SPX-P106`. Canonical
    /// text omits the `;`, so an item that could continue this value `if`
    /// (`-x;`, `(x);`) keeps the generic discard rather than change meaning.
    fn at_exit_guard_terminator(&mut self, expression: &Expr) -> bool {
        self.at(&TokenKind::Semicolon)
            && self.separate_from(self.cursor + 1)
            && expression.contains_lexical_exit()
    }

    /// Whether the token at `index` begins a block item of its own: it neither
    /// closes the block nor continues a value before it.
    pub(super) fn separate_from(&mut self, index: usize) -> bool {
        let here = std::mem::replace(&mut self.cursor, index);
        let separate = !matches!(
            self.current().kind,
            TokenKind::RBrace
                | TokenKind::Eof
                | TokenKind::LParen
                | TokenKind::Dot
                | TokenKind::Question
                | TokenKind::ColonColon
        ) && self.binary_op().is_none()
            && !self.at_keyword("with");
        self.cursor = here;
        separate
    }

    /// `if true { bindings; chain }`: the scope of a `match` over the texts of
    /// a value that is not a name, or over a tuple, with an arm that leaves. The chain ends
    /// the branch, as its text is read. `end` is the `;` of the `match`.
    pub(super) fn scoped_chain(
        &mut self,
        bindings: Vec<Statement>,
        chain: Expr,
        span: Span,
        end: Option<Span>,
    ) -> Statement {
        let condition = Expr {
            kind: ExprKind::Bool(true),
            span: Span {
                end: span.start,
                ..span
            },
        };
        let body = Branch {
            statements: bindings,
            tail: Some(chain),
            ends_with_value: false,
            span,
        };
        let (expression, syntax) = self.assemble(vec![(span, condition, body)], None, false);
        self.discard(span, expression, end, syntax)
    }

    /// The value chain `if … { … } else { … }` of a discarded `match` over
    /// texts with an arm that leaves, as the statement `if` that its canonical
    /// text is read as: every branch keeps its value. `end` is its `;`.
    pub(super) fn exit_chain(&mut self, value: Expr, end: Option<Span>) -> Statement {
        self.discard(value.span, value, end, exit_chain_syntax())
    }

    fn open_branch(&mut self, description: &str) -> Result<Span, Diagnostic> {
        Ok(self
            .expect(&TokenKind::LBrace, &format!("`{{` before {description}"))?
            .span)
    }

    /// A statement `if` is the last item of a block that needs a value. The
    /// value grammar reports what that `if` lacks (an `else`, or a branch
    /// value), so the diagnostic is the one this input always produced.
    pub(super) fn valueless_tail_if(&mut self, checkpoint: usize) -> Diagnostic {
        self.cursor = checkpoint;
        match self.expression(0) {
            Err(diagnostic) => diagnostic,
            Ok(_) => self.error_here("SPX-P203", "block requires a final value expression"),
        }
    }

    /// Fold a chain from its last arm. `if let` arms become a `match`; the
    /// conditions between them stay ordinary `if` chains.
    fn assemble_chain(
        &mut self,
        mut arms: Vec<Arm>,
        mut otherwise: Option<Branch>,
        valued: bool,
    ) -> (Expr, LetSyntax) {
        for arm in &mut arms {
            // `Some(x)` on `v.pop()` is a condition (`method_calls::taken`).
            let IfTest::Let(pattern, scrutinee) = &arm.test else {
                continue;
            };
            if let Some((condition, mut first)) = self.popped_test(pattern, scrutinee) {
                arm.test = IfTest::Condition(condition);
                first.append(&mut arm.body.statements);
                arm.body.statements = first;
            }
        }
        // The conditions after the nearest `if let`, last one first.
        let mut run: Vec<(Span, Expr, Branch)> = Vec::new();
        // The `match` built so far, while no condition precedes it.
        let mut nested: Option<Expr> = None;
        while let Some(Arm { start, test, body }) = arms.pop() {
            let (pattern, scrutinee) = match test {
                IfTest::Condition(condition) => {
                    if let Some(value) = nested.take() {
                        otherwise = Some(self.nested_branch(value, None, valued));
                    }
                    run.push((start, condition, body));
                    continue;
                }
                IfTest::Let(pattern, scrutinee) => (pattern, scrutinee),
            };
            let then_span = body.span;
            let then_branch = self.finish(body, valued, LetSyntax::Authored);
            let alternative = if let Some(value) = nested.take() {
                value
            } else if run.is_empty() {
                match otherwise.take() {
                    Some(branch) => self.finish(branch, valued, LetSyntax::Authored),
                    None => empty_branch(then_span),
                }
            } else {
                let (value, syntax) =
                    self.assemble(std::mem::take(&mut run), otherwise.take(), valued);
                if valued {
                    value
                } else {
                    let branch = self.nested_branch(value, Some(syntax), valued);
                    self.finish(branch, valued, LetSyntax::Authored)
                }
            };
            nested = Some(self.if_let_match(start, pattern, scrutinee, then_branch, alternative));
        }
        match nested {
            Some(value) => {
                let syntax = match_syntax(&value);
                (value, syntax)
            }
            None => self.assemble(run, otherwise, valued),
        }
    }

    /// The rest of a chain as the block of the `else` before it.
    fn nested_branch(&mut self, value: Expr, syntax: Option<LetSyntax>, valued: bool) -> Branch {
        let span = value.span;
        let (statements, tail) = if valued {
            (Vec::new(), Some(value))
        } else {
            let syntax = syntax.unwrap_or_else(|| match_syntax(&value));
            (vec![self.discard(span, value, None, syntax)], None)
        };
        Branch {
            statements,
            tail,
            ends_with_value: valued,
            span,
        }
    }

    /// One ordinary `if` chain from arms given last one first.
    fn assemble(
        &mut self,
        mut arms: Vec<(Span, Expr, Branch)>,
        otherwise: Option<Branch>,
        valued: bool,
    ) -> (Expr, LetSyntax) {
        arms.reverse();
        let tail_kind = |branch: &Branch| match &branch.tail {
            None => BranchTail::Absent,
            Some(value)
                if valued
                    || matches!(value.kind, ExprKind::Int(_))
                    || crate::ast::has_no_normal_completion(value) =>
            {
                BranchTail::Retained
            }
            Some(_) => BranchTail::Discarded,
        };
        let syntax = LetSyntax::StatementIf(StatementIfSyntax {
            branches: arms.iter().map(|(_, _, body)| tail_kind(body)).collect(),
            alternative: otherwise.as_ref().map(tail_kind),
        });
        let mut alternative = match otherwise {
            Some(branch) => self.finish(branch, valued, LetSyntax::BranchTail),
            None => empty_branch(
                arms.last()
                    .map_or_else(Span::default, |(_, _, body)| body.span),
            ),
        };
        let count = arms.len();
        for (index, (start, condition, body)) in arms.into_iter().rev().enumerate() {
            let then_branch = self.finish(body, valued, LetSyntax::BranchTail);
            let span = start.merge(alternative.span);
            let conditional = Expr {
                kind: ExprKind::If {
                    condition: Box::new(condition),
                    then_branch: Box::new(then_branch),
                    else_branch: Box::new(alternative),
                },
                span,
            };
            // `else if` is the nested `else { if … }` block, exactly as the value
            // grammar builds it.
            alternative = if index + 1 == count {
                conditional
            } else {
                Expr {
                    span: conditional.span,
                    kind: ExprKind::Block {
                        statements: Vec::new(),
                        tail: Box::new(conditional),
                    },
                }
            };
        }
        (alternative, syntax)
    }

    fn finish(&mut self, branch: Branch, valued: bool, discarded: LetSyntax) -> Expr {
        let Branch {
            mut statements,
            tail,
            span,
            ..
        } = branch;
        let end = point(span);
        let tail = match tail {
            Some(tail)
                if valued
                    || matches!(tail.kind, ExprKind::Int(_))
                    || crate::ast::has_no_normal_completion(&tail) =>
            {
                tail
            }
            Some(value) => {
                statements.push(self.discard(value.span, value, None, discarded));
                zero(end)
            }
            None => zero(end),
        };
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(tail),
            },
            span,
        }
    }

    /// `if true { … }` around parser-generated statements: a lexical scope that
    /// `break`, `continue` and `return` may leave.
    pub(super) fn lexical_scope(&mut self, statements: Vec<Statement>, span: Span) -> Statement {
        let condition = Expr {
            kind: ExprKind::Bool(true),
            span: Span {
                end: span.start,
                ..span
            },
        };
        self.conditional(condition, statements, span)
    }

    /// `if condition { …; return … }` around parser-generated statements:
    /// `exit` leaves, so it stays the last item of the branch.
    pub(super) fn leaving(
        &mut self,
        condition: Expr,
        statements: Vec<Statement>,
        exit: Expr,
        span: Span,
    ) -> Statement {
        let body = Branch {
            statements,
            tail: Some(exit),
            ends_with_value: false,
            span,
        };
        let (expression, syntax) = self.assemble(vec![(span, condition, body)], None, false);
        self.discard(span, expression, None, syntax)
    }

    /// `if condition { … }` around parser-generated statements.
    pub(super) fn conditional(
        &mut self,
        condition: Expr,
        statements: Vec<Statement>,
        span: Span,
    ) -> Statement {
        let body = Branch {
            statements,
            tail: None,
            ends_with_value: false,
            span,
        };
        let (expression, syntax) = self.assemble(vec![(span, condition, body)], None, false);
        self.discard(span, expression, None, syntax)
    }

    pub(super) fn discard(
        &mut self,
        start: Span,
        value: Expr,
        end: Option<Span>,
        syntax: LetSyntax,
    ) -> Statement {
        if self.discards.read && syntax != LetSyntax::Authored {
            self.discards.late = true;
        }
        let mut span = start.merge(end.unwrap_or(value.span));
        let mut name_span = start;
        if syntax == LetSyntax::ExpressionStatement {
            // Written without its `;`, which the statement's span covers.
            name_span = value.span;
            span.end = span.end.max(value.span.end + 1);
        }
        Statement::Let {
            syntax,
            name: self.discard_name(),
            name_span,
            mutable: false,
            declared: None,
            value,
            span,
        }
    }

    pub(super) fn discard_name(&mut self) -> String {
        let tokens = &self.tokens;
        let taken = self.discards.taken.get_or_insert_with(|| {
            tokens
                .iter()
                .filter_map(|token| match &token.kind {
                    TokenKind::Ident(name) => Some(name.clone()),
                    _ => None,
                })
                .collect()
        });
        loop {
            self.discards.next += 1;
            let name = format!("_if{}", self.discards.next);
            if taken.insert(name.clone()) {
                if self.discards.recording {
                    self.discards.provisional.push(self.discards.next);
                }
                return name;
            }
        }
    }
}

/// A discarded `match` with exits is a statement `match …;`, the only place
/// exits may cross; any other one is the value of a binding.
fn match_syntax(value: &Expr) -> LetSyntax {
    if value.contains_lexical_exit() {
        LetSyntax::ExpressionStatement
    } else {
        LetSyntax::Authored
    }
}

/// The `{ 0 }` of a missing `else` after a branch at `span`.
fn empty_branch(span: Span) -> Expr {
    let end = point(span);
    Expr {
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(zero(end)),
        },
        span: end,
    }
}

/// The `0` a valueless branch yields, placed at the branch's closing brace.
fn zero(span: Span) -> Expr {
    Expr {
        kind: ExprKind::Int(0),
        span,
    }
}

/// How `Parser::exit_chain` is written: a statement `if` with one `else`,
/// each branch with its value.
pub(super) fn exit_chain_syntax() -> LetSyntax {
    LetSyntax::StatementIf(StatementIfSyntax {
        branches: vec![BranchTail::Retained],
        alternative: Some(BranchTail::Retained),
    })
}

/// The `0` of a loop body that ends without a value.
pub(super) fn zero_at_end(body: Span) -> Expr {
    zero(point(body))
}

/// The last byte of `span`, where a synthesised value is reported.
fn point(span: Span) -> Span {
    Span {
        start: span.end.saturating_sub(1).max(span.start),
        ..span
    }
}

/// An index-only undo log: authored names and successful prior names are never cloned.
pub(super) struct DiscardCheckpoint {
    next: usize,
    length: usize,
    recording: bool,
}
impl DiscardNames {
    /// Give back the name that was taken last, so that the next one gets it.
    pub(super) fn release(&mut self, name: &str) -> bool {
        if self.next == 0 || name != format!("_if{}", self.next) {
            return false;
        }
        if let Some(taken) = &mut self.taken {
            taken.remove(name);
        }
        if self.recording {
            self.provisional.pop();
        }
        self.next -= 1;
        true
    }

    pub(super) fn checkpoint(&mut self) -> DiscardCheckpoint {
        let checkpoint = DiscardCheckpoint {
            next: self.next,
            length: self.provisional.len(),
            recording: self.recording,
        };
        self.recording = true;
        checkpoint
    }
    pub(super) fn finish(&mut self, checkpoint: DiscardCheckpoint, rollback: bool) {
        if rollback {
            while self.provisional.len() > checkpoint.length {
                let index = self.provisional.pop().expect("provisional discard index");
                if let Some(taken) = &mut self.taken {
                    taken.remove(&format!("_if{index}"));
                }
            }
            self.next = checkpoint.next;
        } else if !checkpoint.recording {
            self.provisional.truncate(checkpoint.length);
        }
        self.recording = checkpoint.recording;
        if !self.recording {
            self.provisional = Vec::new();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ast::{ExprKind, LetSyntax, Program, Statement};
    use crate::cache_codec::{decode, encode};

    fn source(terminator: &str) -> String {
        format!(
            "module exit.guard; @id(\"main\") fn main()->i64 {{ let mut i=0; while i<3 {{ i=i+1; if i==2 {{continue;}} else {{0}}{terminator} i=i+0; 0 }} i }}"
        )
    }

    fn guard(program: &Program) -> &Statement {
        let ExprKind::Block { statements, .. } = &program.functions[0].body.kind else {
            panic!("function block")
        };
        let Statement::While { body, .. } = &statements[1] else {
            panic!("authored loop")
        };
        let ExprKind::Block { statements, .. } = &body.kind else {
            panic!("loop block")
        };
        &statements[1]
    }

    #[test]
    fn terminated_exit_guard_reuses_the_statement_if_and_roundtrips_the_cache() {
        let old = crate::parse(&source(""), "exit-guard.spx").unwrap();
        let new = crate::parse(&source(";"), "exit-guard.spx").unwrap();
        let (
            Statement::Let {
                syntax: old_syntax,
                name: old_name,
                value: old_value,
                span: old_span,
                ..
            },
            Statement::Let {
                syntax,
                name,
                mutable: false,
                declared: None,
                value,
                span,
                ..
            },
        ) = (guard(&old), guard(&new))
        else {
            panic!("normalized discards")
        };
        assert!(matches!(syntax, LetSyntax::StatementIf(_)));
        assert_eq!(syntax, old_syntax);
        assert_eq!(name, old_name);
        // The value tree, its spans and its hidden name are those of the old
        // spelling; only the statement span additionally covers the `;`.
        assert_eq!(value, old_value);
        assert_eq!((span.start, span.end), (old_span.start, old_span.end + 1));
        let canonical = crate::format::canonical(&old);
        assert_eq!(crate::format::canonical(&new), canonical);
        assert!(!canonical.contains("let _if"), "{canonical}");
        let bytes = encode(&new).unwrap();
        let restored: Program = decode(&bytes).unwrap();
        assert_eq!(restored.functions, new.functions);
        assert_eq!(encode(&restored).unwrap(), bytes);
        assert!(decode::<Program>(&bytes[..bytes.len() - 1]).is_err());
        assert_eq!(crate::format::canonical(&restored), canonical);
        let reparsed = crate::parse(&canonical, "exit-guard.spx").unwrap();
        let Statement::Let {
            syntax: reparsed_syntax,
            name: reparsed_name,
            ..
        } = guard(&reparsed)
        else {
            panic!("canonical discard")
        };
        assert_eq!((reparsed_syntax, reparsed_name), (old_syntax, old_name));
    }
}
