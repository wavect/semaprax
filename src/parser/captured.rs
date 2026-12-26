//! `println("{x}")`: a field that holds its value, read as the field with the
//! value behind the template (`docs/PRINTLN-V1.md`).
//!
//! ```text
//! println("{x} and {p.y:.2}")      println("{} and {:.2}", x, p.y)
//! println("{} {x} {}", a, b)       println("{} {} {}", a, x, b)
//! println("{{x}}")                 println("{}", "{x}")
//! f"{x}!"                          string_format("{}!", x)
//! ```
//!
//! The rewrite is one of tokens, before any other, so a value in a field is
//! the value behind the template in every respect. The tokens of a value keep
//! their own place in the source. `string_format` and the four calls that print
//! read such a field, unless the file has a name of its own spelled so.
//!
//! A field is a name with what follows it (`x`, `x.f`, `x[i]`, `x.len()`), a
//! call or a sum of such values, and a specification without blanks. A `?` may
//! follow a value, `{half(n)?}`, and leaves the function as it does behind the
//! template. One whose
//! names stand nowhere else in the file cannot be a value: in a call without
//! values, which would print it, a name with what follows it is refused, so a
//! misspelled name does not print itself. Every other text in braces stays what
//! it is without this rewrite.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};

use super::lookahead::{generic_closes, GenericClose};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};

mod quoted;

const LINES: [&str; 4] = ["println", "print", "eprintln", "eprint"];

/// A text in braces, without them: the value and the specification with its
/// `:`, and where the text behind the `}` begins.
struct Group<'a> {
    value: &'a str,
    spec: &'a str,
    end: usize,
}

/// The group at the `{` at `open`.
fn group(text: &str, open: usize) -> Option<Group<'_>> {
    let from = open + 1;
    let (mut depth, mut quote, mut colon) = (0usize, None, None);
    let mut skip = false;
    for (at, c) in text[from..].char_indices() {
        if std::mem::take(&mut skip) {
            continue;
        }
        match (quote, c) {
            (Some(_), '\\') => skip = true,
            (Some(open), _) if open == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth = depth.checked_sub(1)?,
            (None, ':') if depth == 0 => {
                colon.get_or_insert(at);
            }
            (None, '}') if depth == 0 => {
                let (value, spec) = text[from..from + at].split_at(colon.unwrap_or(at));
                // `{name: 1}` is text such as JSON, and `{A::B}` is a path.
                let formats = spec.is_empty()
                    || spec.len() > 1
                        && !spec.starts_with("::")
                        && !spec.contains(|c: char| c.is_whitespace() || c == '"' || c == ',');
                return (formats && !value.is_empty() && value.trim() == value).then_some(Group {
                    value,
                    spec,
                    end: from + at + 1,
                });
            }
            (None, '{' | '}') => return None,
            _ => {}
        }
    }
    None
}

/// What a value names.
#[derive(Default)]
struct Names {
    values: Vec<String>,
    calls: Vec<String>,
    /// One name and what follows it.
    path: bool,
}

/// The names of the value that `tokens` spell, or `None` where they spell none.
fn names(tokens: &[Token]) -> Option<Names> {
    let mut found = Names::default();
    let mut open = Vec::new();
    let mut operand = true;
    let mut operator = false;
    let kind = |at: usize| tokens.get(at).map(|token| &token.kind);
    let mut at = 0;
    while let Some(token) = kind(at) {
        match token {
            TokenKind::Eof => break,
            TokenKind::Minus if operand => operator |= open.is_empty(),
            TokenKind::LParen if operand => open.push(false),
            TokenKind::Ident(name) if operand => {
                operand = false;
                if kind(at + 1) == Some(&TokenKind::LParen) {
                    found.calls.push(name.clone());
                } else {
                    found.values.push(name.clone());
                }
            }
            TokenKind::Int(_)
            | TokenKind::Usize(_)
            | TokenKind::Float(_)
            | TokenKind::Char(_)
            | TokenKind::String(_)
                if operand && !(at == 0 && matches!(kind(1), Some(TokenKind::Eof))) =>
            {
                operand = false;
            }
            TokenKind::RParen if operand && open.last() == Some(&true) => {
                // `f()`; an operand is still missing in `f(a, )`.
                if kind(at - 1) != Some(&TokenKind::LParen) {
                    return None;
                }
                open.pop();
                operand = false;
            }
            // `v[a..b]`, `v[..n]` and `v[n..]`.
            TokenKind::Dot
                if kind(at + 1) == Some(&TokenKind::Dot)
                    && open.last() == Some(&false)
                    && (!operand || kind(at - 1) == Some(&TokenKind::LBracket)) =>
            {
                at += 1;
                if kind(at + 1) == Some(&TokenKind::Eq) {
                    at += 1;
                }
                operand = kind(at + 1) != Some(&TokenKind::RBracket);
            }
            TokenKind::Dot if !operand => {
                at += 1;
                // `p.0.1` ends in a number with a point.
                if !matches!(
                    kind(at),
                    Some(TokenKind::Ident(_) | TokenKind::Int(_) | TokenKind::Float(_))
                ) {
                    return None;
                }
            }
            TokenKind::LParen if !operand && matches!(kind(at - 1), Some(TokenKind::Ident(_))) => {
                open.push(true);
                operand = true;
            }
            TokenKind::LBracket if !operand => {
                open.push(false);
                operand = true;
            }
            TokenKind::RParen | TokenKind::RBracket if !operand => {
                open.pop()?;
            }
            TokenKind::Comma if !operand && open.last() == Some(&true) => operand = true,
            TokenKind::Question if !operand => {}
            TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::Slash
            | TokenKind::Percent
                if !operand =>
            {
                operator |= open.is_empty();
                operand = true;
            }
            _ => return None,
        }
        at += 1;
    }
    let named = !found.values.is_empty() || !found.calls.is_empty();
    let first = matches!(kind(0), Some(TokenKind::Ident(_))) && kind(1) != Some(&TokenKind::LParen);
    found.path = first && !operator;
    (!operand && open.is_empty() && named).then_some(found)
}

/// What a text in braces is.
enum Read {
    Text,
    /// The tokens of the value, with places from the start of the value.
    Value(Vec<Token>),
    /// The first name that the file has nowhere else.
    Unknown(String),
}

fn read(group: &Group<'_>, known: &dyn Fn(&str) -> bool) -> Read {
    // The rest of `a//b` would be a comment.
    let lexed = lexer::lex(group.value, "").ok();
    let Some(mut tokens) = lexed.filter(|_| !group.value.contains("//")) else {
        return Read::Text;
    };
    let Some(names) = names(&tokens) else {
        return Read::Text;
    };
    tokens.pop();
    let missing = names.values.iter().find(|name| !known(name));
    let Some(missing) = missing else {
        let value = !names.values.is_empty() || names.calls.iter().all(|name| known(name));
        return if value {
            Read::Value(tokens)
        } else {
            Read::Text
        };
    };
    // `a{color:red}` is text where the file has no `color`.
    let formats = !group.spec.chars().nth(1).is_some_and(char::is_alphabetic);
    let some = names.values.iter().any(|name| known(name));
    if formats && (names.path || some) {
        Read::Unknown(missing.clone())
    } else {
        Read::Text
    }
}

/// A template with its values behind it.
struct Template {
    text: String,
    /// The number of `{}` of the template before each value, and its tokens
    /// with places from the start of `text`.
    values: Vec<(usize, Vec<Token>, usize)>,
    /// The template has a `{{x}}`.
    doubled: bool,
    /// The first field with a name that the file has nowhere else, and it.
    unknown: Option<(String, String)>,
}

/// `text` with every value in braces taken out.
fn template(text: &str, known: &dyn Fn(&str) -> bool) -> Template {
    let mut found = Template {
        text: String::with_capacity(text.len()),
        values: Vec::new(),
        doubled: false,
        unknown: None,
    };
    let (mut at, mut fields) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        let pair = ["{{", "}}"]
            .into_iter()
            .find(|pair| text[at..].starts_with(pair));
        if let Some(pair) = pair {
            found.doubled |= c == '{'
                && group(text, at + 1).is_some_and(|inner| {
                    text[inner.end..].starts_with('}')
                        && !matches!(read(&inner, &|_| true), Read::Text)
                });
            found.text.push_str(pair);
            at += 2;
            continue;
        }
        if c == '{' {
            if let Some(inner) = group(text, at) {
                match read(&inner, known) {
                    Read::Value(tokens) => {
                        found.values.push((fields, tokens, at + 1));
                        found.text.push('{');
                        found.text.push_str(inner.spec);
                        found.text.push('}');
                        at = inner.end;
                        continue;
                    }
                    Read::Unknown(name) => {
                        found
                            .unknown
                            .get_or_insert_with(|| (text[at..inner.end].to_owned(), name));
                    }
                    Read::Text => {}
                }
            }
            fields += 1;
        }
        found.text.push(c);
        at += c.len_utf8();
    }
    found
}

/// Whether a call with this literal alone may mean more than its text; `fmt`
/// does not shorten such a line.
pub(super) fn is_template(text: &str) -> bool {
    let read = template(text, &|_| true);
    read.doubled || !read.values.is_empty()
}

/// The text of a template without a field: each `{{` is one `{`.
fn plain(template: &str) -> Option<String> {
    let mut text = String::with_capacity(template.len());
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        text.push(c);
        if matches!(c, '{' | '}') && chars.next() != Some(c) {
            return None;
        }
    }
    Some(text)
}

/// The place in the source of each byte of the text of the literal at `span`,
/// and of its end, with its line and column.
fn places(source: &str, span: Span) -> Vec<(usize, usize, usize)> {
    let mut found = Vec::new();
    let (mut line, mut column) = (span.line, span.column + 1);
    let mut chars = source[span.start + 1..span.end - 1].char_indices();
    while let Some((at, c)) = chars.next() {
        let place = (span.start + 1 + at, line, column);
        column += 1;
        let mut length = c.len_utf8();
        if c == '\n' {
            (line, column) = (line + 1, 1);
        } else if c == '\\' {
            length = 1;
            column += 1;
            if chars.next().is_some_and(|(_, c)| c == 'u') {
                let mut digits = String::new();
                for (_, c) in chars.by_ref() {
                    column += 1;
                    if c == '}' {
                        break;
                    }
                    digits.push(c);
                }
                length = u32::from_str_radix(digits.trim_start_matches('{'), 16)
                    .ok()
                    .and_then(char::from_u32)
                    .map_or(1, char::len_utf8);
            }
        }
        found.extend(std::iter::repeat_n(place, length));
    }
    found.push((span.end - 1, line, column));
    found
}

/// The literals that lost their values, as the file has them.
#[derive(Default)]
pub(super) struct Written {
    literals: Vec<(Span, String)>,
    /// The `f` and the literal of each `f"…"`.
    prefixed: Vec<(Span, Span)>,
}

impl Written {
    /// Leave the file's own tokens in their order. The tokens of a value in a
    /// literal stay, as editor tools find a name by its place.
    pub(super) fn restore(self, tokens: &mut Vec<Token>) {
        if self.literals.is_empty() && self.prefixed.is_empty() {
            return;
        }
        for (prefix, literal) in self.prefixed {
            tokens.retain(|token| {
                token.span.start != literal.start
                    || !matches!(token.kind, TokenKind::LParen | TokenKind::RParen)
            });
            if let Some(token) = tokens.iter_mut().find(|token| token.span == prefix) {
                token.kind = TokenKind::Ident("f".to_owned());
            }
        }
        for (literal, text) in self.literals {
            tokens.retain(|token| token.span.start != literal.start || token.span == literal);
            if let Some(token) = tokens.iter_mut().find(|token| token.span == literal) {
                token.kind = TokenKind::String(text);
            }
        }
        tokens.sort_by_key(|token| token.span.start);
    }
}

/// A generic callee must be a name, possibly grouped as `((f))`. In
/// `g(x)`, `(g)(x)` and `g<T>(x)` the parentheses instead finish a call.
/// A field can only take type arguments as a method, before `(`.
fn generic_target(
    tokens: &[Token],
    closes: &[GenericClose],
    constants: &HashSet<&str>,
    open: usize,
    kind: GenericClose,
) -> bool {
    let mut at = open;
    while at > 0 && tokens[at - 1].kind == TokenKind::RParen {
        at -= 1;
    }
    let groups = open - at;
    let Some(name) = at.checked_sub(1) else {
        return false;
    };
    let TokenKind::Ident(word) = &tokens[name].kind else {
        return false;
    };
    if name > 0 && tokens[name - 1].kind == TokenKind::Dot {
        return groups == 0 && kind == GenericClose::Call;
    }
    if matches!(word.as_str(), "true" | "false") || constants.contains(word.as_str()) {
        return false;
    }
    let Some(start) = name.checked_sub(groups) else {
        return false;
    };
    let left = &tokens[start..name];
    if left.iter().any(|t| t.kind != TokenKind::LParen) {
        return false;
    }
    if start == 0 {
        return true;
    }
    match &tokens[start - 1].kind {
        TokenKind::ColonColon => false,
        TokenKind::Ident(s) if groups > 0 => {
            matches!(
                s.as_str(),
                "if" | "match" | "yield" | "return" | "while" | "in"
            )
        }
        TokenKind::RParen if groups > 0 => false,
        TokenKind::Gt if groups > 0 => closes[start - 1] != GenericClose::Call,
        _ => true,
    }
}

/// Qualify matched lists once, before declaration sugar turns a constant
/// reference into a call. Such a call would break the type alphabet. Mark
/// both ends of a generic call so a following `(x)` is not a grouped name.
/// Each paired opener is visited once and the runs of grouping parentheses
/// inspected at distinct openers are disjoint.
fn capture_closes(tokens: &[Token]) -> Vec<GenericClose> {
    let constants: HashSet<_> = super::declaration_sugar::constant_names(tokens).collect();
    let mut closes = generic_closes(tokens);
    let mut pending = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            TokenKind::Lt if closes[i] != GenericClose::Unmatched => pending.push(i),
            TokenKind::Ident(word)
                if constants.contains(word.as_str())
                    && (i == 0 || tokens[i - 1].kind != TokenKind::Dot) =>
            {
                pending.clear();
            }
            TokenKind::Gt => {
                if let Some(open) = pending.pop() {
                    let kind = GenericClose::at(tokens, i);
                    if kind != GenericClose::Other
                        && generic_target(tokens, &closes, &constants, open, kind)
                    {
                        closes[open] = kind;
                        closes[i] = kind;
                    }
                }
            }
            _ => {}
        }
    }
    closes
}

/// Where the arguments that begin at `at` end: before each `,` and before the
/// `)`. The `,` between type arguments ends none.
pub(super) fn argument_ends(
    tokens: &[Token],
    mut at: usize,
    closes: &OnceCell<Vec<GenericClose>>,
) -> Vec<usize> {
    let starts_types = |at: usize| {
        let kinds = closes.get_or_init(|| capture_closes(tokens));
        matches!(
            kinds[at],
            GenericClose::Call | GenericClose::Record | GenericClose::Variant
        )
    };
    let mut ends = Vec::new();
    let mut depth = 0usize;
    let mut angles = 0usize;
    while let Some(token) = tokens.get(at) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace if depth == 0 => {
                ends.push(at);
                break;
            }
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
            TokenKind::Comma if depth == 0 && angles == 0 => ends.push(at),
            TokenKind::Lt if depth == 0 && (angles > 0 || starts_types(at)) => angles += 1,
            TokenKind::Gt if depth == 0 => angles = angles.saturating_sub(1),
            _ => {}
        }
        at += 1;
    }
    ends
}

/// The call whose template is the literal at `at`, with its name.
fn called(tokens: &[Token], at: usize) -> Option<&str> {
    let kind = |back: usize| at.checked_sub(back).map(|at| &tokens[at].kind);
    let (Some(TokenKind::LParen), Some(TokenKind::Ident(name))) = (kind(1), kind(2)) else {
        return None;
    };
    let method = matches!(kind(3), Some(TokenKind::Dot | TokenKind::ColonColon));
    let ends = matches!(
        tokens.get(at + 1).map(|token| &token.kind),
        Some(TokenKind::Comma | TokenKind::RParen)
    );
    let reads = LINES.contains(&name.as_str()) || name == crate::literal_format::NAME;
    (reads && ends && !method).then_some(name.as_str())
}

pub(super) fn print_name(name: &str) -> bool {
    LINES.contains(&name) || name == crate::literal_format::NAME
}

/// Capture runs before parsing. Keep the same conservative decision for
/// ambiguous uses within a function as for its later print lowering. A
/// function or import alias is visible everywhere, a local is not.
#[derive(Default)]
pub(super) struct Bindings {
    global: BTreeSet<String>,
    functions: Vec<(usize, BTreeSet<String>)>,
}

impl Bindings {
    pub(super) fn of(tokens: &[Token]) -> Self {
        use super::assertions::{is, word};
        let mut names = Self::default();
        let mut delimiters = Vec::new();
        for (at, token) in tokens.iter().enumerate() {
            match token.kind {
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => {
                    delimiters.push(&token.kind);
                }
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    delimiters.pop();
                }
                // A comma before a typed closure parameter can also occur
                // directly within braces. Keep ambiguous bindings hidden.
                TokenKind::Pipe => {
                    if let Some(top) = delimiters.last_mut() {
                        *top = &token.kind;
                    }
                }
                _ => {}
            }
            let Some(name) = word(tokens, at) else {
                continue;
            };
            if (name == "fn"
                || delimiters.is_empty() && matches!(name, "law" | "record" | "variant" | "class"))
                && word(tokens, at + 1).is_some()
            {
                names.functions.push((at, BTreeSet::new()));
            }
            if !print_name(name) {
                continue;
            }
            let prev = at.checked_sub(1);
            let before = prev.and_then(|i| word(tokens, i));
            if matches!(before, Some("fn" | "law" | "as" | "const")) {
                names.global.insert(name.to_owned());
                continue;
            }
            // A label in a braced initializer is not a parameter.
            let field = is(tokens, at + 1, &TokenKind::Colon)
                && matches!(delimiters.last(), Some(TokenKind::LBrace))
                && prev.is_some_and(|i| {
                    is(tokens, i, &TokenKind::LBrace) || is(tokens, i, &TokenKind::Comma)
                });
            if field
                || matches!(before, Some("module" | "from"))
                || prev.is_some_and(|i| is(tokens, i, &TokenKind::Dot))
                || is(tokens, at + 1, &TokenKind::LParen)
            {
                continue;
            }
            if let Some((_, local)) = names.functions.last_mut() {
                local.insert(name.to_owned());
            } else {
                names.global.insert(name.to_owned());
            }
        }
        names
    }

    pub(super) fn owns(&self, name: &str, at: usize) -> bool {
        let n = self.functions.partition_point(|(start, _)| *start <= at);
        self.global.contains(name) || n > 0 && self.functions[n - 1].1.contains(name)
    }
}

/// `f"…"`, an `f` that touches a text, as `string_format("…")`. No other source
/// has a text there. The parentheses stand where the text begins.
fn prefixed(tokens: Vec<Token>, written: &mut Written) -> Vec<Token> {
    let touches = |at: usize| {
        matches!(&tokens[at].kind, TokenKind::Ident(word) if word == "f")
            && tokens.get(at + 1).is_some_and(|text| {
                matches!(text.kind, TokenKind::String(_)) && text.span.start == tokens[at].span.end
            })
    };
    let mut found: Vec<usize> = (0..tokens.len()).filter(|at| touches(*at)).collect();
    if found.is_empty() {
        return tokens;
    }
    let bindings = Bindings::of(&tokens);
    found.retain(|at| !bindings.owns(crate::literal_format::NAME, *at));
    if found.is_empty() {
        return tokens;
    }
    let mut output = Vec::with_capacity(tokens.len() + 2 * found.len());
    let mut found = found.into_iter().peekable();
    let mut tokens = tokens.into_iter().enumerate();
    while let Some((at, mut token)) = tokens.next() {
        if found.next_if_eq(&at).is_none() {
            output.push(token);
            continue;
        }
        let Some((_, text)) = tokens.next() else {
            break;
        };
        let span = text.span;
        written.prefixed.push((token.span, span));
        token.kind = TokenKind::Ident(crate::literal_format::NAME.to_owned());
        let open = Span {
            end: span.start + 1,
            ..span
        };
        output.push(token);
        output.push(Token {
            kind: TokenKind::LParen,
            span: open,
        });
        output.push(text);
        output.push(Token {
            kind: TokenKind::RParen,
            span,
        });
    }
    output
}

/// The tokens of a file with each value in a template behind it.
pub(super) fn normalize(
    tokens: Vec<Token>,
    source: &str,
    path: &str,
) -> Result<(Vec<Token>, Written), Diagnostic> {
    let mut written = Written::default();
    let tokens = prefixed(quoted::joined(tokens, source), &mut written);
    // A file is read for a name once, however many templates go to it.
    let found: Vec<usize> = {
        let bindings = OnceCell::new();
        let template =
            |at: &usize| matches!(&tokens[*at].kind, TokenKind::String(text) if text.contains('{'));
        (0..tokens.len())
            .filter(|at| {
                template(at)
                    && called(&tokens, *at).is_some_and(|name| {
                        !bindings
                            .get_or_init(|| Bindings::of(&tokens))
                            .owns(name, *at)
                    })
            })
            .collect()
    };
    if found.is_empty() {
        return Ok((tokens, written));
    }
    let words: BTreeSet<&str> = tokens
        .iter()
        .filter_map(|token| match &token.kind {
            TokenKind::Ident(word) => Some(word.as_str()),
            _ => None,
        })
        .collect();
    let known = |name: &str| words.contains(name);
    // The tokens that go in before the token at each index.
    let mut added: Vec<(usize, Vec<Token>)> = Vec::new();
    let mut texts = Vec::new();
    let closes = OnceCell::new();
    for at in found {
        let TokenKind::String(text) = &tokens[at].kind else {
            continue;
        };
        let span = tokens[at].span;
        let call = called(&tokens, at).unwrap_or_default();
        let read = template(text, &known);
        let alone = tokens[at + 1].kind == TokenKind::RParen;
        let line = alone && call != crate::literal_format::NAME;
        if let (true, Some((field, name))) = (line, &read.unknown) {
            return Err(Diagnostic::error(
                "SPX-T204",
                format!("`{field}` in the text of `{call}` names `{name}`, which nothing in this file declares"),
                span,
            )
            .at_path(path)
            .with_help(format!(
                "a field holds a value in scope, `println(\"{{total}}\")`, or takes one of the \
                 call, `println(\"{{}}\", total)`; write `{{{field}}}` to print the braces"
            )));
        }
        let comma = Token {
            kind: TokenKind::Comma,
            span: Span {
                end: span.start + 1,
                ..span
            },
        };
        if read.values.is_empty() {
            if !read.doubled || !line {
                continue;
            }
            // A line without a value is no template: the text is its value.
            let Some(text) = plain(&read.text) else {
                continue;
            };
            let value = Token {
                kind: TokenKind::String(text),
                span: comma.span,
            };
            added.push((at + 1, vec![comma, value]));
            texts.push((at, "{}".to_owned()));
            continue;
        }
        let ends = argument_ends(&tokens, at + 1, &closes);
        let places = places(source, span);
        for (before, value, from) in read.values {
            let index = ends.get(before).or(ends.last()).copied().unwrap_or(at + 1);
            let mut value: Vec<Token> = value
                .into_iter()
                .map(|mut token| {
                    let place = |at: usize| places[(from + at).min(places.len() - 1)];
                    let (start, line, column) = place(token.span.start);
                    token.span = Span {
                        start,
                        end: place(token.span.end).0,
                        line,
                        column,
                    };
                    token
                })
                .collect();
            value.insert(0, comma.clone());
            added.push((index, value));
        }
        texts.push((at, read.text));
    }
    drop(words);
    let mut tokens = tokens;
    for (at, text) in texts {
        let token = &mut tokens[at];
        if let TokenKind::String(own) = &mut token.kind {
            written
                .literals
                .push((token.span, std::mem::replace(own, text)));
        }
    }
    added.sort_by_key(|(at, _)| *at);
    let mut added = added.into_iter().peekable();
    let mut output = Vec::with_capacity(tokens.len());
    for (at, token) in tokens.into_iter().enumerate() {
        while let Some((_, values)) = added.next_if(|(before, _)| *before == at) {
            output.extend(values);
        }
        output.push(token);
    }
    Ok((output, written))
}

#[cfg(test)]
mod tests {
    use super::{is_template, normalize};
    use crate::lexer::{lex, TokenKind};

    fn read(source: &str) -> Result<String, String> {
        let tokens = lex(source, "t").unwrap();
        let kept: Vec<_> = tokens.iter().map(|token| token.kind.clone()).collect();
        let (mut tokens, written) = match normalize(tokens, source, "t") {
            Ok(read) => read,
            Err(refusal) => return Err(refusal.message.into_owned()),
        };
        let text = tokens
            .iter()
            .map(|token| match &token.kind {
                TokenKind::Ident(word) => word.clone(),
                TokenKind::String(text) => format!("{text:?}"),
                TokenKind::Int(value) => value.to_string(),
                TokenKind::LParen => "(".into(),
                TokenKind::RParen => ")".into(),
                TokenKind::LBracket => "[".into(),
                TokenKind::RBracket => "]".into(),
                TokenKind::Comma => ",".into(),
                TokenKind::Dot => ".".into(),
                TokenKind::Question => "?".into(),
                TokenKind::Plus => "+".into(),
                TokenKind::Lt => "<".into(),
                TokenKind::Gt => ">".into(),
                TokenKind::Semicolon => ";".into(),
                _ => String::new(),
            })
            .collect();
        for token in &tokens {
            if let TokenKind::Ident(word) = &token.kind {
                assert_eq!(&source[token.span.start..token.span.end], word);
            }
        }
        written.restore(&mut tokens);
        tokens.retain(|token| {
            let inside = |literal: &crate::lexer::Token| {
                literal.span.start < token.span.start && token.span.end < literal.span.end
            };
            !lex(source, "t").unwrap().iter().any(inside)
        });
        let left: Vec<_> = tokens.iter().map(|token| token.kind.clone()).collect();
        assert_eq!(left, kept);
        Ok(text)
    }

    #[test]
    fn a_value_in_a_field_goes_behind_the_template() {
        for (line, expected) in [
            (r#"println("{x}")"#, r#"println("{}",x)"#),
            (
                r#"print("a {x:.2}|{v[i + 1]}")"#,
                r#"print("a {:.2}|{}",x,v[i+1])"#,
            ),
            (r#"eprint("\"é\u{e9} {x.v}")"#, r#"eprint("\"éé {}",x.v)"#),
            (
                r#"println("{} {x} {}", get<i, v>(1, 2), i)"#,
                r#"println("{} {} {}",get<i,v>(1,2),x,i)"#,
            ),
            (
                r#"eprintln("{x.len()} {{i}}")"#,
                r#"eprintln("{} {{i}}",x.len())"#,
            ),
            (
                r#"string_format("{len(v)}")"#,
                r#"string_format("{}",len(v))"#,
            ),
            (r#"println("{{x}}")"#, r#"println("{}","{x}")"#),
            (
                r#"println("{len(v)?} {x?.i + 1:.2}")"#,
                r#"println("{} {:.2}",len(v)?,x?.i+1)"#,
            ),
        ] {
            let source = format!("x v i; {line}");
            assert_eq!(read(&source), Ok(format!("xvi;{expected}")), "{line}");
        }
    }

    #[test]
    fn other_text_in_braces_stays() {
        for line in [
            r#"println("{}")"#,
            r#"println("{x: 1} {\"a\":{\"b\":1}} {{}}")"#,
            r#"println("a{color:red} {1} {a b} {a,b} { x } {A::B} {?} {?x} {1?}")"#,
            r#"println("{}","{x}")"#,
            r#"p.println("{x}")"#,
            r#"string_format("{{x}}")"#,
            r#"show("{x}")"#,
        ] {
            let source = format!("x; {line}");
            let tokens = lex(&source, "t").unwrap();
            let (kept, _) = normalize(tokens.clone(), &source, "t").unwrap();
            assert_eq!(kept.len(), tokens.len(), "{line}");
        }
        assert!(is_template("{x}") && is_template("{{x}}") && is_template("a {x:.2}"));
        assert!(!is_template("{}") && !is_template("{\"a\": 1}") && !is_template("{a: 1}"));
    }

    #[test]
    fn a_name_that_the_file_has_not_is_refused() {
        for line in [
            "{nmae}",
            "{nmae:.2}",
            "{nmae.len()}",
            "{x + nmae}",
            "{v[nmae]}",
        ] {
            let source = format!("x v; println(\"{line}\")");
            let refusal = read(&source).unwrap_err();
            assert!(refusal.contains("names `nmae`"), "{refusal}");
        }
    }
}
