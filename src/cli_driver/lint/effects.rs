//! SPX-LINT019: a declared effect that nothing needs, in `uses` or `permit`.
//!
//! A function needs the effects of its operations and those of the functions it
//! calls. A callee of the same file counts with what it needs itself, so one
//! pass finds an effect that a whole call chain passes on. A callee of another
//! file counts with what it declares. An effect in `uses` with a name of the
//! program itself is a promise of its author and stays silent. So is a provider
//! mode, such as `clock.pinned`, with the capability that it restricts beside
//! it: removing either would lift the restriction or leave it without a subject.
use super::unread::Functions;
use super::{checked_functions, Advice, CheckedModule, Program, Rule, Span};
use semaprax::ast::TypeDeclarationKind;
use semaprax::hir::{self, ResolvedExprKind as E, ResolvedFunction};
use semaprax::lexer::{lex, Token, TokenKind};
use semaprax::project::operation_effects;
use std::collections::{BTreeMap, BTreeSet};

/// `required` names the permits that a Project fixes; `None` fixes them all.
pub(super) fn collect<'a>(
    program: &'a Program,
    checked: &CheckedModule<'a>,
    functions: &Functions<'a>,
    source: &str,
    required: Option<&[String]>,
    found: &mut Vec<Advice>,
) {
    // The end of a resource may need an effect that no call shows.
    if functions.resources {
        return;
    }
    let pairs = checked_functions(program, checked);
    let needs = needs(&pairs, functions);
    // What the module still needs once every list here is corrected.
    let mut needed: BTreeSet<&str> = BTreeSet::new();
    for (function, checked) in &pairs {
        let own = &needs[checked.id.as_str()];
        let declared = checked.effects.iter().map(String::as_str);
        let (kept, unused): (Vec<_>, Vec<_>) = declared.partition(|effect| own.contains(effect));
        needed.extend(kept);
        if !unused.is_empty() {
            let (list, them) = named(&unused);
            found.push(Advice {
                rule: Rule::Effect,
                span: function.name_span,
                subject: unused.join(","),
                message: format!(
                    "`{}` declares {list}, but nothing in it needs {them}",
                    function.name
                ),
                help: "remove the effect from `uses`, here and where only this function needs it"
                    .into(),
            });
        }
    }
    let Some(required) = required.filter(|_| program.agents.is_empty()) else {
        return;
    };
    // Generic functions and methods have no checked form here.
    for function in &program.functions {
        if !needs.contains_key(function.stable_id.as_str()) {
            needed.extend(function.effects.iter().map(String::as_str));
        }
    }
    for declaration in &program.types {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            let effects = methods.iter().flat_map(|method| &method.effects);
            needed.extend(effects.map(String::as_str));
        }
    }
    for interface in &program.interfaces {
        needed.extend(interface.permits.iter().map(String::as_str));
        let effects = interface.imports.iter().flat_map(|import| &import.effects);
        needed.extend(effects.map(String::as_str));
    }
    let permits = program.permits.iter();
    let unused: Vec<_> = permits
        .filter(|permit| !needed.contains(permit.as_str()) && !required.contains(permit))
        .filter(|permit| !promised(permit, &program.permits))
        .map(String::as_str)
        .collect();
    if unused.is_empty() {
        return;
    }
    let tokens = lex(source, &program.path).unwrap_or_default();
    if let Some((span, _)) =
        clause(&tokens, 0, "permit").filter(|(_, listed)| *listed == program.permits)
    {
        let (list, them) = named(&unused);
        found.push(Advice {
            rule: Rule::Effect,
            span,
            subject: unused.join(","),
            message: format!(
                "module `{}` permits {list}, but no function needs {them}",
                program.module
            ),
            help: "remove the effect from `permit`".into(),
        });
    }
}

/// The effects as a phrase, and its pronoun.
fn named(effects: &[&str]) -> (String, &'static str) {
    let list: Vec<_> = effects.iter().map(|effect| format!("`{effect}`")).collect();
    let them = if effects.len() == 1 { "it" } else { "them" };
    (list.join(" and "), them)
}

/// The effects that each function of the file needs.
fn needs<'a>(
    pairs: &[(&'a semaprax::ast::Function, &'a ResolvedFunction)],
    functions: &Functions<'a>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let mut needs = BTreeMap::new();
    let mut calls = BTreeMap::new();
    for &(_, function) in pairs {
        let id = function.id.as_str();
        let declared = function.effects.iter().map(String::as_str);
        // The callers in another file rely on the declared list.
        let own = match body(function, functions).filter(|_| !functions.imported.contains(id)) {
            Some((mut own, called)) => {
                own.extend(
                    declared.filter(|effect| !host(effect) || promised(effect, &function.effects)),
                );
                calls.insert(id, called);
                own
            }
            None => declared.collect(),
        };
        needs.insert(id, own);
    }
    loop {
        let mut changed = false;
        for (&id, called) in &calls {
            let mut own: BTreeSet<&str> = needs.remove(id).unwrap_or_default();
            let before = own.len();
            for callee in called.iter().filter(|callee| callee.id.as_str() != id) {
                match needs.get(callee.id.as_str()) {
                    Some(effects) => own.extend(effects),
                    None => own.extend(callee.effects.iter().map(String::as_str)),
                }
            }
            changed |= own.len() != before;
            needs.insert(id, own);
        }
        if !changed {
            return needs;
        }
    }
}

type Body<'a> = (BTreeSet<&'a str>, Vec<&'a ResolvedFunction>);

/// The effects of the operations in a function, and the functions it calls.
/// `None` when a declaration alone decides what the function needs.
fn body<'a>(function: &'a ResolvedFunction, functions: &Functions<'a>) -> Option<Body<'a>> {
    let mut known = function.yields.is_none();
    let mut own = BTreeSet::new();
    let mut calls = Vec::new();
    hir::function_value::walk(function, |expr| {
        if let Some(effects) = operation_effects(expr) {
            own.extend(effects);
        } else if let Some(called) = functions.called(expr) {
            known &= called.yields.is_none();
            calls.push(called);
        } else if matches!(expr.kind, E::Call { .. }) {
            known &= functions.effectless(expr);
        } else if matches!(expr.kind, E::NativeRustImportCall(_)) {
            known = false;
        }
    });
    known.then_some((own, calls))
}

/// Only an operation of the compiler can need one of these effects.
fn host(effect: &str) -> bool {
    matches!(effect, "clock.read" | "random.read")
        || ["process.", "fs.", "network."]
            .iter()
            .any(|group| effect.starts_with(group))
}

/// Whether `effect` is a provider mode, or a capability that a provider mode of
/// the same `row` restricts. The verifier owns the pairs
/// (`src/source_verify/provider_mode.rs`).
fn promised(effect: &str, row: &[String]) -> bool {
    let mode = match effect {
        "clock.pinned" | "fs.isolated" | "network.http.recorded" => return true,
        "clock.read" => "clock.pinned",
        "fs.read" | "fs.write" => "fs.isolated",
        "network.http" => "network.http.recorded",
        _ => return false,
    };
    row.iter().any(|item| item == mode)
}

/// The first clause `keyword { a.b, c }` at or after a source offset.
fn clause(tokens: &[Token], from: usize, keyword: &str) -> Option<(Span, Vec<String>)> {
    let tokens = &tokens[tokens.partition_point(|token| token.span.start < from)..];
    let is = |token: &Token| matches!(&token.kind, TokenKind::Ident(word) if word == keyword);
    let at = tokens
        .windows(2)
        .position(|pair| is(&pair[0]) && pair[1].kind == TokenKind::LBrace)?;
    let mut names = vec![String::new()];
    for token in &tokens[at + 2..] {
        let name = names.last_mut()?;
        match &token.kind {
            TokenKind::Ident(word) => name.push_str(word),
            TokenKind::Dot => name.push('.'),
            TokenKind::Comma => names.push(String::new()),
            TokenKind::RBrace => return Some((tokens[at].span.merge(token.span), names)),
            _ => return None,
        }
    }
    None
}

/// A finding in `permit` covers its clause; one in `uses` covers the name of
/// the function.
pub(super) fn in_permit(source: &str, end: usize) -> bool {
    source.get(..end).is_some_and(|text| text.ends_with('}'))
}

/// The edit that removes the effects of `subject` from the list of a finding.
pub(super) fn shorten(
    source: &str,
    finding: Span,
    subject: &str,
) -> Result<(usize, usize, String), &'static str> {
    let permit = in_permit(source, finding.end);
    let (from, keyword) = if permit {
        (finding.start, "permit")
    } else {
        (finding.end, "uses")
    };
    let tokens = lex(source, "").map_err(|_| "invalid_span")?;
    let (span, listed) = clause(&tokens, from, keyword).ok_or("invalid_span")?;
    let (mut start, mut end) = (span.start, span.end);
    if source.get(start..end).ok_or("invalid_span")?.contains("//") {
        return Err("comment_in_effects");
    }
    let removed: Vec<_> = subject.split(',').collect();
    let mut kept = listed.clone();
    kept.retain(|effect| !removed.contains(&effect.as_str()));
    // The permits of a single file decide what `run` does with the value of
    // `main`: print it, or return it as the exit status.
    let command = semaprax::source_command::selects_single_file;
    if permit && command(&listed) != command(&kept) {
        return Err("changes_run_result");
    }
    if !kept.is_empty() {
        let list = kept.join(", ");
        return Ok((start, end, format!("{keyword} {{ {list} }}")));
    }
    let line = source[..start].rfind('\n').map_or(0, |at| at + 1);
    let next = source[end..]
        .find('\n')
        .map_or(source.len(), |at| end + at + 1);
    if source[line..start].trim().is_empty() && source[end..next].trim().is_empty() {
        (start, end) = (line, next);
        if source[..start].ends_with("\n\n") && source[end..].starts_with('\n') {
            end += 1;
        }
    } else if source[..start].ends_with(' ') {
        start -= 1;
    }
    Ok((start, end, String::new()))
}
