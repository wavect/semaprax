//! Optional advice on checked standalone source. Never part of admission or code generation.

use super::{
    cli, graph, hir, load, lost_report, publish_diagnostics, publish_line, report, terminal_field,
    Diagnostic,
};
use semaprax::ast::{
    expression_statement, BinaryOp, Expr, ExprKind, LetSyntax, Program, Span, Statement,
};
use semaprax::hir::{ResolvedExprKind, ResolvedStatement};
use semaprax::project::CheckedModule;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[path = "lint/advice.rs"]
mod advice;
#[path = "lint/arguments.rs"]
mod arguments;
#[path = "lint/arms.rs"]
mod arms;
#[path = "lint/body.rs"]
mod body;
#[path = "lint/conditions.rs"]
mod conditions;
#[path = "lint/contracts.rs"]
mod contracts;
#[path = "lint/copies.rs"]
mod copies;
#[path = "lint/effects.rs"]
mod effects;
#[path = "lint/endless.rs"]
mod endless;
#[path = "lint/fallbacks.rs"]
mod fallbacks;
#[path = "lint/flow.rs"]
mod flow;
#[path = "lint/frames.rs"]
mod frames;
#[path = "lint/measure.rs"]
mod measure;
#[path = "lint/names.rs"]
mod names;
#[path = "lint/prepend_sites.rs"]
mod prepend_sites;
#[path = "lint/quality.rs"]
pub(super) mod quality;
#[path = "lint/prepends.rs"]
mod prepends;
#[path = "lint/project.rs"]
mod project;
#[path = "lint/repair.rs"]
mod repair;
#[path = "lint/repeats.rs"]
mod repeats;
#[path = "lint/review.rs"]
mod review;
#[path = "lint/unread.rs"]
mod unread;
#[path = "lint/usage.rs"]
mod usage;
#[path = "lint/vacuous.rs"]
mod vacuous;
#[path = "lint/values.rs"]
mod values;

const MAX_SHOWN: usize = 64;
const MAX_INPUT: u64 = 1 << 20;
const MAX_PATH: usize = 1024;
const USAGE: &str = "expected semaprax check <file|project> --lint [--json]";

pub(super) fn session_review(
    source: &str,
    program: &Program,
    checked: &hir::Analysis,
) -> Option<String> {
    review::render(
        program,
        checked.resolved.as_ref()?,
        source,
        checked.diagnostics.len(),
        review::Mode::Full,
    )
    .ok()
}

/// The warnings that `check --lint` prints for a standalone file after the
/// ordinary diagnostics, at most `limit`, and how many there are.
pub(super) fn file(
    program: &Program,
    resolved: &hir::ResolvedProgram,
    source: &str,
    limit: usize,
) -> (Vec<Diagnostic>, usize) {
    let flows = flow::alone(resolved.into());
    let advice = advice_alone(program, resolved, source);
    let findings = findings(program, &resolved.into(), &flows, &advice);
    let total = findings.len();
    let paths = [program.path.as_str()];
    let shown = warnings(program, findings, &flows, &advice, &paths, limit);
    (shown, total)
}

pub(super) use project::{
    dependencies, file_clauses, file_refutations, fixes as project_fixes, joined_refutations,
    joined_warnings, manifest_of, observing, project_refutations, prove_laws, prove_project_laws,
    proved_clauses, warnings as project_warnings, with_refutations, Chosen, Observed,
};
pub(super) use repair::{file_fixes, Fix};

pub(super) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--lint")
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let path = cli::project::resolve_positional(args[1].as_str().into());
    let path = path.as_path();
    let named = !args[1].is_empty() && args[1].len() <= MAX_PATH && !args[1].starts_with('-');
    let manifest = named && cli::project::is_project_manifest(path);
    if !named
        || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_INPUT)
    {
        eprintln!("{USAGE}");
        return Err(2);
    }
    let mut flags = &args[3..];
    let json = flags.last().is_some_and(|flag| flag == "--json");
    if json {
        flags = &flags[..flags.len() - 1];
    }
    let fatal = match flags {
        [flag] if flag == "--prepends" => return prepends::run(path, manifest, json),
        [flag] if flag == "--frames" => return frames::run(path, manifest, json),
        [] if manifest => return project::run(path, None, json, false),
        [flag] if manifest && flag == "--fatal-warnings" => {
            return project::run(path, None, json, true)
        }
        _ if manifest => {
            eprintln!("{USAGE}");
            return Err(2);
        }
        [flag] if flag == "--review" && json => return review::run(path, review::Mode::Full),
        [flag, mode] if flag == "--review" && mode == "--brief" && json => {
            return review::run(path, review::Mode::Brief)
        }
        [flag, mode] if flag == "--review" && mode == "--summary" && !json => {
            return review::run(path, review::Mode::Summary)
        }
        [flag, mode] if flag == "--review" && mode == "--lines" && !json => {
            return review::run(path, review::Mode::Lines)
        }
        [flag] if flag == "--rename-plan" && json => return repair::rename(path, None),
        [flag, digest] if flag == "--rename-preview" && !json => {
            return repair::rename(path, Some(digest))
        }
        [] => false,
        [flag] if flag == "--fatal-warnings" => true,
        [flag] if flag == "--fix-plan" => return repair::run(path, json, None),
        [flag, digest] if flag == "--fix-preview" && !json => {
            return repair::run(path, false, Some(digest))
        }
        _ => {
            eprintln!("{USAGE}");
            return Err(2);
        }
    };
    let program = load(path).map_err(|errors| report(&errors, json))?;
    if !program.module_uses.is_empty() {
        if let Some(manifest) = project::manifest_of(path) {
            return project::run(&manifest, Some(path), json, fatal);
        }
    }
    let analysis = semaprax::verify::analyze(&program);
    publish_diagnostics(&analysis.diagnostics, json).map_err(lost_report)?;
    let Some(resolved) = analysis.resolved else {
        return Err(1);
    };
    let source = repair::snapshot(path)?;
    let (warnings, total) = file(&program, &resolved, &source, MAX_SHOWN);
    let shown = warnings.len();
    let omitted = total - shown;
    let unfollowed = flow::alone((&resolved).into()).ends.len();
    let refuted = file_refutations(&program.path, &source, &resolved);
    publish_diagnostics(&refuted, json).map_err(lost_report)?;
    publish_diagnostics(&warnings, json).map_err(lost_report)?;
    let revision = graph::revision(&program);
    if json {
        let mut lint = serde_json::json!(
            {"schema":"semaprax.lint.v1","total":total,"shown":shown,"omitted":omitted});
        if unfollowed != 0 {
            lint["unfollowed"] = unfollowed.into();
        }
        publish_line(format_args!(
            "{}",
            serde_json::json!({
                "status":"verified", "path":program.path, "revision":revision, "lint":lint
            })
        ))
        .map_err(lost_report)?;
    } else {
        let path = terminal_field(&program.path);
        publish_line(format_args!(
            "verified {path} ({revision})\nlint warnings {total}, shown {shown}, omitted {omitted}"
        ))
        .map_err(lost_report)?;
        if unfollowed != 0 {
            publish_line(format_args!("{}", unfollowed_line(unfollowed))).map_err(lost_report)?;
        }
    }
    if fatal && (total != 0 || !analysis.diagnostics.is_empty() || !refuted.is_empty()) {
        return Err(1);
    }
    Ok(())
}

/// Silence must not read as safety where a rule stopped following.
fn unfollowed_line(count: usize) -> String {
    format!("flows not followed into a vector, map, set, box or closure: {count}")
}

/// The first `limit` findings of one file as diagnostics.
fn warnings(
    program: &Program,
    findings: Findings,
    flows: &flow::Flows,
    advice: &Advices,
    paths: &[&str],
    limit: usize,
) -> Vec<Diagnostic> {
    let copies = copies::collect(program);
    findings
        .into_values()
        .take(limit)
        .map(|(rule, span)| {
            let warning = match rule {
                Rule::Environment | Rule::Input => flows
                    .found
                    .get(&(location(span), rule.warning(span).code))
                    .map(|flow| flow.warning(paths)),
                Rule::Copy => copies.get(&location(span)).map(copies::Copy::warning),
                Rule::Kept => copies::kept(program)
                    .get(&location(span))
                    .map(copies::Kept::warning),
                _ => advice.get(&(location(span), rule)).map(Advice::warning),
            };
            warning
                .unwrap_or_else(|| rule.warning(span))
                .at_path(&program.path)
        })
        .collect()
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Rule {
    Discard,
    Read,
    Unused,
    Environment,
    Copy,
    Vacuous,
    Input,
    Unread,
    Arm,
    Condition,
    Contract,
    Endless,
    Effect,
    Argument,
    Repeat,
    Name,
    Kept,
    Fallback,
}

impl Rule {
    fn warning(self, span: Span) -> Diagnostic {
        match self {
            Self::Discard => Diagnostic::warning(
                "SPX-LINT001",
                "discarded scalar expression has no observable effect",
                span,
            )
            .with_help("use the result or remove the expression statement"),
            Self::Unused => Diagnostic::warning(
                "SPX-LINT003",
                "immutable local initialized with a scalar literal is unused",
                span,
            )
            .with_help("use the binding or prefix its name with an underscore if intentional"),
            Self::Vacuous => Diagnostic::warning(
                "SPX-LINT012",
                "this contract clause holds for every value",
                span,
            )
            .with_help("state what the function requires or promises, or remove the clause"),
            Self::Environment => {
                Diagnostic::warning("SPX-LINT010", "environment text reaches an output", span)
            }
            Self::Input => {
                Diagnostic::warning("SPX-LINT013", "input text names a destination", span)
            }
            Self::Copy => {
                Diagnostic::warning("SPX-LINT011", "a loop copies one text in every pass", span)
            }
            Self::Unread => {
                Diagnostic::warning("SPX-LINT014", "a computed value is never read", span)
            }
            Self::Arm => Diagnostic::warning("SPX-LINT015", "a match arm never matches", span),
            Self::Condition => {
                Diagnostic::warning("SPX-LINT016", "a condition has one possible value", span)
            }
            Self::Contract => Diagnostic::warning("SPX-LINT017", "a contract says nothing", span),
            Self::Endless => {
                Diagnostic::warning("SPX-LINT018", "a loop or recursion never ends", span)
            }
            Self::Effect => {
                Diagnostic::warning("SPX-LINT019", "a declared effect is not needed", span)
            }
            Self::Argument => {
                Diagnostic::warning("SPX-LINT020", "a contract refuses an argument", span)
            }
            Self::Repeat => Diagnostic::warning("SPX-LINT021", "code is lost or repeated", span),
            Self::Name => {
                Diagnostic::warning("SPX-LINT023", "a new name looks like a constant", span)
            }
            Self::Kept => Diagnostic::warning(
                "SPX-LINT022",
                "a text is copied where it is given away",
                span,
            ),
            Self::Fallback => {
                Diagnostic::warning("SPX-LINT024", "missing data becomes an empty `Ok`", span)
            }
            Self::Read => {
                Diagnostic::warning("SPX-LINT002", "an underscore-prefixed local is read", span)
                    .with_help("if the value is intentional, rename the binding and its uses")
            }
        }
    }
}

fn scalar_literal(kind: &ExprKind) -> bool {
    use ExprKind as E;
    matches!(
        kind,
        E::Int(_)
            | E::Int32(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::Char(_)
            | E::Bool(_)
            | E::Float32(_)
            | E::Float64(_)
    )
}

// A spelling must be unique within the body and have no potential reads.
// An unsupported binding or expression form suppresses this rule for the
// whole function, including projected accesses, closures and pattern scopes.
fn unused(body: &Expr, findings: &mut Findings) {
    use ExprKind as E;
    let mut candidates = BTreeMap::new();
    let mut declared = BTreeSet::new();
    let mut referenced = BTreeSet::new();
    let mut supported = true;
    body.visit_all_nodes(&mut |expr| match &expr.kind {
        E::Var(name) | E::Call { name, .. } => {
            referenced.insert(name.clone());
        }
        E::Block { statements, .. } => {
            for statement in statements {
                match statement {
                    Statement::Let {
                        syntax,
                        mutable,
                        name,
                        name_span,
                        value,
                        ..
                    } => {
                        if !declared.insert(name.clone()) {
                            referenced.insert(name.clone());
                        }
                        if matches!(syntax, LetSyntax::Authored)
                            && !mutable
                            && !name.starts_with('_')
                            && scalar_literal(&value.kind)
                        {
                            candidates.insert(name.clone(), *name_span);
                        }
                    }
                    Statement::Assign { name, .. } => {
                        referenced.insert(name.clone());
                    }
                    Statement::While { .. } => {}
                    _ => supported = false,
                }
            }
        }
        E::Unary { .. } | E::Binary { .. } | E::If { .. } => {}
        kind if scalar_literal(kind) => {}
        _ => supported = false,
    });
    if supported {
        for (name, span) in candidates {
            if !referenced.contains(&name) {
                findings.insert((location(span), Rule::Unused), (Rule::Unused, span));
            }
        }
    }
}

// Explicitly exclude calls, indexed access, control flow and any arithmetic
// whose checked result we cannot establish. A false negative is preferable
// to suggesting the removal of an expression that could fail.
fn inert(expr: &Expr) -> bool {
    use ExprKind as E;
    match &expr.kind {
        E::Var(_) => true,
        kind if scalar_literal(kind) => true,
        E::Binary { op, left, right } => {
            let (E::Int(a), E::Int(b)) = (&left.kind, &right.kind) else {
                return false;
            };
            match op {
                BinaryOp::Add => a.checked_add(*b).is_some(),
                BinaryOp::Sub => a.checked_sub(*b).is_some(),
                BinaryOp::Mul => a.checked_mul(*b).is_some(),
                BinaryOp::Div => a.checked_div(*b).is_some(),
                BinaryOp::Rem => a.checked_rem(*b).is_some(),
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge => true,
                BinaryOp::And | BinaryOp::Or => false,
            }
        }
        _ => false,
    }
}

type Location = (usize, usize);
type Findings = BTreeMap<(Location, Rule), (Rule, Span)>;

fn location(span: Span) -> Location {
    (span.start, span.end)
}

/// The findings of a standalone file.
fn collect(program: &Program, resolved: &hir::ResolvedProgram, source: &str) -> Findings {
    let flows = flow::alone(resolved.into());
    let advice = advice_alone(program, resolved, source);
    findings(program, &resolved.into(), &flows, &advice)
}

/// A finding whose text depends on the place it was found in.
struct Advice {
    rule: Rule,
    span: Span,
    /// What the review names: a word from the source or the kind of finding.
    subject: String,
    message: String,
    help: String,
}

type Advices = BTreeMap<(Location, Rule), Advice>;

impl Advice {
    fn warning(&self) -> Diagnostic {
        let code = self.rule.warning(self.span).code;
        Diagnostic::warning(code, self.message.clone(), self.span).with_help(self.help.clone())
    }
}

/// Each authored function that is not generic, beside its checked form.
fn checked_functions<'a>(
    program: &'a Program,
    checked: &CheckedModule<'a>,
) -> Vec<(&'a semaprax::ast::Function, &'a hir::ResolvedFunction)> {
    let by_id: BTreeMap<_, _> = checked
        .functions
        .iter()
        .map(|f| (f.id.as_str(), *f))
        .collect();
    let functions = program.functions.iter();
    functions
        .filter_map(|f| Some((f, *by_id.get(f.stable_id.as_str())?)))
        .collect()
}

/// `before` counts the lines in front of the source in a joined program.
fn advise(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &unread::Functions<'_>,
    source: &str,
    required: Option<&[String]>,
    before: usize,
) -> Advices {
    let mut found = Vec::new();
    unread::collect(program, checked, functions, &mut found);
    arms::collect(program, checked, &mut found);
    conditions::collect(program, checked, &mut found);
    contracts::collect(program, checked, &mut found);
    endless::collect(program, checked, functions, &mut found);
    effects::collect(program, checked, functions, source, required, &mut found);
    arguments::collect(program, checked, functions, &mut found);
    repeats::collect(program, checked, functions, &mut found);
    names::collect(program, functions, &mut found);
    fallbacks::collect(program, checked, before, &mut found);
    let keyed = found.into_iter();
    keyed
        .map(|advice| ((location(advice.span), advice.rule), advice))
        .collect()
}

/// The advice on a standalone file. Below a manifest the Project may fix its
/// permits, so only the Project judges them.
fn advice_alone(program: &Program, resolved: &hir::ResolvedProgram, source: &str) -> Advices {
    let modules = [CheckedModule::from(resolved)];
    let functions = unread::Functions::new(&modules);
    let alone = project::manifest_of(Path::new(&program.path)).is_none();
    let nothing: &[String] = &[];
    let required = alone.then_some(nothing);
    advise(program, &modules[0], &functions, source, required, 0)
}

fn findings(
    program: &Program,
    checked: &CheckedModule<'_>,
    flows: &flow::Flows,
    advice: &Advices,
) -> Findings {
    let mut findings = Findings::new();
    let mut names = BTreeSet::new();
    let mut references = BTreeSet::new();
    for function in &program.functions {
        unused(&function.body, &mut findings);
        function.body.visit_all_nodes(&mut |expr| match &expr.kind {
            ExprKind::Var(name) if name.starts_with('_') => {
                references.insert(location(expr.span));
            }
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    if let Some(value) = expression_statement::value(statement) {
                        if inert(value) {
                            findings.insert(
                                (location(value.span), Rule::Discard),
                                (Rule::Discard, value.span),
                            );
                        }
                    } else if let Statement::Let {
                        syntax: LetSyntax::Authored,
                        name,
                        name_span,
                        ..
                    } = statement
                    {
                        if name.starts_with('_')
                            && name != "_"
                            && !expression_statement::is_generated_name(name)
                        {
                            names.insert(location(*name_span));
                        }
                    }
                }
            }
            _ => {}
        });
    }

    // Only source-authored let sites and direct reads participate. Never infer
    // use by matching names. Generated loop locals and store targets are excluded.
    let mut first: BTreeMap<Location, Span> = BTreeMap::new();
    if !names.is_empty() && !references.is_empty() {
        let instances = checked.instances.iter().map(|instance| &instance.function);
        for function in checked.functions.iter().copied().chain(instances) {
            let mut bindings = BTreeMap::new();
            hir::function_value::walk(function, |expr| {
                if let ResolvedExprKind::Block { statements, .. } = &expr.kind {
                    for stmt in statements {
                        if let ResolvedStatement::Let { binding, .. } = stmt {
                            let key = location(binding.span);
                            if names.contains(&key) {
                                bindings.insert(&binding.id, key);
                            }
                        }
                    }
                }
                if let ResolvedExprKind::Place(place) = &expr.kind {
                    if let Some(key) = bindings.get(&place.root) {
                        if references.contains(&location(expr.span)) {
                            let best = first.entry(*key).or_insert(expr.span);
                            if location(expr.span) < location(*best) {
                                *best = expr.span;
                            }
                        }
                    }
                }
            });
        }
    }
    for span in first.into_values() {
        findings.insert((location(span), Rule::Read), (Rule::Read, span));
    }
    for (key, span) in vacuous::collect(program, checked) {
        findings.insert((key, Rule::Vacuous), (Rule::Vacuous, span));
    }
    for (key, value) in advice {
        findings.insert(*key, (value.rule, value.span));
    }
    // Every review consumer binds a finding to its authored function.
    let accepted = flow::accepted(program);
    for (&(key, code), flow) in &flows.found {
        if accepted.contains_key(&key) {
            continue;
        }
        if program
            .functions
            .iter()
            .any(|f| f.body.span.start <= key.0 && key.1 <= f.body.span.end)
        {
            let rule = if code == flow::INPUT.code {
                Rule::Input
            } else {
                Rule::Environment
            };
            findings.insert((key, rule), (rule, flow.span));
        }
    }
    for (key, copy) in copies::collect(program) {
        findings.insert((key, Rule::Copy), (Rule::Copy, copy.span));
    }
    for (key, kept) in copies::kept(program) {
        findings.insert((key, Rule::Kept), (Rule::Kept, kept.span));
    }
    findings
}
