//! Exact edits for single diagnostics of `check <file> --json` and `fix --apply`.
//!
//! Each fix starts from one diagnostic, reuses the edit rules and mapping of
//! the parent module, and is returned only when checking the edited text
//! removes that diagnostic and adds no error. Nothing here writes a file.
pub(crate) use super::digest;
use super::{apply, original, propose, Edit, MAX_BUFFER, MAX_EDITS, MAX_ROUNDS};
use semaprax::ast::Function;
use semaprax::diagnostic::Diagnostic;
use semaprax::lexer::{lex, Token, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// Candidate checks one invocation may spend on attaching fixes.
const ATTACH_CHECKS: usize = 32;
/// Candidate checks one invocation may spend on applying fixes.
const APPLY_CHECKS: usize = 256;

/// Why a fix needs a decision before it is applied. Ordered by weight.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Review {
    /// Replaces an automatic identity, which other tools may already refer to.
    Identity,
    /// Extends the module's `permit` set, so the module gains authority.
    Permit,
}

impl Review {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "identity" => Some(Self::Identity),
            "permit" => Some(Self::Permit),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::Permit => "permit",
        }
    }
}

pub(crate) struct Fix {
    review: Option<Review>,
    edits: Vec<Edit>,
    candidate: String,
}

pub(crate) fn sha256(source: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

/// The same diagnostics, in the same order, as `check <file>`.
fn diagnose(source: &str, path: &Path) -> Vec<Diagnostic> {
    match semaprax::parse(source, path) {
        Ok(program) => semaprax::verify::analyze(&program).diagnostics,
        Err(error) => vec![error],
    }
}

/// The optional `fix` member for each diagnostic, in the same order.
pub(crate) fn attach(source: &str, path: &Path, rows: &[Diagnostic]) -> Vec<Option<Value>> {
    let source_sha256 = sha256(source);
    let mut checks = ATTACH_CHECKS;
    rows.iter()
        .map(|row| {
            let fix = derive(source, path, rows, row, &mut checks)?;
            let edits: Vec<_> = fix
                .edits
                .iter()
                .map(|e| json!({"start":e.start,"end":e.end,"replacement":e.text}))
                .collect();
            Some(json!({
                "source_sha256": source_sha256,
                "candidate_sha256": sha256(&fix.candidate),
                "review": fix.review.map(Review::as_str),
                "edits": edits,
            }))
        })
        .collect()
}

/// Apply every checked fix, one at a time, re-deriving after each. A fix that
/// needs review is applied only when the caller accepted that kind.
pub(crate) fn apply_all(source: &str, path: &Path, accepted: Option<Review>) -> (String, Value) {
    let mut working = source.to_owned();
    let mut checks = APPLY_CHECKS;
    let mut applied = Vec::new();
    let mut pending;
    let rows = loop {
        let rows = diagnose(&working, path);
        pending = Vec::new();
        let mut next = None;
        for row in &rows {
            let Some(fix) = derive(&working, path, &rows, row, &mut checks) else {
                continue;
            };
            match fix.review {
                Some(kind) if accepted != Some(kind) => {
                    pending.push(json!({"code":row.code,"review":kind.as_str()}));
                }
                _ => {
                    applied.push(row.code);
                    next = Some(fix.candidate);
                    break;
                }
            }
        }
        match next {
            Some(candidate) => working = candidate,
            None => break rows,
        }
    };
    let errors = rows.iter().filter(|r| r.severity.is_error()).count();
    let report = json!({
        "schema": "semaprax.fix-apply.v1",
        "status": if applied.is_empty() { "unchanged" } else { "applied" },
        "source_sha256": sha256(source),
        "candidate_sha256": sha256(&working),
        "applied": applied,
        "needs_review": pending,
        "remaining": {"errors": errors, "warnings": rows.len() - errors},
    });
    (working, report)
}

type Key<'a> = (&'a str, &'a str);

fn count(rows: &[Diagnostic], errors_only: bool) -> BTreeMap<Key<'_>, usize> {
    let mut counts = BTreeMap::new();
    for row in rows
        .iter()
        .filter(|r| !errors_only || r.severity.is_error())
    {
        *counts.entry((row.code, row.message.as_ref())).or_default() += 1;
    }
    counts
}

// A comma is a single checked repair, never the start of a chain. A
// positional record or a callback can have exactly the same token prefix.
fn literal_comma(source: &str, path: &Path, row: &Diagnostic, checks: &mut usize) -> Option<Fix> {
    use semaprax::ast::ExprKind;
    let span = row.span?;
    let tokens = lex(source, super::super::LABEL).ok()?;
    let at = tokens
        .binary_search_by_key(&span.start, |t| t.span.start)
        .ok()?;
    let left = tokens.get(at.checked_sub(1)?)?;
    let right = tokens.get(at)?;
    if right.span != span
        || left.span.end >= span.start
        || !matches!(
            tokens.get(at.checked_sub(2)?)?.kind,
            TokenKind::LParen | TokenKind::Comma
        )
        || !matches!(
            tokens.get(at + 1)?.kind,
            TokenKind::Comma | TokenKind::RParen
        )
    {
        return None;
    }
    for token in [left, right] {
        let raw = source.get(token.span.start..token.span.end)?;
        if !matches!(token.kind, TokenKind::Int(_))
            || raw.is_empty()
            || !raw.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
    }

    *checks = checks.checked_sub(1)?;
    let mut edits = vec![Edit {
        start: left.span.end,
        end: left.span.end,
        text: ",".into(),
        code: row.code.into(),
    }];
    let candidate = apply(source, &mut edits)?;
    let program = semaprax::parse(&candidate, path).ok()?;
    // The comma moves the second span by one UTF-8 byte. Both complete
    // arguments must still be the original literals, in this exact order.
    let mut call = None;
    let mut ambiguous = false;
    for owner in &program.functions {
        for root in owner
            .requires
            .iter()
            .chain(&owner.ensures)
            .chain([&owner.body])
        {
            root.visit_all_nodes(&mut |expr| {
                let ExprKind::Call {
                    name,
                    args,
                    type_arguments,
                } = &expr.kind
                else {
                    return;
                };
                if type_arguments.is_empty()
                    && args.windows(2).any(|pair| {
                        pair[0].span == left.span
                            && pair[1].span.start == span.start + 1
                            && pair[1].span.end == span.end + 1
                            && matches!(pair[0].kind, ExprKind::Int(_))
                            && matches!(pair[1].kind, ExprKind::Int(_))
                    })
                {
                    ambiguous |= call.is_some();
                    call = Some((owner.span.start, expr.span.start, name.clone(), args.len()));
                }
            });
        }
    }
    let (owner_start, start, name, arity) = call?;
    let callee = tokens.binary_search_by_key(&start, |t| t.span.start).ok()?;
    if ambiguous
        || ident(tokens.get(callee)?)? != name
        || !matches!(tokens.get(callee + 1)?.kind, TokenKind::LParen)
        || matches!(
            tokens.get(callee.checked_sub(1)?)?.kind,
            TokenKind::Dot | TokenKind::ColonColon
        )
    {
        return None;
    }
    // A previous non-call use in this function could be a parameter or
    // a local binding to a function value with exactly the same signature.
    if tokens[..=callee].windows(2).any(|pair| {
        pair[0].span.start >= owner_start
            && ident(&pair[0]) == Some(name.as_str())
            && pair[1].kind != TokenKind::LParen
    }) {
        return None;
    }
    let declared = program.functions.iter().any(|f| {
        f.name == name
            && f.params.len() == arity
            && f.type_parameters.is_empty()
            && f.yields.is_none()
            && f.follows.is_none()
            && candidate.get(f.name_span.start..f.name_span.end) == Some(name.as_str())
    });
    if !declared
        || semaprax::verify::analyze(&program)
            .diagnostics
            .iter()
            .any(|d| d.severity.is_error())
    {
        return None;
    }
    Some(Fix {
        review: None,
        edits,
        candidate,
    })
}

/// Grow one diagnostic's edits until the checked text has no added error. An
/// error the edit exposes, such as a caller that now lacks the effect, must
/// itself have a certain edit; otherwise the whole fix is withheld.
fn derive(
    source: &str,
    path: &Path,
    before: &[Diagnostic],
    row: &Diagnostic,
    checks: &mut usize,
) -> Option<Fix> {
    if source.len() > MAX_BUFFER {
        return None;
    }
    // A delimiter fix stands alone. Do not follow it with a name,
    // permission or identity change to make a broken candidate pass.
    if let Some(close) = row.delimiter_replacement(source) {
        let span = row.span?;
        *checks = checks.checked_sub(1)?;
        let mut edits = vec![Edit {
            start: span.start,
            end: span.end,
            text: close.to_string(),
            code: row.code.to_owned(),
        }];
        let candidate = apply(source, &mut edits)?;
        return (!diagnose(&candidate, path)
            .iter()
            .any(|d| d.severity.is_error()))
        .then_some(Fix {
            review: None,
            edits,
            candidate,
        });
    }
    if row.code == "SPX-P106"
        && row.message == "expected `)` after call arguments"
        && source
            .as_bytes()
            .get(row.span?.start)
            .is_some_and(u8::is_ascii_digit)
    {
        return literal_comma(source, path, row, checks);
    }
    let key = (row.code, row.message.as_ref());
    let known = count(before, true);
    let (edit, mut review) = certain(source, path, row)?;
    let mut edits = vec![edit];
    for _ in 0..MAX_ROUNDS {
        *checks = checks.checked_sub(1)?;
        let candidate = apply(source, &mut edits)?;
        let after = diagnose(&candidate, path);
        let mut seen = BTreeMap::new();
        let added = after.iter().filter(|r| r.severity.is_error()).find(|r| {
            let key = (r.code, r.message.as_ref());
            let n = seen.entry(key).or_insert(0usize);
            *n += 1;
            *n > known.get(&key).copied().unwrap_or(0)
        });
        let Some(added) = added else {
            let left = count(&after, false).get(&key).copied().unwrap_or(0);
            let had = count(before, false).get(&key).copied().unwrap_or(0);
            return (left < had).then_some(Fix {
                review,
                edits,
                candidate,
            });
        };
        if edits.len() == MAX_EDITS {
            return None;
        }
        let (edit, more) = certain(&candidate, path, added)?;
        review = review.max(more);
        edits.push(original(edit, &edits)?);
    }
    None
}

// Use only the verifier's unique candidate. The original source must
// have the diagnosed name at the start of the call span.
fn call_spelling(row: &Diagnostic, part: &str) -> Option<Edit> {
    let name = row
        .message
        .strip_prefix("unknown function `")?
        .strip_suffix('`')?;
    let new = row
        .help
        .as_deref()?
        .lines()
        .next()?
        .strip_prefix("did you mean `")?
        .strip_suffix("`?")?;
    let rest = part.strip_prefix(name)?;
    if new == "main" || rest.starts_with(word) || !misspelled(name, new) {
        return None;
    }
    let start = row.span?.start;
    Some(Edit {
        start,
        end: start + name.len(),
        text: new.to_owned(),
        code: row.code.into(),
    })
}

// Index the current buffer once per diagnostic round. Unlike a file fix,
// an editor batch must target a direct call to a local, ordinary, pure
// declaration, even when the caller already has an effect permit.
pub(super) struct LocalCalls {
    names: std::collections::BTreeSet<String>,
    tokens: Vec<Token>,
}

impl LocalCalls {
    pub(super) fn collect(source: &str) -> Option<Self> {
        let program = semaprax::parse(source, super::super::LABEL).ok()?;
        let names = program
            .functions
            .iter()
            .filter(|f| {
                f.effects.is_empty()
                    && f.yields.is_none()
                    && f.follows.is_none()
                    && f.type_parameters.is_empty()
                    && source.get(f.name_span.start..f.name_span.end) == Some(f.name.as_str())
            })
            .map(|f| f.name.clone())
            .collect();
        let tokens = lex(source, super::super::LABEL).ok()?;
        Some(Self { names, tokens })
    }

    pub(super) fn propose(&self, source: &str, row: &Diagnostic) -> Option<Edit> {
        let span = row.span?;
        let part = source.get(span.start..span.end)?;
        if part.len() > 4096 {
            return None;
        }
        let edit = call_spelling(row, part)?;
        let at = self
            .tokens
            .binary_search_by_key(&span.start, |t| t.span.start)
            .ok()?;
        let token = self.tokens.get(at)?;
        if !self.names.contains(&edit.text)
            || token.span.end != edit.end
            || ident(token)? != source.get(edit.start..edit.end)?
            || !matches!(self.tokens.get(at + 1)?.kind, TokenKind::LParen)
            || at > 0
                && matches!(
                    self.tokens[at - 1].kind,
                    TokenKind::Dot | TokenKind::ColonColon
                )
        {
            return None;
        }
        Some(edit)
    }
}

fn certain(source: &str, path: &Path, row: &Diagnostic) -> Option<(Edit, Option<Review>)> {
    let span = row.span?;
    let message = row.message.as_ref();
    let part = source.get(span.start..span.end)?;
    let edit = |start, end, text: String| Edit {
        start,
        end,
        text,
        code: row.code.to_owned(),
    };
    match row.code {
        "SPX-P106"
            if matches!(part, "break" | "continue")
                && message == format!("expected `;` after `{part}`") =>
        {
            Some((edit(span.end, span.end, ";".into()), None))
        }
        "SPX-T202" => {
            let (name, _) = message.strip_prefix("unknown value `")?.split_once('`')?;
            if part != name {
                return None;
            }
            let new = nearest_value(source, path, span.start, name)?;
            Some((edit(span.start, span.end, new), None))
        }
        "SPX-T203" => Some((call_spelling(row, part)?, None)),
        "SPX-U101" => {
            let (_, rest) = message.split_once("immutable binding `")?;
            let (name, _) = rest.split_once('`')?;
            let at = only_let(source, path, span.start, name)?;
            Some((edit(at, at, "mut ".into()), None))
        }
        "SPX-E102" => {
            let (_, rest) = message.split_once("` requires effect `")?;
            let (effect, _) = rest.split_once('`')?;
            let (start, end, text) = uses(source, path, span.start, effect)?;
            Some((edit(start, end, text), None))
        }
        "SPX-E101" => {
            let (_, rest) = message.split_once("` uses `")?;
            let (effect, _) = rest.split_once('`')?;
            let (start, end, text) = permit(source, effect)?;
            Some((edit(start, end, text), Some(Review::Permit)))
        }
        "SPX-S103" | "SPX-S108" if message.contains("has an automatic identity") => {
            let (at, text) = identity(source, span.start, part)?;
            Some((edit(at, at, text), Some(Review::Identity)))
        }
        // The first identity of a declaration that cannot exist without one.
        "SPX-P124" if message == "agent declarations require an explicit @id identity" => {
            let (at, text) = identity(source, span.start, part)?;
            Some((edit(at, at, text), None))
        }
        _ => propose(source, row).map(|edit| (edit, None)),
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// One insertion, deletion, substitution or swap of neighbors.
fn one_slip(a: &[u8], b: &[u8]) -> bool {
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    match b.len() - a.len() {
        0 if i == a.len() => false,
        0 => {
            a[i + 1..] == b[i + 1..]
                || i + 1 < a.len()
                    && a[i] == b[i + 1]
                    && a[i + 1] == b[i]
                    && a[i + 2..] == b[i + 2..]
        }
        1 => a[i..] == b[i + 1..],
        _ => false,
    }
}

/// Short names and names that differ only in digits (`x1`, `x2`) are separate
/// names rather than slips.
fn misspelled(old: &str, new: &str) -> bool {
    let letters = |s: &str| {
        s.chars()
            .filter(|c| !c.is_ascii_digit())
            .collect::<String>()
    };
    new.len() >= 3
        && new.chars().all(word)
        && one_slip(old.as_bytes(), new.as_bytes())
        && letters(old) != letters(new)
}

/// The tokens and innermost function around `at`.
fn enclosing(source: &str, path: &Path, at: usize) -> Option<(Vec<Token>, Function)> {
    let mut program = semaprax::parse(source, path).ok()?;
    let function = std::mem::take(&mut program.functions)
        .into_iter()
        .filter(|f| f.span.start <= at && at < f.span.end)
        .min_by_key(|f| f.span.end - f.span.start)?;
    let mut tokens = lex(source, super::super::LABEL).ok()?;
    tokens.retain(|t| t.span.start >= function.span.start && t.span.end <= function.span.end);
    Some((tokens, function))
}

fn ident(token: &Token) -> Option<&str> {
    match &token.kind {
        TokenKind::Ident(name) => Some(name),
        _ => None,
    }
}

/// Any other name in the function counts as a competitor, so a tie withholds
/// the edit. The later check decides whether the one match is in scope.
fn nearest_value(source: &str, path: &Path, at: usize, name: &str) -> Option<String> {
    let (tokens, _) = enclosing(source, path, at)?;
    let mut near: Vec<_> = tokens
        .iter()
        .filter_map(ident)
        .filter(|other| one_slip(name.as_bytes(), other.as_bytes()))
        .collect();
    near.sort_unstable();
    near.dedup();
    match near[..] {
        [one] if misspelled(name, one) => Some(one.to_owned()),
        _ => None,
    }
}

fn only_let(source: &str, path: &Path, at: usize, name: &str) -> Option<usize> {
    let (tokens, _) = enclosing(source, path, at)?;
    let mut sites = tokens
        .windows(2)
        .filter(|w| ident(&w[0]) == Some("let") && ident(&w[1]) == Some(name));
    let site = sites.next()?[1].span.start;
    sites.next().is_none().then_some(site)
}

fn effect_name(effect: &str) -> bool {
    !effect.is_empty() && effect.chars().all(|c| word(c) || c == '.')
}

/// Add `effect` to the first `keyword { ... }` set in `tokens`.
fn extend_set(tokens: &[Token], keyword: &str, effect: &str) -> Option<(usize, usize, String)> {
    let open = 1 + tokens
        .windows(2)
        .position(|w| ident(&w[0]) == Some(keyword) && w[1].kind == TokenKind::LBrace)?;
    let close = open
        + tokens[open..]
            .iter()
            .position(|t| t.kind == TokenKind::RBrace)?;
    let last = &tokens[close - 1];
    let text = match last.kind {
        TokenKind::LBrace => format!(" {effect} "),
        TokenKind::Comma => format!(" {effect}"),
        _ => format!(", {effect}"),
    };
    Some((last.span.end, last.span.end, text))
}

fn uses(source: &str, path: &Path, at: usize, effect: &str) -> Option<(usize, usize, String)> {
    let (mut tokens, function) = enclosing(source, path, at)?;
    let body = tokens
        .iter()
        .position(|t| t.span.start == function.body.span.start)?;
    if !effect_name(effect) || tokens[body].kind != TokenKind::LBrace {
        return None;
    }
    tokens.truncate(body + 1);
    if let Some(edit) = extend_set(&tokens[..body], "uses", effect) {
        return Some(edit);
    }
    // `uses` comes first among the clauses, after the result type.
    let mut depth = 0usize;
    let next = tokens.iter().position(|t| {
        match t.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0
            && t.span.start > function.name_span.start
            && (t.span.start == function.body.span.start
                || matches!(
                    ident(t),
                    Some("yields" | "follows" | "requires" | "ensures" | "decreases")
                ))
    })?;
    let start = tokens.get(next.checked_sub(1)?)?.span.end;
    let end = tokens[next].span.start;
    let line = source[..function.span.start]
        .rfind('\n')
        .map_or(0, |i| i + 1);
    let indent: String = source[line..]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .collect();
    let clause = format!("\n{indent}    uses {{ {effect} }}");
    Some(
        if next == body && source.get(start..end)?.trim().is_empty() {
            (start, end, format!("{clause}\n{indent}"))
        } else {
            (start, start, clause)
        },
    )
}

/// `permit` follows the `module` line and its uses, before any declaration.
fn permit(source: &str, effect: &str) -> Option<(usize, usize, String)> {
    if !effect_name(effect) {
        return None;
    }
    let tokens = lex(source, super::super::LABEL).ok()?;
    let mut end = 0;
    let mut i = 0;
    while matches!(ident(tokens.get(i)?), Some("module" | "use")) {
        i += tokens[i..]
            .iter()
            .position(|t| t.kind == TokenKind::Semicolon)?;
        end = tokens[i].span.end;
        i += 1;
    }
    if ident(&tokens[i]) == Some("permit") {
        return extend_set(&tokens[i..], "permit", effect);
    }
    (end != 0).then(|| (end, end, format!("\n\npermit {{ {effect} }}")))
}

/// `@id("module.name")` on its own line before a top-level declaration.
fn identity(source: &str, at: usize, name: &str) -> Option<(usize, String)> {
    let line = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let keywords = &source[line..at];
    if name.is_empty()
        || !name.chars().all(word)
        || !keywords.starts_with(|c: char| c.is_ascii_lowercase())
        || !keywords.chars().all(|c| c.is_ascii_lowercase() || c == ' ')
    {
        return None;
    }
    let tokens = lex(source, super::super::LABEL).ok()?;
    if ident(tokens.first()?) != Some("module") {
        return None;
    }
    let end = tokens.iter().position(|t| t.kind == TokenKind::Semicolon)?;
    let module = source.get(tokens.get(1)?.span.start..tokens[end].span.start)?;
    let id = format!("\"{}.{name}\"", module.trim());
    if !effect_name(module.trim()) || source.contains(&id) {
        return None;
    }
    Some((line, format!("@id({id})\n")))
}
