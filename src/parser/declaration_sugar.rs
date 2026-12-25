//! `const NAME: T = value;` and functions without a result type, rewritten in
//! the token stream before parsing.
//!
//! ```text
//! const LIMIT: i64 = 60 * 60;   fn LIMIT() -> i64 { 60 * 60 }
//! x < LIMIT                     x < LIMIT()
//! fn log(n: i64) { f(n); }      fn log(n: i64) -> i64 { f(n); 0 }
//! return;                       return 0;
//! ```
//!
//! The parser refuses a final value before the inserted `0`, and a `return`
//! with a value, so a forgotten result type is never hidden.
//!
//! Both spellings were refused before, so no accepted program changes. Files
//! that use neither keep their tokens untouched. Inserted tokens carry an empty
//! span beside the source they complete.

use std::collections::BTreeSet;

use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

const LOCAL_HELP: &str =
    "a constant keeps its name in the whole file; rename the local or the constant";

pub(super) fn normalize(tokens: Vec<Token>, path: &str) -> Result<Vec<Token>, Diagnostic> {
    let constants = constants(&tokens);
    let bodies = valueless_functions(&tokens);
    if constants.is_empty() && bodies.is_empty() {
        return Ok(tokens);
    }
    let mut output = Vec::with_capacity(tokens.len() + 8 * (constants.len() + bodies.len()));
    let mut declared = BTreeSet::new();
    let mut bodies = bodies.into_iter().peekable();
    let mut open = Vec::new();
    // The `;` ending the constant being copied.
    let mut constant_end = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if bodies.peek().is_some_and(|body| body.end < index) {
            bodies.next();
        }
        let body = bodies.peek();
        if open.is_empty() && is_constant(&tokens, index) {
            let end = constant_tokens(&tokens, index, &declared, path)?;
            output.push(word("fn", token.span));
            output.push(tokens[index + 1].clone());
            let after = end_of(tokens[index + 1].span);
            output.push(at(TokenKind::LParen, after));
            output.push(at(TokenKind::RParen, after));
            output.push(at(TokenKind::Arrow, tokens[index + 2].span));
            constant_end = Some(end);
            index += 3;
            // The declared type runs to `=`, which opens the body.
            while tokens[index].kind != TokenKind::Eq {
                output.push(tokens[index].clone());
                index += 1;
            }
            output.push(at(TokenKind::LBrace, tokens[index].span));
            index += 1;
            continue;
        }
        if constant_end == Some(index) {
            output.push(at(TokenKind::RBrace, token.span));
            constant_end = None;
            if let Some(name) = declared_name(&tokens, index) {
                declared.insert(name);
            }
            index += 1;
            continue;
        }
        if let Some(body) = body {
            if index == body.signature {
                let after = end_of(tokens[index - 1].span);
                output.push(at(TokenKind::Arrow, after));
                output.push(word("i64", after));
                if body.resume > index {
                    index = body.resume;
                    continue;
                }
            }
            let token = &tokens[index];
            if index == body.end {
                output.push(at(TokenKind::Int(0), start_of(token.span)));
            } else if index > body.signature
                && matches!(&token.kind, TokenKind::Ident(word) if word == "return")
                && kind(&tokens, index + 1) == Some(&TokenKind::Semicolon)
            {
                output.push(token.clone());
                output.push(at(TokenKind::Int(0), end_of(token.span)));
                index += 1;
                continue;
            }
        }
        match token.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                open.push(token.kind.clone());
            }
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                open.pop();
            }
            _ => {}
        }
        output.push(token.clone());
        if let TokenKind::Ident(name) = &token.kind {
            if constants.contains(name) {
                if let Some(call) =
                    constant_use(&tokens, index, open.last(), constant_end, &declared, path)?
                {
                    output.extend(call);
                }
            }
        }
        index += 1;
    }
    Ok(output)
}

pub(super) fn at(kind: TokenKind, span: Span) -> Token {
    Token { kind, span }
}

pub(super) fn word(text: &str, span: Span) -> Token {
    at(TokenKind::Ident(text.to_owned()), span)
}

fn end_of(span: Span) -> Span {
    let width = span.end - span.start;
    Span {
        start: span.end,
        column: span.column + width,
        ..span
    }
}

fn start_of(span: Span) -> Span {
    Span {
        end: span.start,
        ..span
    }
}

pub(super) fn kind(tokens: &[Token], index: usize) -> Option<&TokenKind> {
    tokens.get(index).map(|token| &token.kind)
}

pub(super) fn ident(tokens: &[Token], index: usize) -> Option<&str> {
    match kind(tokens, index) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

/// `const NAME :` can begin only a constant: no grammar places two words
/// before a colon there.
fn is_constant(tokens: &[Token], index: usize) -> bool {
    ident(tokens, index) == Some("const")
        && ident(tokens, index + 1).is_some()
        && kind(tokens, index + 2) == Some(&TokenKind::Colon)
}

fn constants(tokens: &[Token]) -> BTreeSet<String> {
    let mut depth = 0usize;
    let mut names = BTreeSet::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::LBrace | TokenKind::LParen => depth += 1,
            TokenKind::RBrace | TokenKind::RParen => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_constant(tokens, index) => {
                names.extend(ident(tokens, index + 1).map(str::to_owned));
            }
            _ => {}
        }
    }
    names
}

/// The index of the `;` closing a constant whose shape is admitted.
fn constant_tokens(
    tokens: &[Token],
    start: usize,
    declared: &BTreeSet<String>,
    path: &str,
) -> Result<usize, Diagnostic> {
    let refuse = |index: usize, message: &str| {
        let span = tokens[index.min(tokens.len() - 1)].span;
        Err(Diagnostic::error("SPX-P106", message, span)
            .at_path(path)
            .with_help("write `const NAME: i64 = value;` with a value built from literals, operators and earlier constants"))
    };
    let mut assigned = false;
    for index in start + 3..tokens.len() {
        match tokens[index].kind {
            TokenKind::Eq if !assigned && index > start + 3 => assigned = true,
            TokenKind::Semicolon if assigned && kind(tokens, index - 1) != Some(&TokenKind::Eq) => {
                return Ok(index);
            }
            TokenKind::Eq
            | TokenKind::Semicolon
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::At
            | TokenKind::Eof => return refuse(index, "expected a constant value"),
            TokenKind::LParen if assigned => {
                if let Some(callee) = called(tokens, index) {
                    let name = ident(tokens, callee).unwrap_or_default();
                    if !declared.contains(name) {
                        return Err(call_in_constant(tokens, start, callee).at_path(path));
                    }
                }
            }
            _ => {}
        }
    }
    refuse(tokens.len(), "expected a constant value")
}

/// The name called by the `(` at `open`, also through type arguments. Another
/// `(` groups an operand. The words before `{` are refused at that brace.
fn called(tokens: &[Token], open: usize) -> Option<usize> {
    let mut before = open.checked_sub(1)?;
    if kind(tokens, before) == Some(&TokenKind::Gt) {
        let mut depth = 0usize;
        loop {
            match kind(tokens, before)? {
                TokenKind::Gt => depth += 1,
                TokenKind::Lt => depth -= 1,
                TokenKind::Ident(_) | TokenKind::Comma => {}
                _ => return None,
            }
            before = before.checked_sub(1)?;
            if depth == 0 {
                break;
            }
        }
    }
    let word = ident(tokens, before)?;
    (!matches!(word, "if" | "match" | "fn")).then_some(before)
}

/// Each use evaluates the value again, and a called function could use the
/// constant, so a call belongs in a function that shows it.
fn call_in_constant(tokens: &[Token], start: usize, callee: usize) -> Diagnostic {
    let name = ident(tokens, start + 1).unwrap_or_default();
    let called = ident(tokens, callee).unwrap_or_default();
    Diagnostic::error(
        "SPX-P106",
        format!("constant `{name}` cannot call `{called}`"),
        tokens[callee].span,
    )
    .with_help(format!(
        "a constant uses literals, operators and earlier constants; write a function without parameters, `fn {name}() -> … {{ … }}`, and call `{name}()`"
    ))
}

fn declared_name(tokens: &[Token], end: usize) -> Option<String> {
    (0..end)
        .rev()
        .find(|index| is_constant(tokens, *index))
        .and_then(|index| ident(tokens, index + 1))
        .map(str::to_owned)
}

/// The call a use of a constant stands for, or `None` where the word names
/// something else: a field, a label, or a call that is already spelled.
fn constant_use(
    tokens: &[Token],
    index: usize,
    inside: Option<&TokenKind>,
    constant_end: Option<usize>,
    declared: &BTreeSet<String>,
    path: &str,
) -> Result<Option<[Token; 2]>, Diagnostic> {
    let token = &tokens[index];
    let name = ident(tokens, index).unwrap_or_default();
    let before = index.checked_sub(1).and_then(|index| kind(tokens, index));
    let refuse = |message: String, help: &str| {
        Err(Diagnostic::error("SPX-P106", message, token.span)
            .at_path(path)
            .with_help(help))
    };
    let introduces = matches!(before, Some(TokenKind::Ident(word)) if matches!(word.as_str(), "let" | "mut" | "for" | "as" | "fn"));
    let next = kind(tokens, index + 1);
    if introduces || (next == Some(&TokenKind::Colon) && inside == Some(&TokenKind::LParen)) {
        return refuse(format!("`{name}` is already a constant"), LOCAL_HELP);
    }
    // One dot projects a field; two are a range, whose limit is a value.
    let ranged = index >= 2 && kind(tokens, index - 2) == Some(&TokenKind::Dot);
    if (matches!(before, Some(TokenKind::Dot)) && !ranged)
        || matches!(
            next,
            Some(TokenKind::Colon | TokenKind::LParen | TokenKind::ColonColon)
        )
    {
        return Ok(None);
    }
    // Before `=>` a guard ends with a value; a pattern follows the start or the
    // end of an arm, or `|`.
    let starts_arm = matches!(
        before,
        Some(TokenKind::LBrace | TokenKind::RBrace | TokenKind::Comma | TokenKind::Pipe)
    );
    if next == Some(&TokenKind::FatArrow) && starts_arm {
        return refuse(
            format!("constant `{name}` is not a pattern"),
            "compare in a guard: `value if value == NAME => …`",
        );
    }
    if constant_end.is_some() && !declared.contains(name) {
        return refuse(
            format!("constant `{name}` is used before its declaration"),
            "a constant value may name only constants declared above it",
        );
    }
    let after = end_of(token.span);
    Ok(Some([
        at(TokenKind::LParen, after),
        at(TokenKind::RParen, after),
    ]))
}

/// A named function without a result value.
struct Body {
    /// The token after `)`, before which `-> i64` belongs.
    signature: usize,
    /// Where copying resumes: `signature`, or past a written `-> ()`.
    resume: usize,
    /// The `}` before which the final `0` belongs.
    end: usize,
}

fn valueless_functions(tokens: &[Token]) -> Vec<Body> {
    let mut found = Vec::new();
    for start in 0..tokens.len() {
        if ident(tokens, start) != Some("fn") || ident(tokens, start + 1).is_none() {
            continue;
        }
        found.extend(valueless_function(tokens, start + 2));
    }
    found
}

pub(super) fn matching(tokens: &[Token], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(start) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the `}` at `end` closes a body rather than a value in a contract,
/// which an operator, another clause or the body itself follows.
fn closes_body(tokens: &[Token], end: usize) -> bool {
    match kind(tokens, end + 1) {
        Some(TokenKind::Eof | TokenKind::At | TokenKind::RBrace) => true,
        Some(TokenKind::Ident(word)) => !matches!(
            word.as_str(),
            "else" | "requires" | "ensures" | "decreases" | "with" | "as"
        ),
        _ => false,
    }
}

fn valueless_function(tokens: &[Token], open: usize) -> Option<Body> {
    if kind(tokens, open) != Some(&TokenKind::LParen) {
        return None;
    }
    let signature = matching(tokens, open)? + 1;
    let resume = match kind(tokens, signature)? {
        TokenKind::Arrow
            if kind(tokens, signature + 1) == Some(&TokenKind::LParen)
                && kind(tokens, signature + 2) == Some(&TokenKind::RParen) =>
        {
            signature + 3
        }
        TokenKind::LBrace => signature,
        TokenKind::Ident(word)
            if matches!(word.as_str(), "uses" | "requires" | "ensures" | "decreases") =>
        {
            signature
        }
        _ => return None,
    };
    let mut start = resume;
    if ident(tokens, start) == Some("uses") {
        start = matching(tokens, start + 1)? + 1;
    }
    let end = loop {
        match kind(tokens, start)? {
            TokenKind::LBrace => {
                let end = matching(tokens, start)?;
                if closes_body(tokens, end) {
                    break end;
                }
                start = end;
            }
            TokenKind::LParen | TokenKind::LBracket => start = matching(tokens, start)?,
            TokenKind::Semicolon | TokenKind::At | TokenKind::Eof => return None,
            _ => {}
        }
        start += 1;
    };
    // A body that ends with a value needs its result type written. After a
    // `}` the parser decides: it refuses a value followed by the inserted `0`.
    let last = kind(tokens, end - 1)?;
    if !matches!(
        last,
        TokenKind::Semicolon | TokenKind::RBrace | TokenKind::LBrace
    ) {
        return None;
    }
    Some(Body {
        signature,
        resume,
        end,
    })
}
