//! Intermediate scalar expression statements use the ordinary immutable Let.
use super::statement_if::{IfItem, OpenChain};
use super::{for_loop, statement_if, Parser};
use crate::ast::{AuditedCall, Expr, ExprKind, LetSyntax, Span, Statement};
use crate::diagnostic::{Diagnostic, RelatedLocation};
use crate::lexer::{lex, TokenKind};
impl Parser {
    pub(super) fn scalar_statement(
        &mut self,
        value: Expr,
        optional_tail: bool,
    ) -> Result<IfItem, Diagnostic> {
        if !self.at(&TokenKind::Semicolon) {
            return Ok(IfItem::Value(value));
        }
        let end = self.bump().span;
        let value = match self.push_statement(value, end) {
            Ok(push) => return Ok(IfItem::Statement(push)),
            Err(value) => value,
        };
        let value = match self.map_update_statement(value, end)? {
            Ok(update) => return Ok(IfItem::Statement(update)),
            Err(value) => value,
        };
        // A block that needs no value may end with `f(x);`.
        if (self.at(&TokenKind::RBrace) && !optional_tail) || self.at(&TokenKind::Eof) {
            return Err(self.expression_statement(&value));
        }
        Ok(IfItem::Statement(Statement::Let {
            syntax: LetSyntax::ExpressionStatement,
            name: self.discard_name(),
            name_span: value.span,
            mutable: false,
            declared: None,
            span: value.span.merge(end),
            value,
        }))
    }
}

impl Parser {
    /// The statement behind `@audit("reason")` that is no `unsafe` block:
    /// `f(x);` or `let name = f(x);`. The reason is source provenance only.
    pub(super) fn audited_call(
        &mut self,
        reason: String,
        attribute: Span,
    ) -> Result<Statement, Diagnostic> {
        let refuse = |parser: &Self, message| {
            Diagnostic::error("SPX-N103", message, attribute)
                .at_path(&parser.path)
                .with_help("write `@audit(\"reason\") f(x);`, `@audit(\"reason\") let name = f(x);` or `@audit(\"summary\") unsafe { ... }`")
        };
        if reason.trim().is_empty() {
            return Err(refuse(self, "@audit needs a reason, not only spaces"));
        }
        let mut statement = if self.at_keyword("let") {
            self.let_statement()?
        } else {
            let value = self.expression(0)?;
            if !self.at(&TokenKind::Semicolon) {
                return Err(refuse(self, "@audit covers a statement that ends with `;`"));
            }
            let end = self.bump().span;
            Statement::Let {
                syntax: LetSyntax::ExpressionStatement,
                name: self.discard_name(),
                name_span: value.span,
                mutable: false,
                declared: None,
                span: value.span.merge(end),
                value,
            }
        };
        if let Statement::Let {
            syntax,
            value,
            span,
            ..
        } = &mut statement
        {
            if AuditedCall::call(value).is_none() {
                return Err(refuse(self, "@audit covers exactly one call"));
            }
            *span = attribute.merge(*span);
            *syntax = LetSyntax::Audited(Box::new(AuditedCall {
                reason,
                discarded: *syntax == LetSyntax::ExpressionStatement,
            }));
        }
        Ok(statement)
    }
}

/// The statements, optional final expression and closing `}` span of a block.
pub(super) type BlockContents = (Vec<Statement>, Option<Expr>, Span);

/// A block whose `{` was consumed and whose items are still being parsed.
struct OpenBlock {
    statements: Vec<Statement>,
    trailing_if: Option<usize>,
    optional_tail: bool,
    /// A branch of a statement `if`, not a loop body or a match arm.
    branch: bool,
}

impl OpenBlock {
    fn new(optional_tail: bool) -> Self {
        Self {
            statements: Vec::new(),
            trailing_if: None,
            optional_tail,
            branch: false,
        }
    }

    fn branch() -> Self {
        Self {
            branch: true,
            ..Self::new(true)
        }
    }
}

/// A statement `if` chain waiting on its open branch block.
struct Pending {
    /// The block the `if` item belongs to and the cursor at its `if`; `None`
    /// only for a chain whose caller parsed the condition itself.
    parent: Option<(OpenBlock, usize)>,
    chain: OpenChain,
}

/// How the bottom frame of `Parser::settle_frames` completed.
enum Settled {
    Block(Result<BlockContents, Diagnostic>),
    If(Result<IfItem, Diagnostic>),
}

impl Parser {
    /// The statements and final expression of a block whose `{` was consumed,
    /// through its `}`. Only a statement `if` branch passes `optional_tail`.
    pub(super) fn block_contents(
        &mut self,
        optional_tail: bool,
    ) -> Result<BlockContents, Diagnostic> {
        match self.settle_frames(Vec::new(), OpenBlock::new(optional_tail)) {
            Settled::Block(contents) => contents,
            Settled::If(_) => unreachable!("every chain under a block root has a parent block"),
        }
    }

    /// Finish a statement `if` chain whose first branch `{` was consumed.
    pub(super) fn settle_statement_if(&mut self, chain: OpenChain) -> Result<IfItem, Diagnostic> {
        let root = vec![Pending {
            parent: None,
            chain,
        }];
        match self.settle_frames(root, OpenBlock::branch()) {
            Settled::If(item) => item,
            Settled::Block(_) => unreachable!("the root chain settles before its branch blocks"),
        }
    }

    /// Statement `if` branches nest blocks through explicit `Pending` frames
    /// rather than native recursion: each frame is the exact suspended state of
    /// the former `block_contents` -> `statement_if` -> branch -> `block_contents`
    /// cycle, resumed in the same order with the same results and diagnostics.
    /// Only the statement `if` cycle moves to the heap; every other construct
    /// parses as before.
    fn settle_frames(&mut self, mut pending: Vec<Pending>, mut block: OpenBlock) -> Settled {
        loop {
            let mut closed = match self.block_items(&mut block) {
                Ok(Some(contents)) => Ok(contents),
                Ok(None) => {
                    let checkpoint = self.cursor;
                    match self.statement_if_open() {
                        Ok(chain) => {
                            let parent = std::mem::replace(&mut block, OpenBlock::branch());
                            pending.push(Pending {
                                parent: Some((parent, checkpoint)),
                                chain,
                            });
                            continue;
                        }
                        Err(diagnostic) => Err(diagnostic),
                    }
                }
                Err(diagnostic) => Err(diagnostic),
            };
            // Deliver the closed block to the chains waiting on it, until a
            // chain opens another branch or a parent block resumes its items.
            loop {
                let Some(top) = pending.last_mut() else {
                    return Settled::Block(closed);
                };
                let item = match self.statement_if_resume(&mut top.chain, closed) {
                    Ok(None) => {
                        block = OpenBlock::branch();
                        break;
                    }
                    Ok(Some(item)) => Ok(item),
                    Err(diagnostic) => Err(diagnostic),
                };
                let parent = pending.pop().and_then(|frame| frame.parent);
                let Some((mut parent, checkpoint)) = parent else {
                    return Settled::If(item);
                };
                closed = match self.block_after_if(&mut parent, checkpoint, item) {
                    Ok(None) => {
                        block = parent;
                        break;
                    }
                    Ok(Some(contents)) => Ok(contents),
                    Err(diagnostic) => Err(diagnostic),
                };
            }
        }
    }

    /// Take a finished `if` item into its block. `Some` is the block's
    /// contents when the item was its final value.
    fn block_after_if(
        &mut self,
        block: &mut OpenBlock,
        checkpoint: usize,
        item: Result<IfItem, Diagnostic>,
    ) -> Result<Option<BlockContents>, Diagnostic> {
        match item? {
            statement_if::IfItem::Statement(statement) => {
                block.statements.push(statement);
                block.trailing_if = Some(checkpoint);
            }
            statement_if::IfItem::Value(tail) => {
                // A terminated exit guard still needs a following item.
                let last = block.optional_tail && !tail.contains_lexical_exit();
                match self.scalar_statement(tail, last)? {
                    statement_if::IfItem::Statement(statement) => {
                        block.statements.push(statement);
                        block.trailing_if = None;
                    }
                    statement_if::IfItem::Value(tail) => {
                        let statements = std::mem::take(&mut block.statements);
                        return self.block_tail_end(statements, tail).map(Some);
                    }
                }
            }
        }
        Ok(None)
    }

    /// Parse block items until the block closes (`Some`) or an `if` item
    /// starts at the cursor (`None`).
    fn block_items(&mut self, block: &mut OpenBlock) -> Result<Option<BlockContents>, Diagnostic> {
        loop {
            if self.explicit_lexical_exits && self.at_lexical_exit() {
                let tail = self.lexical_exit_tail()?;
                let end = self.return_end()?;
                let statements = std::mem::take(&mut block.statements);
                return Ok(Some((statements, Some(tail), end)));
            }
            if self.at_keyword("if") {
                return Ok(None);
            }
            match self.plain_item(block)? {
                PlainItem::Taken => continue,
                PlainItem::End => return self.block_end(block).map(Some),
                PlainItem::Expression => {}
            }
            self.mark_statement_match();
            let value = self.expression(0)?;
            if let Some(contents) = self.expression_item(block, value)? {
                return Ok(Some(contents));
            }
        }
    }

    /// A statement that begins with its own word or writes to a place. The
    /// blocks of an expression nest through `block_items`, so what a statement
    /// needs stays out of its frame.
    #[inline(never)]
    fn plain_item(&mut self, block: &mut OpenBlock) -> Result<PlainItem, Diagnostic> {
        if self.at_tuple_statement() {
            self.tuple_statement(&mut block.statements)?;
            block.trailing_if = None;
            return Ok(PlainItem::Taken);
        }
        if self.collection_change(&mut block.statements)? {
            block.trailing_if = None;
            return Ok(PlainItem::Taken);
        }
        let statement = if self.at_keyword("let") {
            self.let_statement()?
        } else if self.at_assign_statement() {
            let mut assign = self.assign_statement()?;
            self.bind_own_reads(&mut assign, &mut block.statements);
            assign
        } else if self.at_unsafe_statement() {
            self.unsafe_statement()?
        } else if self.at_keyword("while") || self.at_loop() {
            self.while_statement(&mut block.statements)?
        } else if self.at_keyword("for") {
            for_loop::parse(self, &mut block.statements)?;
            block.trailing_if = None;
            return Ok(PlainItem::Taken);
        } else {
            if self.at(&TokenKind::RBrace) {
                return Ok(PlainItem::End);
            }
            if let Some(diagnostic) = self.foreign_statement() {
                return Err(diagnostic);
            }
            return Ok(PlainItem::Expression);
        };
        self.push_item(block, statement);
        Ok(PlainItem::Taken)
    }

    fn push_item(&mut self, block: &mut OpenBlock, mut statement: Statement) {
        let popped = self.popped(&mut statement);
        block.statements.push(statement);
        block.statements.extend(popped);
        block.trailing_if = None;
    }

    /// An expression that begins a block item: a statement, or the value that
    /// closes the block.
    #[inline(never)]
    fn expression_item(
        &mut self,
        block: &mut OpenBlock,
        value: Expr,
    ) -> Result<Option<BlockContents>, Diagnostic> {
        let value = match self.unit_match_statement(value, block.optional_tail, block.branch)? {
            Ok(statement) => {
                block.statements.push(statement);
                block.trailing_if = None;
                return Ok(None);
            }
            Err(value) => value,
        };
        match self.scalar_statement(value, block.optional_tail)? {
            statement_if::IfItem::Statement(statement) => {
                self.push_item(block, statement);
                Ok(None)
            }
            statement_if::IfItem::Value(value) => {
                let statements = std::mem::take(&mut block.statements);
                self.block_tail_end(statements, value).map(Some)
            }
        }
    }

    /// The end of a block at its closing brace.
    #[inline(never)]
    fn block_end(&mut self, block: &mut OpenBlock) -> Result<BlockContents, Diagnostic> {
        if block.optional_tail {
            let statements = std::mem::take(&mut block.statements);
            let end = self.bump().span;
            return Ok((statements, None, end));
        }
        if let Some(checkpoint) = block.trailing_if {
            return Err(self.valueless_tail_if(checkpoint));
        }
        Err(self.error_here("SPX-P203", "block requires a final value expression"))
    }

    /// A statement that writes into an entry, a row or a cell of a named
    /// collection. Every kind of block asks here before a plain assignment.
    pub(super) fn collection_change(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<bool, Diagnostic> {
        Ok(self.map_assignment(statements)?
            || self.row_vector_change(statements)?
            || self.row_assignment(statements)?
            || self.cell_assignment(statements)?)
    }

    pub(super) fn block_tail_end(
        &mut self,
        statements: Vec<Statement>,
        tail: Expr,
    ) -> Result<BlockContents, Diagnostic> {
        if self.take(&TokenKind::Semicolon) {
            return Err(self.expression_statement(&tail));
        }
        if self.at_implied_zero() {
            return Err(self.forgotten_result());
        }
        let end = self
            .expect(&TokenKind::RBrace, "`}` after block")
            .map_err(|diagnostic| {
                // A new line can start a negation after a call statement.
                // Keep the macro hint for a bang following the name itself.
                let previous = &self.tokens[self.cursor.saturating_sub(1)];
                if self.at(&TokenKind::Bang)
                    && matches!(
                        tail.kind,
                        ExprKind::Call { .. } | ExprKind::MethodCall { .. }
                    )
                    && previous.kind == TokenKind::RParen
                    && previous.span.start < previous.span.end
                    && previous.span.line < self.current().span.line
                {
                    let hint = diagnostic.with_help(
                        "insert `;` after the preceding call to start a new expression with `!`",
                    );
                    if self.reordered {
                        return hint;
                    }
                    hint.with_related(RelatedLocation {
                        span: previous.span,
                        label: CALL_END.into(),
                        path: None,
                        owner: None,
                    })
                } else {
                    diagnostic
                }
            })?
            .span;
        Ok((statements, Some(tail), end))
    }
}

/// What `plain_item` found at the start of a block item.
enum PlainItem {
    Taken,
    End,
    Expression,
}

const CALL_END: &str = "the preceding call ends here";

impl Diagnostic {
    /// Confirm the parser's call boundary against the written tokens, including
    /// any intervening comments. The caller must still check the candidate.
    #[doc(hidden)]
    pub fn call_separator(&self, source: &str) -> Option<usize> {
        let bang = self.span?;
        if self.code != "SPX-P106"
            || self.message != "expected `}` after block"
            || source.get(bang.start..bang.end)? != "!"
        {
            return None;
        }
        let close = self.shown_related().find(|r| r.label == CALL_END)?.span;
        let tokens = lex(source, self.path.as_deref()?).ok()?;
        tokens.windows(2).find_map(|pair| {
            (pair[0].kind == TokenKind::RParen
                && pair[0].span == close
                && pair[1].kind == TokenKind::Bang
                && pair[1].span == bang
                && close.line < bang.line)
                .then_some(close.end)
        })
    }
}
