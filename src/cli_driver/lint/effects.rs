//! SPX-LINT019: an effect in `uses` or `permit` that nothing performs.
//!
//! A function performs the effects of its host operations and those of the
//! functions it calls. A callee of the same file counts with what it performs,
//! so one pass finds a surplus that a whole call chain passes on; a callee of
//! another file counts with what it declares, because this file cannot change
//! that. A body whose effects the declarations decide (an import, a closure, a
//! resource, a `yield`) keeps every effect it declares.
use super::*;
use semaprax::hir::ResolvedTypeDeclarationKind;
use semaprax::lexer::{lex, Token, TokenKind};

/// The module permits that a language command must declare, used or not.
const COMMAND: [&str; 4] = [
    "process.args.read",
    "process.stderr.write",
    "process.stdin.read",
    "process.stdout.write",
];

/// One list with an effect that nothing performs.
pub(super) struct Surplus {
    /// From the keyword to the closing brace.
    pub(super) span: Span,
    keyword: &'static str,
    /// The function, or the module for `permit`.
    owner: String,
    pub(super) extra: Vec<String>,
    kept: Vec<String>,
}

pub(super) type Surpluses = BTreeMap<Location, Surplus>;

/// Both forms start with the keyword, so an edit replaces the whole span.
impl Surplus {
    pub(super) fn replacement(&self) -> String {
        if self.kept.is_empty() {
            String::new()
        } else {
            format!("{} {{ {} }}", self.keyword, self.kept.join(", "))
        }
    }
}

/// The declared effects of every function a call can name.
pub(super) type Declared<'a> = BTreeMap<&'a str, &'a [String]>;

pub(super) fn declared<'a>(modules: &[CheckedModule<'a>]) -> Declared<'a> {
    let functions = modules.iter().flat_map(|module| &module.functions);
    functions
        .map(|function| (function.id.as_str(), function.effects.as_slice()))
        .collect()
}

/// The clause `keyword { a.b, c }` between two source offsets, when it lists
/// exactly `effects`.
fn clause(
    tokens: &[Token],
    (from, until): (usize, usize),
    keyword: &str,
    effects: &[String],
) -> Option<Span> {
    let first = tokens.partition_point(|token| token.span.start < from);
    let last = tokens.partition_point(|token| token.span.start < until);
    let tokens = tokens.get(first..last)?;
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
            TokenKind::RBrace => {
                return (names == effects).then(|| tokens[at].span.merge(token.span));
            }
            _ => return None,
        }
    }
    None
}

/// Whether every effect of the body comes from its operations and calls.
fn direct<'a>(
    function: &'a hir::ResolvedFunction,
    declared: &Declared<'_>,
) -> Option<(BTreeSet<String>, BTreeSet<&'a str>)> {
    if function.yields.is_some() {
        return None;
    }
    let mut known = true;
    let mut effects = BTreeSet::new();
    let mut calls = BTreeSet::new();
    hir::function_value::walk(function, |expr| {
        match hir::function_value::performed_effects(expr) {
            Some(performed) => effects.extend(performed.into_iter().map(str::to_owned)),
            None => known = false,
        }
        let callee = match &expr.kind {
            // An instance of a generic function has another identity.
            ResolvedExprKind::Call {
                instance: Some(_), ..
            } => {
                known = false;
                return;
            }
            ResolvedExprKind::Call { callee, .. } => callee.as_str(),
            ResolvedExprKind::FunctionReference { target } => target.as_str(),
            _ => return,
        };
        if declared.contains_key(callee) {
            calls.insert(callee);
        } else {
            known &= callee.starts_with("core.");
        }
    });
    known.then_some((effects, calls))
}

/// The lists of one file. `fixed` says that the Project fixes its permits.
pub(super) fn collect(
    source: &str,
    program: &Program,
    checked: &CheckedModule<'_>,
    declared: &Declared<'_>,
    resources: bool,
    fixed: bool,
) -> Surpluses {
    let mut found = Surpluses::new();
    let listed =
        !program.permits.is_empty() || program.functions.iter().any(|f| !f.effects.is_empty());
    if !listed || !program.agents.is_empty() {
        return found;
    }
    let Ok(tokens) = lex(source, &program.path) else {
        return found;
    };
    let authored: BTreeMap<_, _> = program
        .functions
        .iter()
        .map(|function| (function.stable_id.as_str(), function))
        .collect();
    // What each function of this file performs. A function that this pass
    // cannot follow or edit performs all that it declares.
    let mut performed: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut calls = BTreeMap::new();
    let mut clauses = BTreeMap::new();
    for function in &checked.functions {
        let id = function.id.as_str();
        let list = authored.get(id).and_then(|authored| {
            let range = (authored.name_span.end, authored.body.span.start);
            clause(&tokens, range, "uses", &authored.effects)
        });
        let body = match list {
            Some(_) if resources => None,
            // Without a list there is nothing to declare or to remove.
            None => None,
            Some(_) => direct(function, declared),
        };
        let own = match (list, body) {
            (Some(span), Some((own, called))) => {
                clauses.insert(id, span);
                calls.insert(id, called);
                own
            }
            _ => function.effects.iter().cloned().collect(),
        };
        performed.insert(id, own);
    }
    loop {
        let mut changed = false;
        for (id, called) in &calls {
            let mut own = performed.remove(*id).unwrap_or_default();
            let before = own.len();
            for callee in called.iter().filter(|callee| *callee != id) {
                match performed.get(*callee) {
                    Some(effects) => own.extend(effects.iter().cloned()),
                    None => own.extend(declared[*callee].iter().cloned()),
                }
            }
            changed |= own.len() != before;
            performed.insert(*id, own);
        }
        if !changed {
            break;
        }
    }
    let mut report =
        |span: Span, keyword, owner: &str, effects: &[String], keep: &dyn Fn(&str) -> bool| {
            let (kept, extra): (Vec<_>, Vec<_>) =
                effects.iter().cloned().partition(|effect| keep(effect));
            if !extra.is_empty() {
                let owner = owner.to_owned();
                let surplus = Surplus {
                    span,
                    keyword,
                    owner,
                    extra,
                    kept,
                };
                found.insert(location(span), surplus);
            }
        };
    // The permits that the remaining lists and the interfaces still need.
    let mut needed: BTreeSet<&str> = BTreeSet::new();
    for interface in &program.interfaces {
        needed.extend(interface.permits.iter().map(String::as_str));
        for import in &interface.imports {
            needed.extend(import.effects.iter().map(String::as_str));
        }
    }
    for function in &checked.functions {
        let own = &performed[function.id.as_str()];
        if let Some(span) = clauses.get(function.id.as_str()) {
            let keep = |effect: &str| own.contains(effect);
            report(*span, "uses", &function.name, &function.effects, &keep);
        }
        let kept = function.effects.iter().map(String::as_str);
        needed.extend(kept.filter(|effect| own.contains(*effect)));
    }
    for function in &program.functions {
        if !performed.contains_key(function.stable_id.as_str()) {
            needed.extend(function.effects.iter().map(String::as_str));
        }
    }
    let command = program.permits.len() == COMMAND.len()
        && program
            .permits
            .iter()
            .all(|permit| COMMAND.contains(&permit.as_str()));
    if !fixed && !command {
        let start = program.functions.iter().map(|f| f.span.start).min();
        let range = (0, start.unwrap_or(source.len()));
        if let Some(span) = clause(&tokens, range, "permit", &program.permits) {
            let keep = |effect: &str| needed.contains(effect);
            report(span, "permit", &program.module, &program.permits, &keep);
        }
    }
    found
}

/// Whether any module declares a resource, whose finalizer has its own effects.
pub(super) fn resources(modules: &[CheckedModule<'_>]) -> bool {
    let mut types = modules.iter().flat_map(|module| &module.types);
    types.any(|ty| matches!(ty.kind, ResolvedTypeDeclarationKind::Resource { .. }))
}

/// The lists of a standalone file. A file below a Project manifest may be the
/// entry of that Project, which fixes the permits.
pub(super) fn alone(source: &str, program: &Program, resolved: &hir::ResolvedProgram) -> Surpluses {
    let modules = [CheckedModule::from(resolved)];
    let declared = declared(&modules);
    let fixed = project::manifest_of(Path::new(&program.path)).is_some();
    let resources = resources(&modules);
    collect(source, program, &modules[0], &declared, resources, fixed)
}

pub(super) fn add(findings: &mut Findings, surpluses: &Surpluses) {
    for (key, surplus) in surpluses {
        findings.insert((*key, Rule::Effects), (Rule::Effects, surplus.span));
    }
}

/// Name the effects in the warnings that report them.
pub(super) fn explain(warnings: &mut [Diagnostic], surpluses: &Surpluses) {
    let code = Rule::Effects.warning(Span::default()).code;
    for warning in warnings.iter_mut().filter(|warning| warning.code == code) {
        let Some(surplus) = warning.span.and_then(|span| surpluses.get(&location(span))) else {
            continue;
        };
        let names = surplus.extra.join("`, `");
        let owner = &surplus.owner;
        let message = if surplus.keyword == "uses" {
            format!("`{owner}` declares `{names}`, but nothing it calls performs it")
        } else {
            format!("module `{owner}` permits `{names}`, but no function performs it")
        };
        warning.message = message.into();
        let replacement = surplus.replacement();
        warning.help = Some(if replacement.is_empty() {
            format!(
                "remove `{} {{ {} }}`",
                surplus.keyword,
                surplus.extra.join(", ")
            )
        } else {
            format!("write `{replacement}`")
        });
    }
}
