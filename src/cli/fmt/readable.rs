//! `fmt --readable`: the canonical text with its long lines broken for people.
//!
//! The projection starts from the canonical text and only replaces blanks
//! between two tokens of one line with a line break. Every token, its order
//! and every comment stay, so the program, its identities and its evaluation
//! order cannot change, and `semaprax fmt` prints the canonical text again.
//! Both facts are checked before a text is returned. A line that fits
//! [`WIDTH`] keeps its canonical bytes. `docs/CANONICAL-COMMENTS-V1.md` owns
//! the contract.

use std::io::{self, Write as _};
use std::path::Path;

use semaprax::ast::Span;
use semaprax::diagnostic::{terminal_field, Diagnostic};
use semaprax::lexer::{lex_with_comments, Token, TokenKind};
use serde_json::json;

use super::{preview::digest, FmtInput, FmtOptions, Formatted, Output};

/// A longer line is broken, counted in Unicode scalar values.
pub(super) const WIDTH: usize = 100;
const STEP: usize = 4;
/// Delimiters nested deeper than this stay on one line.
const MAX_DEPTH: usize = 48;

/// The arguments behind `--readable`.
pub(super) fn invocation(args: &[String]) -> Result<(FmtOptions, Output), u8> {
    let (selected, print) = match args {
        [selected @ .., print, json] if print == "--print" && json == "--json" => {
            (selected, Some(Output::PrintJson))
        }
        [selected @ .., print] if print == "--print" => (selected, Some(Output::Print)),
        _ => (args, None),
    };
    let (options, output) = match print {
        Some(output) => (super::parse(selected)?, output),
        None if selected.first().is_some_and(|one| one == "--readable") => {
            return Err(usage());
        }
        None => super::invocation(selected)?,
    };
    let selects_sources = matches!(options.input, FmtInput::Source(_) | FmtInput::Project(_));
    if !selects_sources || (print.is_some() && options.check) {
        return Err(usage());
    }
    let options = FmtOptions {
        input: FmtInput::Readable(Box::new(options.input)),
        check: options.check,
    };
    Ok((options, output))
}

fn usage() -> u8 {
    eprintln!(
        "fmt --readable requires <file>|<dir>|semaprax.toml \
         [--check [--json|--edits|--batch]|--print [--json]]"
    );
    2
}

/// The readable text of `canonical`. `again` is the formatter that printed
/// `canonical`. A Project admits one text only (`exact`). A file alone may keep
/// a spelling of its source, so there the complete texts are compared.
pub(super) fn project(
    canonical: &str,
    path: &Path,
    exact: bool,
    again: impl Fn(&str) -> Result<String, Diagnostic>,
) -> Result<String, Diagnostic> {
    let refused = || {
        let start = Span {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        };
        Diagnostic::error(
            "SPX-P106",
            "`fmt --readable` has no text for this file that is read back as it",
            start,
        )
        .at_path(path.display().to_string())
        .with_help("the file is unchanged. Run `semaprax fmt` for its canonical text")
    };
    let text = layout(canonical).ok_or_else(refused)?;
    if text == canonical {
        return Ok(text);
    }
    let back = again(&text)?;
    if back != canonical {
        let full = |text: &str| semaprax::formatted_in_project(text, path);
        if exact
            || full(&text)? != full(canonical)?
            || layout(&back).as_deref() != Some(text.as_str())
        {
            return Err(refused());
        }
    }
    Ok(text)
}

/// Print the readable texts without writing a file: the text itself, with a
/// heading for each source of a Project, or one JSON document.
pub(super) fn print(
    files: &[Formatted],
    canonical: &[String],
    root: Option<&Path>,
    output: Output,
) -> Result<(), u8> {
    let name = |file: &Formatted| {
        let path = root.and_then(|root| file.path.strip_prefix(root).ok());
        path.unwrap_or(&file.path).to_string_lossy().into_owned()
    };
    let mut text = String::new();
    if output == Output::PrintJson {
        let sources: Vec<_> = files
            .iter()
            .zip(canonical)
            .map(|(file, canonical)| {
                let widths = || file.canonical.lines().map(|line| line.chars().count());
                json!({"path":name(file),"source_sha256":digest(&file.source),
                    "canonical_sha256":digest(canonical),"readable_sha256":digest(&file.canonical),
                    "max_width":widths().max().unwrap_or(0),
                    "over_target":widths().filter(|width| *width > WIDTH).count(),
                    "text":file.canonical})
            })
            .collect();
        let document = json!({"schema":"semaprax.fmt-readable.v1","target_width":WIDTH,
            "checked":files.len(),"sources":sources});
        text = format!("{document}\n");
    } else {
        for file in files {
            if root.is_some() {
                text.push_str(&format!("// ==== {} ====\n", terminal_field(&name(file))));
            }
            text.push_str(&file.canonical);
        }
    }
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|_| 1)
}

/// `source` with every line over [`WIDTH`] broken where its syntax allows, or
/// `None` when the result would not hold the same tokens and comments.
pub(super) fn layout(source: &str) -> Option<String> {
    let (mut tokens, comments) = lex_with_comments(source, "readable.spx").ok()?;
    tokens.retain(|token| token.kind != TokenKind::Eof);
    let mut printer = Printer::new(source, &tokens);
    let mut copied = 0;
    let mut first = 0;
    while first < tokens.len() {
        // The tokens of one line. A comment ends its line, so none is inside.
        let mut end = first + 1;
        while end < tokens.len() && !printer.blank(end).contains('\n') {
            end += 1;
        }
        let start = tokens[first].span.start;
        printer.output.push_str(source.get(copied..start)?);
        let before = &source[..start];
        let indent = before[before.rfind('\n').map_or(0, |at| at + 1)..]
            .chars()
            .count();
        printer.column = indent;
        printer.link(first, end);
        printer.layout(first, end, indent, indent + STEP, WIDTH);
        copied = tokens[end - 1].span.end;
        first = end;
    }
    printer.output.push_str(source.get(copied..)?);
    let output = printer.output;
    let (mut again, kept) = lex_with_comments(&output, "readable.spx").ok()?;
    again.retain(|token| token.kind != TokenKind::Eof);
    let same = tokens.len() == again.len()
        && tokens.iter().zip(&again).all(|(a, b)| a.kind == b.kind)
        && comments.items.len() == kept.items.len()
        && comments
            .items
            .iter()
            .zip(&kept.items)
            .all(|(a, b)| a.text == b.text && a.own_line == b.own_line);
    same.then_some(output)
}

struct Printer<'a> {
    source: &'a str,
    tokens: &'a [Token],
    /// Scalar offsets of the start and the end of every token.
    places: Vec<(usize, usize)>,
    /// The closing token of a delimiter that closes on its own line.
    close: Vec<Option<usize>>,
    /// Whether the token is the `>` of type arguments.
    closes_types: Vec<bool>,
    output: String,
    column: usize,
    depth: usize,
}

impl<'a> Printer<'a> {
    fn new(source: &'a str, tokens: &'a [Token]) -> Self {
        let (mut bytes, mut scalars) = (0, 0);
        let mut advance = |to: usize| {
            scalars += source[bytes..to].chars().count();
            bytes = to;
            scalars
        };
        let places = tokens
            .iter()
            .map(|token| (advance(token.span.start), advance(token.span.end)))
            .collect();
        Self {
            source,
            tokens,
            places,
            close: vec![None; tokens.len()],
            closes_types: vec![false; tokens.len()],
            output: String::with_capacity(source.len() + source.len() / 4),
            column: 0,
            depth: 0,
        }
    }

    /// Pair the delimiters and the type arguments of the line `first..end`.
    fn link(&mut self, first: usize, end: usize) {
        let mut open = Vec::new();
        for at in first..end {
            match self.tokens[at].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => open.push(at),
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    if let Some(start) = open.pop() {
                        self.close[start] = Some(at);
                    }
                }
                TokenKind::Lt => {
                    if let Some(close) = self.type_arguments(at, first, end) {
                        self.close[at] = Some(close);
                        self.closes_types[close] = true;
                    }
                }
                _ => {}
            }
        }
    }

    /// The `>` of the type arguments that the `<` at `open` starts: one that
    /// touches the name before it, where a comparison has blanks around it.
    fn type_arguments(&self, open: usize, first: usize, end: usize) -> Option<usize> {
        let named = open > first
            && matches!(
                self.tokens[open - 1].kind,
                TokenKind::Ident(_) | TokenKind::ColonColon
            );
        if !named || !self.blank(open).is_empty() {
            return None;
        }
        let mut depth = 0usize;
        for at in open..end {
            match self.tokens[at].kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                TokenKind::Ident(_)
                | TokenKind::Dot
                | TokenKind::ColonColon
                | TokenKind::Comma
                | TokenKind::LParen
                | TokenKind::RParen
                | TokenKind::Arrow => {}
                _ => return None,
            }
        }
        None
    }

    /// The blanks (and comments) before a token.
    fn blank(&self, at: usize) -> &'a str {
        let start = match at {
            0 => 0,
            _ => self.tokens[at - 1].span.end,
        };
        &self.source[start..self.tokens[at].span.start]
    }

    fn word(&self, at: usize) -> Option<&'a str> {
        match &self.tokens.get(at)?.kind {
            TokenKind::Ident(word) => Some(word),
            _ => None,
        }
    }

    /// The token behind the one at `at`, or behind what it encloses.
    fn next(&self, at: usize) -> usize {
        self.close[at].unwrap_or(at) + 1
    }

    fn width(&self, first: usize, end: usize) -> usize {
        self.places[end - 1].1 - self.places[first].0
    }

    fn flat(&mut self, first: usize, end: usize) {
        let text = self.tokens[first].span.start..self.tokens[end - 1].span.end;
        self.output.push_str(&self.source[text]);
        self.column += self.width(first, end);
    }

    fn gap(&mut self, at: usize) {
        let blank = self.blank(at);
        self.output.push_str(blank);
        self.column += blank.chars().count();
    }

    fn newline(&mut self, indent: usize) {
        self.output.push('\n');
        self.output.extend(std::iter::repeat_n(' ', indent));
        self.column = indent;
    }

    /// Print `first..end` at the current column. A delimiter closes at
    /// `indent` and a line that an operator starts stands at `hang`. Returns
    /// whether the outermost break is one before an operator.
    fn layout(
        &mut self,
        first: usize,
        end: usize,
        indent: usize,
        hang: usize,
        limit: usize,
    ) -> bool {
        if first >= end {
            return false;
        }
        if self.column + self.width(first, end) <= limit || self.depth >= MAX_DEPTH {
            self.flat(first, end);
            return false;
        }
        if let Some(value) = self.arm_value(first, end) {
            let broken = self.layout(first, value, indent, hang, limit.saturating_sub(2));
            self.gap(value);
            return self.layout(value, end, indent, hang, limit) || broken;
        }
        let breaks = self.operators(first, end);
        if breaks.is_empty() {
            self.pieces(first, end, indent, hang, limit);
            return false;
        }
        self.layout(first, breaks[0], indent, hang + STEP, limit);
        for (index, at) in breaks.iter().enumerate() {
            let until = breaks.get(index + 1).copied().unwrap_or(end);
            self.newline(hang);
            self.layout(*at, until, hang, hang + STEP, limit);
        }
        true
    }

    /// The start of the value of a match arm, behind its `=>`.
    fn arm_value(&self, first: usize, end: usize) -> Option<usize> {
        let mut at = first;
        while at < end {
            if self.tokens[at].kind == TokenKind::FatArrow {
                return (at + 1 < end).then_some(at + 1);
            }
            at = self.next(at);
        }
        None
    }

    /// The body of the `if`, `while`, `for` or `match` at `at`. A guard has
    /// none, and neither has a word that is a field or a method.
    fn body(&self, at: usize, end: usize) -> Option<usize> {
        if !matches!(self.word(at)?, "if" | "while" | "for" | "match")
            || (at > 0 && self.tokens[at - 1].kind == TokenKind::Dot)
        {
            return None;
        }
        let mut next = at + 1;
        while next < end {
            if self.tokens[next].kind == TokenKind::LBrace {
                return Some(next);
            }
            next = self.next(next);
        }
        None
    }

    /// The loosest operators outside every delimiter and every header. Breaking
    /// before all of one level shows the precedence that the tokens have.
    fn operators(&self, first: usize, end: usize) -> Vec<usize> {
        let mut loosest = u8::MAX;
        let mut found = Vec::new();
        let mut at = first;
        while at < end {
            if let Some(body) = self.body(at, end) {
                at = self.next(body);
                continue;
            }
            if at > first {
                if let Some(level) = self.level(at) {
                    if level < loosest {
                        loosest = level;
                        found.clear();
                    }
                    if level == loosest {
                        found.push(at);
                    }
                }
            }
            at = self.next(at);
        }
        found
    }

    /// How loosely the operator between two operands binds. The clauses of a
    /// loop header are looser than all of its operators.
    fn level(&self, at: usize) -> Option<u8> {
        if !self.ends_operand(at - 1)
            || self.blank(at).is_empty()
            || at + 1 >= self.tokens.len()
            || self.blank(at + 1).is_empty()
        {
            return None;
        }
        Some(match &self.tokens[at].kind {
            TokenKind::Ident(word) if word == "invariant" || word == "decreases" => 0,
            TokenKind::OrOr => 1,
            TokenKind::AndAnd => 2,
            TokenKind::EqEq | TokenKind::BangEq => 3,
            TokenKind::Lt | TokenKind::Le | TokenKind::Gt | TokenKind::Ge => 4,
            TokenKind::Pipe => 5,
            TokenKind::Caret => 6,
            TokenKind::Amp => 7,
            TokenKind::Plus | TokenKind::Minus => 9,
            TokenKind::Star | TokenKind::Slash | TokenKind::Percent => 10,
            _ => return None,
        })
    }

    fn ends_operand(&self, at: usize) -> bool {
        match &self.tokens[at].kind {
            TokenKind::Ident(word) => !matches!(
                word.as_str(),
                "if" | "else"
                    | "while"
                    | "match"
                    | "for"
                    | "in"
                    | "let"
                    | "mut"
                    | "own"
                    | "borrow"
                    | "once"
                    | "return"
                    | "yield"
                    | "fn"
                    | "requires"
                    | "ensures"
                    | "invariant"
                    | "decreases"
            ),
            TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
            | TokenKind::Question
            | TokenKind::String(_) => true,
            TokenKind::Gt => self.closes_types[at],
            kind => number(kind),
        }
    }

    /// Print a line without an operator to break at: its headers and bodies,
    /// and the delimiters that do not fit.
    fn pieces(&mut self, first: usize, end: usize, indent: usize, hang: usize, limit: usize) {
        let mut at = first;
        while at < end {
            if at > first {
                self.gap(at);
            }
            if let Some(body) = self.body(at, end) {
                self.flat(at, at + 1);
                self.gap(at + 1);
                let broken = self.layout(at + 1, body, indent, hang, limit.saturating_sub(2));
                if broken {
                    self.newline(indent);
                } else {
                    self.gap(body);
                }
                self.group(body, indent);
                at = self.next(body);
                continue;
            }
            let next = self.next(at);
            // Only a group needs lookahead. Walking the remaining tokens
            // at every word would rescan long unbreakable runs quadratically.
            if !self.encloses(at) {
                self.flat(at, next);
                at = next;
                continue;
            }
            let forced = self.tokens[at].kind == TokenKind::LBrace
                && at > 0
                && matches!(self.word(at - 1), Some("else" | "unsafe"));
            // What follows up to the next place that can break stays behind it.
            let mut until = next;
            while until < end && !self.encloses(until) {
                until = self.next(until);
            }
            let until = if until < end { until + 1 } else { end };
            if forced || self.column + self.width(at, until) > limit {
                self.group(at, indent);
            } else {
                self.flat(at, next);
            }
            at = next;
        }
    }

    /// Whether the token opens a delimiter that can be broken. One token alone
    /// in parentheses, such as an identity, gains nothing from a line.
    fn encloses(&self, at: usize) -> bool {
        let Some(close) = self.close[at] else {
            return false;
        };
        match self.tokens[at].kind {
            TokenKind::LBrace => close > at + 1,
            TokenKind::LParen | TokenKind::LBracket => close > at + 2,
            _ => false,
        }
    }

    /// Print what a delimiter encloses on lines of its own.
    fn group(&mut self, open: usize, indent: usize) {
        self.flat(open, open + 1);
        let Some(close) = self.close[open].filter(|close| *close > open + 1) else {
            // A body that is open at the end of the line, or an empty one.
            if let Some(close) = self.close[open] {
                self.gap(close);
                self.flat(close, close + 1);
            }
            return;
        };
        self.depth += 1;
        let inner = indent + STEP;
        let items = self.items(open, close);
        let numbers = items.len() > 1 && items.iter().all(|item| self.is_number(*item));
        for (index, (first, end)) in items.into_iter().enumerate() {
            if numbers && index > 0 && self.column + 1 + self.width(first, end) <= WIDTH {
                self.gap(first);
            } else {
                self.newline(inner);
            }
            self.layout(first, end, inner, inner + STEP, WIDTH);
        }
        self.depth -= 1;
        self.newline(indent);
        self.flat(close, close + 1);
    }

    /// Whether an item is a number, with its sign and its comma.
    fn is_number(&self, (first, end): (usize, usize)) -> bool {
        self.tokens[first..end]
            .iter()
            .all(|token| number(&token.kind) || token.kind == TokenKind::Comma)
            || (self.tokens[first].kind == TokenKind::Minus
                && end > first + 1
                && self.is_number((first + 1, end)))
    }

    /// The statements of a block, or the elements of a list, each with the
    /// `;` or `,` behind it.
    fn items(&self, open: usize, close: usize) -> Vec<(usize, usize)> {
        let mut statements = false;
        let mut elements = self.tokens[open].kind != TokenKind::LBrace
            || (self.word(open + 1).is_some() && self.tokens[open + 2].kind == TokenKind::Colon);
        let mut at = open + 1;
        while at < close {
            match self.tokens[at].kind {
                TokenKind::Semicolon => statements = true,
                TokenKind::Comma | TokenKind::FatArrow => elements = true,
                _ => {}
            }
            at = self.next(at);
        }
        let block = self.tokens[open].kind == TokenKind::LBrace && (statements || !elements);
        let mut items = Vec::new();
        let (mut first, mut at) = (open + 1, open + 1);
        while at < close {
            let next = self.next(at);
            let ends = if block {
                self.tokens[at].kind == TokenKind::Semicolon
                    || (self.tokens[at].kind == TokenKind::LBrace
                        && next < close
                        && self.starts_statement(next))
            } else {
                self.tokens[at].kind == TokenKind::Comma
            };
            if ends {
                items.push((first, next));
                first = next;
            }
            at = next;
        }
        if first < close {
            items.push((first, close));
        }
        items
    }

    /// Whether the token behind a `}` of a block starts another statement.
    fn starts_statement(&self, at: usize) -> bool {
        match &self.tokens[at].kind {
            TokenKind::Ident(word) => !matches!(
                word.as_str(),
                "else" | "with" | "as" | "invariant" | "decreases"
            ),
            TokenKind::Minus => self.blank(at + 1).is_empty(),
            TokenKind::At
            | TokenKind::Bang
            | TokenKind::Tilde
            | TokenKind::LParen
            | TokenKind::LBracket
            | TokenKind::String(_) => true,
            kind => number(kind),
        }
    }
}

fn number(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Int(_)
            | TokenKind::IntMinMagnitude
            | TokenKind::Int32(_)
            | TokenKind::Uint32(_)
            | TokenKind::Int32MinMagnitude
            | TokenKind::Float(_)
            | TokenKind::Char(_)
            | TokenKind::Uint8(_)
            | TokenKind::Usize(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The readable text, checked to print the canonical one again.
    fn readable(source: &str) -> (String, String) {
        let path = Path::new("readable.spx");
        let canonical = semaprax::formatted_in_project(source, path).unwrap();
        let again = |text: &str| semaprax::formatted_in_project(text, path);
        let text = project(&canonical, path, true, again).unwrap();
        assert_eq!(again(&text).unwrap(), canonical);
        assert_eq!(project(&canonical, path, true, again).unwrap(), text);
        // The layout is its own fixed point, without the canonical text.
        assert_eq!(layout(&text).as_deref(), Some(text.as_str()));
        (canonical, text)
    }

    fn widest(text: &str) -> usize {
        text.lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn a_long_condition_breaks_before_its_operators() {
        let source = "module app.wide;\n\n@id(\"wide.pick\")\nfn pick(first: i64, second: i64, third: i64) -> i64\n{\n    if first == 10000000000000 && second == 2000000000 && (third == 3000000000 || third == 4000000000) { 0 } else { 1 }\n}\n";
        let (canonical, text) = readable(source);
        assert!(widest(&canonical) > WIDTH);
        assert!(
            text.ends_with(
                "{\n    if first == 10000000000000\n        && second == 2000000000\n        && (third == 3000000000 || third == 4000000000)\n    {\n        0\n    } else {\n        1\n    }\n}\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn arms_arguments_statements_and_numbers_take_lines() {
        let source = "module app.wide;\n\n@id(\"wide.choice\")\nvariant Choice {\n    @id(\"wide.choice.a\")\n    Alpha {\n        @id(\"wide.choice.a.value\")\n        value: i64,\n    },\n    @id(\"wide.choice.b\")\n    Beta,\n}\n\n@id(\"wide.sum\")\nfn sum(first: i64, second: i64, third: i64) -> i64\n{\n    first + second + third\n}\n\n@id(\"wide.pick\")\nfn pick(choice: Choice) -> i64\n{\n    match choice { Choice::Alpha { value: amount } => { let doubled = amount * 2; sum(doubled, 1000000000, 2000000000) }, Choice::Beta {} => 7, }\n}\n\n@id(\"wide.call\")\nfn call(amount: i64) -> i64\n{\n    sum(sum(amount, 1000000000, 2000000000), sum(amount, 3000000000, 4000000000), sum(amount, 50, 60))\n}\n";
        let (_, text) = readable(source);
        for expected in [
            "    match choice {\n        Choice::Alpha { value: amount } => {\n            let doubled = amount * 2;\n            sum(doubled, 1000000000, 2000000000)\n        },\n        Choice::Beta {} => 7,\n    }\n",
            "    sum(\n        sum(amount, 1000000000, 2000000000),\n        sum(amount, 3000000000, 4000000000),\n        sum(amount, 50, 60)\n    )\n",
        ] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
        let numbers = format!("let xs = [{}];", vec!["1000000000"; 20].join(", "));
        let text = layout(&numbers).unwrap();
        assert_eq!(text.lines().count(), 5, "{text}");
        assert!(widest(&text) <= WIDTH, "{text}");
    }

    #[test]
    fn comments_literals_and_scalar_widths_survive() {
        let text = "λ".repeat(50);
        let source = format!("// тест 🦀\nmodule app.wide;\n\n// Leads same.\n@id(\"wide.same\")\nfn same(left: borrow str, right: borrow str) -> bool\n{{\n    // {text}{text}{text}\n    left == \"{text}\" && right == \"{text}; a && b, {{ }}\"\n    // trails\n}}\n// ends\n");
        let (canonical, readable) = readable(&source);
        assert!(
            readable.lines().count() > canonical.lines().count(),
            "{readable}"
        );
        for kept in [
            format!("\"{text}; a && b, {{ }}\""),
            format!("    // {text}{text}{text}\n"),
            "\n    // trails\n}\n// ends\n".to_owned(),
        ] {
            assert_eq!(readable.matches(&kept).count(), 1, "{kept}\n{readable}");
        }
        assert_eq!(canonical.matches("//").count(), 5);
        assert_eq!(readable.matches("//").count(), 5);
        // 100 scalars fit, whatever their bytes; one more does not.
        let line = |count: usize| format!("f(\"{}\", a)", "λ".repeat(count));
        assert_eq!(layout(&line(92)).unwrap(), line(92));
        assert_ne!(layout(&line(93)).unwrap(), line(93));
        // A single token has no place to break.
        let literal = format!("let text = \"{}\";", "x".repeat(200));
        assert_eq!(layout(&literal).unwrap(), literal);
    }

    #[test]
    fn loop_headers_show_precedence_and_keep_their_clauses() {
        let wide = "a".repeat(30);
        let source = format!("    while {wide} < 10 && {wide} < 20 || {wide} > 30 invariant {wide} >= 0 decreases 9 - {wide} {{\n");
        let expected = format!("    while {wide} < 10 && {wide} < 20\n            || {wide} > 30\n        invariant {wide} >= 0\n        decreases 9 - {wide}\n    {{\n");
        assert_eq!(layout(&source).unwrap(), expected);
        let compared = format!("    flag = vec_len<i64>({wide}) < {wide} && -{wide} < 1;\n");
        let expected =
            format!("    flag = vec_len<i64>({wide}) < {wide}\n        && -{wide} < 1;\n");
        assert_eq!(layout(&compared).unwrap(), expected);
    }

    #[test]
    fn real_sources_read_back_and_a_branch_edit_changes_one_line() {
        let app = include_str!("../../../examples/indexed-updates/src/app.spx");
        let (canonical, text) = readable(app);
        assert!(widest(&canonical) > 400);
        assert!(widest(&text) <= WIDTH, "{text}");
        let (_, edited) = readable(&app.replacen("{ 0 } else { 1 }", "{ 0 } else { 9 }", 1));
        assert_eq!(text.lines().count(), edited.lines().count());
        let changed = text.lines().zip(edited.lines()).filter(|(a, b)| a != b);
        assert_eq!(changed.count(), 1);
        let (_, list) = readable(include_str!("../../../std/list/src/list.spx"));
        assert!(widest(&list) <= WIDTH, "{list}");
    }

    #[test]
    fn deep_nesting_is_bounded() {
        let source = format!("{}1{}", "f(a, ".repeat(3000), ")".repeat(3000));
        assert!(layout(&source).is_some());
    }

    #[test]
    fn grammar_is_closed() {
        let run = |words: &[&str]| {
            let args: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            invocation(&args)
        };
        let (options, output) = run(&["a.spx", "--print", "--json"]).unwrap();
        assert!(output == Output::PrintJson && !options.check);
        assert!(run(&["a.spx"]).unwrap().1 == Output::Human);
        assert!(run(&["a.spx", "--check", "--edits"]).unwrap().0.check);
        for bad in [
            &[][..],
            &["--print"][..],
            &["a.spx", "--json"][..],
            &["a.spx", "--check", "--print"][..],
            &["--readable", "a.spx"][..],
            &["--compact", "a.spx"][..],
            &["--explicit", "a.spx", "--print"][..],
            &["--manifest", "semaprax.toml"][..],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }
}
