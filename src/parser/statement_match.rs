//! Statement `match`: a `match` that begins a block item and has an arm
//! without a value, `Some(n) => { total += n; },`, `Some(n) => total += n,`
//! or `None => (),`.
//!
//! This is parse-level sugar for the discarded value `match` agents had to
//! spell by hand, `match o { Some(n) => { total = total + n; 0 }, None => 0, };`.
//! An arm that ends without a value yields the `i64` `0`; an assignment arm is
//! the block holding that assignment; `()` is `0`. An arm of the same `match`
//! that does end with a value keeps an integer literal or a lexical exit and
//! otherwise discards the value as the expression statement `{ value; 0 }`, so
//! arms never disagree on the discarded type. The `;` after the closing `}` is
//! optional. A `match` whose arms all end with a value is discarded as with
//! that `;` when another item of the block follows its `}`, as in
//! `match parsed { Some(n) => show(n), None => show(0), }` and then `total`:
//! its arms are untouched. A block arm may leave out its `,`, the
//! way `Some(n) => { total += n; }` is written elsewhere; the canonical text
//! has it. Canonical text is the explicit value `match` followed by `;`,
//! which parses back to the same normalized program: resolution, exhaustiveness,
//! both verifiers, cleanup plans, the semantic graph, the interpreter, and
//! native and Wasm code see exactly the `match` they already admit.
//!
//! A `match` in which every arm ends with a value is untouched, wherever it
//! stands, and a `match` that is not a block item keeps `SPX-P203` and
//! `SPX-P201` for such arms: no input that parsed before changes meaning.
//!
//! Hidden names are minted in source order, the order the canonical text mints
//! them in. Whether a value arm is discarded must therefore be known when it is
//! parsed: the arms are scanned first, as tokens, for one that is an
//! assignment, `()`, or a block that is empty or whose last item is a
//! statement (one ending in `;`, a loop, a statement `if`, or another `match`
//! with such an arm). The scan claims no block that has a value. Where it
//! cannot settle a block that parsing then finds valueless, a value arm
//! written before it is refused with the block spelling that settles it.
//!
//! A `match` on string literals is an `if` chain; with an arm without a value
//! it is discarded like the value chain followed by `;`, its canonical form.
//! With an arm that leaves, `"stop" => { break; }`, that text is read as a
//! statement `if` without the `;`, and the `match` is that statement
//! (`statement_if::exit_chain`). As the last item of an `if` branch it is the
//! value that ends the branch, and a value that is not a name is bound in
//! `if true { … }` first (`statement_if::scoped_chain`).

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::Parser;

const VALUE_HELP: &str = "a `match` with an arm that ends without a value is a statement: it yields nothing. Give every arm a value, `Some(n) => { total += n; total },`, or end the block with a value after the `match`";
const EARLIER_VALUE_HELP: &str = "an earlier arm of this `match` yields a value and this arm yields none; write the earlier arm as a block that ends in `;`, as in `Some(n) => { record(n); },`";

/// What a block knows about the `match` item it is parsing.
#[derive(Default)]
pub(super) struct StatementMatch {
    /// The `match` keyword that begins the block item being parsed.
    at: Option<usize>,
    /// The token after a `match` that has an arm without a value.
    unit_end: Option<usize>,
    /// The assignment being parsed is a match arm and ends at its `,`.
    arm_assignment: bool,
    /// The token after a `match` in which every arm has a value.
    value_end: Option<usize>,
}

/// The arms of one `match` that begins a block item.
#[derive(Default)]
pub(super) struct Arms {
    scanned: bool,
    /// An arm without a value exists, so value arms are discarded.
    statement: bool,
    /// The first value arm that was kept before any valueless arm was known.
    valued: Option<Span>,
}

impl Parser {
    /// Before a block item is parsed as an expression.
    pub(super) fn mark_statement_match(&mut self) {
        self.statement_match.at = self.at_keyword("match").then_some(self.cursor);
        self.statement_match.unit_end = None;
        self.statement_match.value_end = None;
    }

    /// `match` as an expression atom; its keyword was just consumed.
    pub(super) fn match_atom(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        if self.statement_match.at.take() != Some(self.cursor - 1) {
            return self.match_expression(start);
        }
        let mut arms = Arms::default();
        let value =
            self.match_expression_with_arm(start, |parser| parser.statement_arm(&mut arms))?;
        self.close_statement_match(&arms);
        Ok(value)
    }

    /// Before the arms of a `match` item that another route parses.
    pub(super) fn open_statement_match(&mut self) {
        self.statement_match.at = None;
        self.statement_match.unit_end = None;
        self.statement_match.value_end = None;
    }

    /// After the closing `}` of a `match` item.
    pub(super) fn close_statement_match(&mut self, arms: &Arms) {
        self.statement_match.unit_end = arms.statement.then_some(self.cursor);
        self.statement_match.value_end = (!arms.statement).then_some(self.cursor);
    }

    /// The `match` item just parsed as the statement it is, when it has an arm
    /// without a value and no `;`; otherwise the value, for the ordinary route.
    pub(super) fn unit_match_statement(
        &mut self,
        value: Expr,
        optional_tail: bool,
        branch: bool,
    ) -> Result<Result<Statement, Expr>, Diagnostic> {
        self.statement_match.at = None;
        let value_end = self.statement_match.value_end.take();
        let unit_end = self.statement_match.unit_end.take();
        let scoped = scoped(&value);
        if value_end.or(unit_end) == Some(self.cursor) && (scoped || leaves(&value)) {
            // The canonical text is the `if` chain, and a chain that leaves
            // is read as a statement where an item or the end of a loop body
            // or arm follows, and as the value that ends a branch. The
            // `match` is what its text is read as, so that the text is the
            // program. A value that is not a name is bound in a scope first.
            let terminated = usize::from(self.at(&TokenKind::Semicolon));
            let next = self.cursor + terminated;
            let ends = self.kind_at(next) == Some(&TokenKind::RBrace)
                && (terminated == 1 || (optional_tail && unit_end.is_some()));
            let item = terminated == 1 || self.begins_item(next);
            let follows = item && self.separate_from(next);
            if ends && branch && !scoped {
                self.cursor = next;
                return Ok(Err(value));
            }
            if ends || follows {
                let end = (terminated == 1).then(|| self.bump().span);
                if !scoped {
                    return Ok(Ok(self.exit_chain(value, end)));
                }
                let span = value.span;
                let ExprKind::Block { statements, tail } = value.kind else {
                    unreachable!("a scoped chain is a block");
                };
                return Ok(Ok(self.scoped_chain(statements, *tail, span, end)));
            }
        }
        let Some(end) = unit_end else {
            // Every arm has a value and the next block item begins directly
            // after the `}`: the value is discarded, as with the `;` that
            // canonical text prints. Before, this was `SPX-P106`.
            if value_end == Some(self.cursor) && self.at_next_item() {
                let start = value.span;
                return Ok(Ok(self.discard(
                    start,
                    value,
                    None,
                    LetSyntax::ExpressionStatement,
                )));
            }
            return Ok(Err(value));
        };
        if end != self.cursor {
            return Err(Diagnostic::error(
                "SPX-P203",
                "block requires a final value expression",
                value.span,
            )
            .at_path(&self.path)
            .with_help(VALUE_HELP));
        }
        if self.at(&TokenKind::Semicolon) {
            return Ok(Err(value));
        }
        if (self.at(&TokenKind::RBrace) && !optional_tail) || self.at(&TokenKind::Eof) {
            return Err(self
                .error_here("SPX-P203", "block requires a final value expression")
                .with_help(VALUE_HELP));
        }
        let start = value.span;
        Ok(Ok(self.discard(
            start,
            value,
            None,
            LetSyntax::ExpressionStatement,
        )))
    }

    fn at_next_item(&self) -> bool {
        self.begins_item(self.cursor)
    }

    /// Whether the token at `index` cannot continue the expression before it
    /// and so begins a block item or a pattern: a name or keyword other than
    /// `as` and `with`, or a literal.
    fn begins_item(&self, index: usize) -> bool {
        match self.kind_at(index) {
            Some(TokenKind::Ident(word)) => word != "as" && word != "with",
            Some(
                TokenKind::Int(_)
                | TokenKind::Int32(_)
                | TokenKind::Uint32(_)
                | TokenKind::Float(_)
                | TokenKind::Char(_)
                | TokenKind::Uint8(_)
                | TokenKind::Usize(_)
                | TokenKind::String(_),
            ) => true,
            _ => false,
        }
    }

    /// Whether a block arm may end before the token at `index` without its
    /// `,`: the next arm begins there or the `match` closes.
    fn ends_block_arm(&self, index: usize) -> bool {
        matches!(
            self.kind_at(index),
            Some(TokenKind::RBrace | TokenKind::LParen)
        ) || self.begins_item(index)
    }

    /// Whether the `(` at the cursor begins the next row of a `match` over a
    /// tuple, `(1, _) => { … } (_, 1) => …`, and not a call of the block `value`.
    pub(super) fn at_row_after_block(&self, value: &Expr) -> bool {
        matches!(value.kind, ExprKind::Block { .. })
            && self.at(&TokenKind::LParen)
            && self.kind_at(self.cursor.saturating_sub(1)) == Some(&TokenKind::RBrace)
            && self.closing_bracket(self.cursor).is_some_and(|close| {
                matches!(
                    self.kind_at(close + 1),
                    Some(TokenKind::FatArrow | TokenKind::Pipe)
                ) || self.word_at(close + 1) == "if"
            })
    }

    /// The `;` that ends an assignment, or nothing where an arm ends.
    pub(super) fn assignment_end(&mut self) -> Result<Span, Diagnostic> {
        if std::mem::take(&mut self.statement_match.arm_assignment)
            && (self.at(&TokenKind::Comma) || self.at(&TokenKind::RBrace))
        {
            return Ok(self.previous_span());
        }
        Ok(self
            .expect(&TokenKind::Semicolon, "`;` after assignment")?
            .span)
    }

    /// The value of one arm of a `match` that begins a block item.
    pub(super) fn statement_arm(&mut self, arms: &mut Arms) -> Result<Expr, Diagnostic> {
        if !arms.scanned {
            arms.scanned = true;
            arms.statement = self.valueless_arm_follows();
        }
        if self.at_unit_literal(self.cursor) {
            let open = self.bump().span;
            let span = open.merge(self.bump().span);
            self.valueless_arm(arms)?;
            return Ok(Expr {
                kind: ExprKind::Int(0),
                span,
            });
        }
        if self.at_assign_statement() {
            return self.assignment_arm(arms);
        }
        if self.statement_item_arm(self.cursor).is_some() {
            let value = self.item_arm()?;
            self.valueless_arm(arms)?;
            return Ok(value);
        }
        if !self.at(&TokenKind::LBrace) {
            let value = self.expression(0)?;
            return self.value_arm(value, arms);
        }
        // The ordinary expression route, with a block that may end without a
        // value.
        let outer = std::mem::take(&mut self.levels.height);
        let value = self.arm_block(arms);
        self.levels.height = self.levels.height.max(outer);
        match value? {
            (value, true) => self.value_arm(value, arms),
            (value, false) => Ok(value),
        }
    }

    /// An arm that is one assignment. Block arms nest, so its statement stays
    /// out of their frame.
    #[inline(never)]
    fn assignment_arm(&mut self, arms: &mut Arms) -> Result<Expr, Diagnostic> {
        let start = self.current().span;
        let mut statements = Vec::new();
        self.statement_match.arm_assignment = true;
        let assign = self.assign_statement();
        self.statement_match.arm_assignment = false;
        let mut assign = assign?;
        self.bind_own_reads(&mut assign, &mut statements);
        statements.push(assign);
        self.valueless_arm(arms)?;
        let span = start.merge(self.previous_span());
        Ok(block(statements, zero(span), span))
    }

    /// A block arm, and whether it ends with a value; then its continuation
    /// was parsed as well.
    fn arm_block(&mut self, arms: &mut Arms) -> Result<(Expr, bool), Diagnostic> {
        let start = self.bump().span;
        let (statements, tail, end) = self.block_contents(true)?;
        let span = start.merge(end);
        let Some(tail) = tail else {
            self.valueless_arm(arms)?;
            return Ok((block(statements, zero(span), span), false));
        };
        let value = self.postfix(block(statements, tail, span), true)?;
        Ok((self.binary_continuation(value, 0, true)?, true))
    }

    fn valueless_arm(&mut self, arms: &mut Arms) -> Result<(), Diagnostic> {
        if !arms.statement {
            if arms.valued.is_some() {
                return Err(self
                    .error_previous("SPX-P203", "block requires a final value expression")
                    .with_help(EARLIER_VALUE_HELP));
            }
            arms.statement = true;
        }
        Ok(())
    }

    /// An arm that ends with a value: kept in a value `match`, discarded in a
    /// statement `match` unless it is an integer literal or never completes.
    fn value_arm(&mut self, value: Expr, arms: &mut Arms) -> Result<Expr, Diagnostic> {
        let retained = |value: &Expr| {
            matches!(value.kind, ExprKind::Int(_)) || crate::ast::has_no_normal_completion(value)
        };
        if retained(&value) || matches!(&value.kind, ExprKind::Block { tail, .. } if retained(tail))
        {
            return Ok(value);
        }
        if !arms.statement {
            arms.valued.get_or_insert(value.span);
            return Ok(self.popped_arm(value));
        }
        let span = value.span;
        let statement = match self.push_statement(value, span) {
            Ok(push) => push,
            Err(value) => match self.map_update_statement(value, span)? {
                Ok(update) => update,
                Err(value) => self.discard(span, value, None, LetSyntax::ExpressionStatement),
            },
        };
        Ok(block(vec![statement], zero(span), span))
    }

    /// The `,` that ends a match arm. The last arm may leave it out, and so may
    /// an arm that is a block.
    pub(super) fn arm_comma(&mut self, value: Option<&Expr>) -> Result<(), Diagnostic> {
        if self.at(&TokenKind::RBrace) {
            return Ok(());
        }
        let block = value.is_some_and(|value| matches!(value.kind, ExprKind::Block { .. }))
            && self.kind_at(self.cursor.saturating_sub(1)) == Some(&TokenKind::RBrace);
        if block && !self.at(&TokenKind::Comma) && self.ends_block_arm(self.cursor) {
            return Ok(());
        }
        self.expect(&TokenKind::Comma, "`,` after match arm")?;
        Ok(())
    }

    fn at_unit_literal(&self, index: usize) -> bool {
        let kind = |offset: usize| self.tokens.get(index + offset).map(|token| &token.kind);
        kind(0) == Some(&TokenKind::LParen)
            && kind(1) == Some(&TokenKind::RParen)
            && matches!(kind(2), Some(TokenKind::Comma | TokenKind::RBrace))
    }

    /// Whether an arm from the cursor on, which stands after the first `=>`,
    /// ends without a value.
    fn valueless_arm_follows(&mut self) -> bool {
        self.valueless_arm_from(self.cursor)
    }

    /// Whether an arm of the arms that begin at `first`, the token after a
    /// `=>`, is an assignment, `()` or a block arm without a value. Read from
    /// the tokens alone: `false` where they do not settle it.
    fn valueless_arm_from(&mut self, first: usize) -> bool {
        let mut index = first;
        let mut depth = 0usize;
        let mut arm = true;
        while index < self.tokens.len() {
            if arm
                && depth == 0
                && (self.at_unit_literal(index)
                    || self.assignment_at(index)
                    || self.valueless_block_arm(index)
                    || self.statement_item_arm(index).is_some())
            {
                return true;
            }
            arm = false;
            match self.tokens[index].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                TokenKind::FatArrow => arm = depth == 0,
                TokenKind::Eof => break,
                _ => {}
            }
            index += 1;
        }
        false
    }

    fn assignment_at(&mut self, index: usize) -> bool {
        let cursor = std::mem::replace(&mut self.cursor, index);
        let assignment = self.at_assign_statement();
        self.cursor = cursor;
        assignment
    }

    fn kind_at(&self, index: usize) -> Option<&TokenKind> {
        self.tokens.get(index).map(|token| &token.kind)
    }

    fn word_at(&self, index: usize) -> &str {
        match self.kind_at(index) {
            Some(TokenKind::Ident(word)) => word.as_str(),
            _ => "",
        }
    }

    /// The bracket that closes the one at `open`.
    pub(super) fn closing_bracket(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut index = open;
        loop {
            match self.kind_at(index)? {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(index);
                    }
                }
                TokenKind::Eof => return None,
                _ => {}
            }
            index += 1;
        }
    }

    /// The first `{` from `index` on that stands in no other bracket.
    fn next_open_brace(&self, mut index: usize, limit: usize) -> Option<usize> {
        while index < limit {
            match self.kind_at(index)? {
                TokenKind::LBrace => return Some(index),
                TokenKind::LParen | TokenKind::LBracket => index = self.closing_bracket(index)?,
                _ => {}
            }
            index += 1;
        }
        None
    }

    /// Whether the `{` at `open` begins a block arm, one that its `,` or the
    /// next arm follows, that ends without a value.
    fn valueless_block_arm(&mut self, open: usize) -> bool {
        self.kind_at(open) == Some(&TokenKind::LBrace)
            && self.closing_bracket(open).is_some_and(|close| {
                (self.kind_at(close + 1) == Some(&TokenKind::Comma)
                    || self.ends_block_arm(close + 1))
                    && self.valueless_block(open)
            })
    }

    /// The token after an arm at `index` that is a statement `if`, or a `match`
    /// with an arm without a value, and no block around it.
    fn statement_item_arm(&mut self, index: usize) -> Option<usize> {
        if !matches!(self.word_at(index), "if" | "match") {
            return None;
        }
        let (end, statement) = self.braced_item(index, self.tokens.len())?;
        let ends = matches!(
            self.kind_at(end),
            Some(TokenKind::Comma | TokenKind::RBrace)
        );
        (statement && ends).then_some(end)
    }

    /// `'F' => match facing { North => y += 1, … },` as the block
    /// `{ match facing { … } }`, and the same with a statement `if`.
    fn item_arm(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.current().span;
        let statement = if self.at_keyword("if") {
            let start = self.bump().span;
            let test = self.if_test()?;
            match self.statement_if_after_test(start, test)? {
                super::statement_if::IfItem::Statement(statement) => statement,
                super::statement_if::IfItem::Value(value) => {
                    self.discard(start, value, None, LetSyntax::ExpressionStatement)
                }
            }
        } else {
            self.mark_statement_match();
            let value = self.expression(0)?;
            let mut statement = match self.unit_match_statement(value, true, true)? {
                Ok(statement) => statement,
                Err(value) => self.discard(start, value, None, LetSyntax::ExpressionStatement),
            };
            // A `match` over texts with an arm that leaves: in the block of
            // this arm it is the statement `if` that its text is read as,
            // under the name it has (`unit_match_statement`).
            if let Statement::Let {
                syntax,
                value,
                name_span,
                span,
                ..
            } = &mut statement
            {
                if *syntax == LetSyntax::ExpressionStatement && leaves(value) {
                    *syntax = super::statement_if::exit_chain_syntax();
                    (*name_span, *span) = (value.span, value.span);
                }
            }
            statement
        };
        let span = start.merge(self.previous_span());
        Ok(block(vec![statement], zero(span), span))
    }

    /// Whether the block at `open` is empty or its last item is a statement:
    /// one that ends in `;` and is no `return`, `break` or `continue`, a loop,
    /// a statement `if`, or a `match` with an arm without a value. `false`
    /// where the tokens do not settle it; no block that has a value is `true`.
    fn valueless_block(&mut self, open: usize) -> bool {
        let Some(close) = self.closing_bracket(open) else {
            return false;
        };
        let mut item = open + 1;
        while item < close {
            let mut index = item;
            match self.word_at(item) {
                "return" | "break" | "continue" => return false,
                "while" | "for" | "loop" | "if" | "match" => {
                    let Some((end, statement)) = self.braced_item(item, close) else {
                        return false;
                    };
                    if end >= close {
                        return statement;
                    }
                    if self.kind_at(end) == Some(&TokenKind::Semicolon) {
                        item = end + 1;
                        continue;
                    }
                    if statement {
                        item = end;
                        continue;
                    }
                    // A value that an operator may continue.
                    index = end;
                }
                _ => {}
            }
            // An item that ends at the next `;` of this block.
            let mut depth = 0usize;
            loop {
                if index >= close {
                    return false;
                }
                match &self.tokens[index].kind {
                    TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                    TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                        depth = depth.saturating_sub(1);
                    }
                    TokenKind::Semicolon if depth == 0 => break,
                    TokenKind::Ident(word)
                        if depth == 0
                            && matches!(word.as_str(), "return" | "break" | "continue") =>
                    {
                        return false;
                    }
                    _ => {}
                }
                index += 1;
            }
            item = index + 1;
        }
        true
    }

    /// The token after the loop, `if` chain or `match` whose keyword is at
    /// `start`, and whether it is a statement.
    fn braced_item(&mut self, start: usize, limit: usize) -> Option<(usize, bool)> {
        match self.word_at(start) {
            "if" => {
                let mut cursor = start + 1;
                let mut statement = false;
                loop {
                    if self.word_at(cursor) == "let" {
                        // The pattern of `if let` may hold braces.
                        while self.kind_at(cursor)? != &TokenKind::Eq {
                            cursor = match self.kind_at(cursor)? {
                                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                                    self.closing_bracket(cursor)? + 1
                                }
                                TokenKind::Eof => return None,
                                _ => cursor + 1,
                            };
                            if cursor >= limit {
                                return None;
                            }
                        }
                    }
                    let open = self.next_open_brace(cursor, limit)?;
                    statement |= self.valueless_block(open);
                    cursor = self.closing_bracket(open)? + 1;
                    if self.word_at(cursor) != "else" {
                        // Without a final `else` it yields nothing.
                        return Some((cursor, true));
                    }
                    cursor += 1;
                    if self.word_at(cursor) == "if" {
                        cursor += 1;
                        continue;
                    }
                    if self.kind_at(cursor) != Some(&TokenKind::LBrace) {
                        return None;
                    }
                    statement |= self.valueless_block(cursor);
                    return Some((self.closing_bracket(cursor)? + 1, statement));
                }
            }
            "match" => {
                let open = self.next_open_brace(start + 1, limit)?;
                let close = self.closing_bracket(open)?;
                // The first arm's value stands after the first `=>`.
                let mut first = open + 1;
                let mut depth = 0usize;
                while first < close {
                    match self.tokens[first].kind {
                        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                        TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                            depth = depth.saturating_sub(1);
                        }
                        TokenKind::FatArrow if depth == 0 => break,
                        _ => {}
                    }
                    first += 1;
                }
                let statement = first < close && self.valueless_arm_from(first + 1);
                Some((close + 1, statement))
            }
            "loop" if self.kind_at(start + 1) != Some(&TokenKind::LBrace) => None,
            _ => {
                let open = self.next_open_brace(start + 1, limit)?;
                Some((self.closing_bracket(open)? + 1, true))
            }
        }
    }
}

/// Whether `value` is an `if` chain with a lexical exit that may also
/// complete: what a `match` over texts with an arm such as `{ break; }` is.
fn leaves(value: &Expr) -> bool {
    let block = |branch: &Expr| matches!(branch.kind, ExprKind::Block { .. });
    matches!(&value.kind, ExprKind::If { then_branch, else_branch, .. }
        if block(then_branch) && block(else_branch))
        && value.contains_lexical_exit()
        && !crate::ast::has_no_normal_completion(value)
}

/// Whether `value` is `{ let _if1 = …; chain }` with a chain that `leaves`:
/// a `match` over the texts of a value that is not a name, or over a tuple.
fn scoped(value: &Expr) -> bool {
    let ExprKind::Block { statements, tail } = &value.kind else {
        return false;
    };
    let generated = |statement: &Statement| {
        matches!(statement, Statement::Let {
            syntax: LetSyntax::Authored,
            name,
            mutable: false,
            ..
        } if crate::ast::expression_statement::is_generated_name(name))
    };
    !statements.is_empty() && statements.iter().all(generated) && leaves(tail)
}

fn block(statements: Vec<Statement>, tail: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
        span,
    }
}

/// The `0` a valueless arm yields, placed at the arm's last byte.
fn zero(arm: Span) -> Expr {
    super::statement_if::zero_at_end(arm)
}
