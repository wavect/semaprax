//! Why the reference interpreter refuses a checked entry, with one shortest
//! call path to each refused expression. See `docs/INTERPRETER-V1.md`.
//!
//! The decision is the one of the ordinary route: the same entry policy and the
//! same [`scan_closure`]. Only after it refuses does [`collect`] put the same
//! question to every reachable expression. Nothing is evaluated here.
use super::*;
use crate::ast::Span;
use crate::project::ProjectProgram;
use serde_json::{json, Value as Json};

pub const SCHEMA: &str = "semaprax.interpreter-admission.v1";

/// The most steps of one path in a report. A longer path keeps both ends.
const MAX_PATH_STEPS: usize = 32;

#[derive(Clone, Debug)]
pub struct Explanation {
    pub admitted: bool,
    /// Blockers that the byte limit left out.
    pub omitted: usize,
    /// One `semaprax.interpreter-admission.v1` JSON object.
    pub report: String,
    /// The same facts for a person.
    pub text: String,
}

/// A reached function. `caller` is the position of the function before it on a
/// shortest path, with the expression there that reaches this one.
struct Node {
    id: String,
    /// The execution identity of a generic instance.
    instance: Option<String>,
    name: String,
    span: Span,
    caller: Option<(usize, Span)>,
}

struct Blocker {
    node: usize,
    /// `None` where the signature of the entry itself is refused.
    expression: Option<String>,
    span: Span,
    refusal: Diagnostic,
}

struct Analysis {
    entry: String,
    /// The source profile that admits the entry.
    profile: Option<&'static str>,
    primary: Option<Diagnostic>,
    nodes: Vec<Node>,
    /// The primary blocker first, then by path length.
    blockers: Vec<Blocker>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Route {
    /// `interpret <file>`.
    Interpret,
    /// `run <project>` of a Project that is joined into one program.
    Run,
}

/// Explain the decision of `interpret` about one function of a file.
///
/// `expected` is the [`graph::revision`] that the caller asks about. Another
/// source is refused with `SPX-F106`. A refused entry is an [`Explanation`]; an
/// error means that there is none.
pub fn explain(
    path: &Path,
    function: &str,
    expected: Option<&str>,
    options: &InterpreterOptions,
) -> Result<Explanation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    let held = HeldSource::read(path, SourceProfile::Legacy, EntryMode::Explicit)?;
    let source = held.snapshot.source();
    let (revision, analysis) = source_entry::on_evaluation_thread(|| {
        let program = parse(source, path).map_err(|error| vec![error])?;
        let diagnostics = verify::verify(&program);
        if diagnostics.iter().any(|item| item.severity.is_error()) {
            return Err(diagnostics);
        }
        let revision = graph::revision(&program);
        require_revision(&revision, expected)?;
        Ok((revision, analyze(&program, function, Route::Interpret)?))
    })?;
    let subject = Subject {
        path: path.display().to_string(),
        revision: &revision,
        route: Route::Interpret,
        linked: None,
    };
    let explanation = subject.render(&analysis, options.max_bytes)?;
    patch::validate_source_unchanged(&held.canonical_path, &held.snapshot)?;
    Ok(explanation)
}

/// Explain the decision of `run` about one function of a joined Project.
/// Positions name the source file of each module and count in it.
pub fn explain_project(
    manifest: &Path,
    function: &str,
    expected: Option<&str>,
    options: &InterpreterOptions,
) -> Result<Explanation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    ProjectProgram::with_loaded(manifest, |linked| {
        require_revision(linked.revision(), expected)?;
        // The run route excludes modules reachable only through tests.
        let program = linked.program();
        let analysis =
            source_entry::on_evaluation_thread(|| analyze(program, function, Route::Run))
                .map_err(|errors| linked.locate(errors))?;
        let subject = Subject {
            path: program.path.clone(),
            revision: linked.revision(),
            route: Route::Run,
            linked: Some(&linked),
        };
        subject.render(&analysis, options.max_bytes)
    })
}

fn require_revision(current: &str, expected: Option<&str>) -> Result<(), Vec<Diagnostic>> {
    match expected {
        Some(expected) if expected != current => Err(vec![consistency_error(format!(
            "admission explanation is for revision `{current}`, not `{expected}`"
        ))]),
        _ => Ok(()),
    }
}

fn analyze(program: &Program, token: &str, route: Route) -> Result<Analysis, Vec<Diagnostic>> {
    let function = select_function(program, token)?;
    let automatic_main = source_entry::admit_automatic(function, route == Route::Run);
    let owned_text = route == Route::Interpret;
    let signature = admission_with_entry_policy(function, automatic_main, owned_text)
        .map(|reason| selection_error(reason, format!("function `{}`", function.name)));

    let desugared = hir::closure::desugar_owning_closures(program);
    let resolved = hir::resolve(desugared.as_ref().unwrap_or(program))?;
    let entry = resolved
        .functions
        .iter()
        .find(|candidate| candidate.id.as_str() == function.stable_id);
    let scope = |profile, include_entry| {
        let mut admitted = admitted_resolved_functions_with_profile(&resolved, profile);
        if let Some(entry) = entry {
            source_entry::include_entry(&mut admitted, entry, include_entry);
        }
        source_entry::include_automatic_callees(&mut admitted, &resolved, profile);
        admitted
    };
    let decide = |profile| -> Result<(), Vec<Diagnostic>> {
        if let Some(refusal) = &signature {
            return Err(vec![refusal.clone()]);
        }
        let entry = entry.ok_or_else(|| {
            vec![selection_error(
                REASON_UNSUPPORTED_CALLEE,
                format!(
                    "admitted function `{}` is absent from resolved HIR",
                    function.stable_id
                ),
            )]
        })?;
        let admitted = scope(profile, automatic_main || owned_text);
        scan_closure(entry.id.as_str(), &admitted, &resolved).map(|_| ())
    };
    // `run` falls back to the internal String profile and then reports the
    // refusal of the canonical one. `interpret` has no fallback.
    let (profile, primary) = match decide(SourceProfile::Legacy) {
        Ok(()) => (Some("canonical"), None),
        Err(_) if route == Route::Run && decide(SourceProfile::InternalStrings).is_ok() => {
            (Some("internal_strings"), None)
        }
        Err(errors) => (None, errors.into_iter().next()),
    };

    let mut nodes = vec![Node {
        id: function.stable_id.clone(),
        instance: None,
        name: function.name.clone(),
        span: entry.map_or(function.name_span, |entry| entry.span),
        caller: None,
    }];
    let mut blockers = Vec::new();
    if let Some(primary) = &primary {
        blockers.extend(signature.map(|refusal| Blocker {
            node: 0,
            expression: None,
            span: function.name_span,
            refusal,
        }));
        if let Some(entry) = entry {
            let admitted = scope(SourceProfile::Legacy, true);
            collect(entry, &admitted, &resolved, &mut nodes, &mut blockers);
        }
        let first = blockers.iter().position(|blocker| {
            blocker.refusal.code == primary.code && blocker.refusal.message == primary.message
        });
        if let Some(first) = first {
            blockers[..=first].rotate_right(1);
        }
    }
    Ok(Analysis {
        entry: function.stable_id.clone(),
        profile,
        primary,
        nodes,
        blockers,
    })
}

/// Breadth first, so that the first path to a function is a shortest one. The
/// callees of one function are taken in the order of their identities.
fn collect<'a>(
    entry: &'a ResolvedFunction,
    admitted: &BTreeMap<&'a str, &'a ResolvedFunction>,
    program: &'a hir::ResolvedProgram,
    nodes: &mut Vec<Node>,
    blockers: &mut Vec<Blocker>,
) {
    let templates = program
        .function_instances
        .iter()
        .map(|instance| (instance.id.as_str(), instance.template.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut functions = vec![entry];
    let mut seen = BTreeSet::from([entry.id.as_str()]);
    let mut node = 0;
    while let Some(function) = functions.get(node).copied() {
        let mut visit = Visit {
            node,
            program,
            admitted,
            calls: BTreeMap::new(),
            blockers: &mut *blockers,
        };
        let roots = resolved_function_value_types(function);
        // The order of `scan_closure`.
        let clauses = function.requires.iter().chain(&function.ensures);
        for expression in clauses.chain(std::iter::once(&function.body)) {
            visit.expression(expression, function, &roots);
        }
        for (id, span) in visit.calls {
            let Some(callee) = admitted.get(id).copied().filter(|_| seen.insert(id)) else {
                continue;
            };
            let template = templates.get(id);
            nodes.push(Node {
                id: template.map_or(callee.id.as_str(), |id| *id).to_owned(),
                instance: template.map(|_| id.to_owned()),
                name: callee.name.clone(),
                span: callee.span,
                caller: Some((node, span)),
            });
            functions.push(callee);
        }
        node += 1;
    }
}

struct Visit<'a, 'b> {
    node: usize,
    program: &'a hir::ResolvedProgram,
    admitted: &'b BTreeMap<&'a str, &'a ResolvedFunction>,
    /// Each admitted callee with the first expression that reaches it.
    calls: BTreeMap<&'a str, Span>,
    blockers: &'b mut Vec<Blocker>,
}

impl Visit<'_, '_> {
    fn refuse(&mut self, expression: &ResolvedExpr, errors: Vec<Diagnostic>) {
        let node = self.node;
        self.blockers
            .extend(errors.into_iter().map(|refusal| Blocker {
                node,
                expression: Some(expression.id.to_string()),
                span: expression.span,
                refusal,
            }));
    }

    /// `scan` of [`scan_closure`], going on after a refusal.
    fn expression(
        &mut self,
        expression: &ResolvedExpr,
        function: &ResolvedFunction,
        roots: &BTreeMap<ValueId, ResolvedType>,
    ) {
        if let Err(errors) =
            admit_expression(expression, function, self.program, self.admitted, roots)
        {
            self.refuse(expression, errors);
        }
        if matches!(expression.kind, ResolvedExprKind::Closure { .. }) {
            match hir::closure::closure_function(self.program, expression) {
                Ok(body) => {
                    let roots = resolved_function_value_types(&body);
                    self.expression(&body.body, &body, &roots);
                }
                Err(error) => self.refuse(expression, vec![error]),
            }
        }
        for child in child_expressions(expression) {
            self.expression(child, function, roots);
        }
        let mut reached = Vec::new();
        if let Err(errors) = function_values::scan_targets(
            expression,
            self.program,
            self.admitted,
            &mut BTreeSet::new(),
            &mut reached,
        ) {
            self.refuse(expression, errors);
            // The scan stops at a refused target; the others can still run.
            if let ResolvedExprKind::Invoke { callable, .. } = &expression.kind {
                let targets = hir::function_value::compatible_targets(self.program, &callable.ty);
                reached.extend(targets.into_iter().map(|target| target.id.as_str()));
            }
        }
        if let ResolvedExprKind::Call {
            callee, instance, ..
        } = &expression.kind
        {
            let execution = instance
                .as_ref()
                .map_or_else(|| callee.as_str(), hir::FunctionInstanceId::as_str);
            reached.extend(self.admitted.get_key_value(execution).map(|(id, _)| *id));
        }
        for id in reached {
            self.calls.entry(id).or_insert(expression.span);
        }
    }
}

/// The closed reason inside the message of [`selection_error`].
fn reason(refusal: &Diagnostic) -> Option<&str> {
    refusal
        .message
        .strip_prefix("interpreter admission failed (")?
        .split_once(')')
        .map(|(reason, _)| reason)
}

struct Subject<'a> {
    path: String,
    revision: &'a str,
    route: Route,
    linked: Option<&'a ProjectProgram>,
}

impl Subject<'_> {
    fn authored(&self, text: &str) -> String {
        self.linked
            .map_or_else(|| text.to_owned(), |linked| linked.authored(text))
    }

    /// Null for an expression that the compiler added.
    fn place(&self, span: Span) -> Json {
        if span.line == 0 {
            return Json::Null;
        }
        let (file, span) = self
            .linked
            .and_then(|linked| linked.place_span(span))
            .unwrap_or_else(|| (self.path.clone(), span));
        json!({
            "file": file,
            "line": span.line,
            "column": span.column,
            "start": span.start,
            "end": span.end,
        })
    }

    fn row(&self, analysis: &Analysis, blocker: &Blocker, primary: bool, window: usize) -> Json {
        let mut path = vec![blocker.node];
        while let Some((caller, _)) = analysis.nodes[path[path.len() - 1]].caller {
            path.push(caller);
        }
        path.reverse();
        let length = path.len();
        let cut = length.saturating_sub(window);
        let head = window.div_ceil(2);
        if cut > 0 {
            path.drain(head..head + cut);
        }
        let steps = path
            .into_iter()
            .map(|at| {
                let node = &analysis.nodes[at];
                let mut step = json!({
                    "id": node.id,
                    "name": self.authored(&node.name),
                    "call": node.caller.map(|(_, span)| self.place(span)),
                });
                if let Some(instance) = &node.instance {
                    step["instance"] = json!(instance);
                }
                step
            })
            .collect::<Vec<_>>();
        let node = &analysis.nodes[blocker.node];
        json!({
            "primary": primary,
            "code": blocker.refusal.code,
            "reason": reason(&blocker.refusal),
            "message": self.authored(&blocker.refusal.message),
            "function": node.id,
            "declared": self.place(node.span),
            "expression": blocker.expression,
            "location": self.place(blocker.span),
            "path": steps,
            "path_length": length,
            "path_omitted": (cut > 0).then(|| json!({"after": head, "count": cut})),
        })
    }

    fn render(
        &self,
        analysis: &Analysis,
        max_bytes: usize,
    ) -> Result<Explanation, Vec<Diagnostic>> {
        let admitted = analysis.primary.is_none();
        let primary = analysis.primary.as_ref().map(|refusal| {
            json!({
                "code": refusal.code,
                "reason": reason(refusal),
                "message": self.authored(&refusal.message),
                "help": refusal.help.as_deref().map(|help| self.authored(help)),
            })
        });
        let total = analysis.blockers.len();
        let envelope = |rows: &[Json]| {
            json!({
                "schema": SCHEMA,
                "authority": "none",
                "revision": self.revision,
                "route": match self.route {
                    Route::Interpret => "interpret",
                    Route::Run => "run",
                },
                "entry": analysis.entry,
                "decision": if admitted { "admitted" } else { "blocked" },
                "profile": analysis.profile,
                "primary": primary,
                "blockers": rows,
                "omitted": total - rows.len(),
                "unobserved": if admitted { &[][..] } else { &["bodies_of_refused_callees"][..] },
            })
        };
        // With no row, `omitted` has its most digits. One byte is the final LF.
        let frame = envelope(&[]).to_string().len() + 1;
        let exceeded = || {
            vec![Diagnostic::io(
                "SPX-F104",
                format!("admission explanation exceeds max-bytes {max_bytes}"),
            )]
        };
        if frame > max_bytes {
            return Err(exceeded());
        }
        // A path gives up its middle before the first blocker is left out.
        let mut rows = Vec::new();
        let mut window = MAX_PATH_STEPS;
        while rows.is_empty() && total > 0 && window >= 2 {
            let mut used = frame;
            for (index, blocker) in analysis.blockers.iter().enumerate() {
                let row = self.row(analysis, blocker, index == 0, window);
                used = used.saturating_add(row.to_string().len() + 1);
                if used > max_bytes {
                    break;
                }
                rows.push(row);
            }
            window /= 2;
        }
        let value = envelope(&rows);
        let text = text(&value);
        if text.len() > max_bytes {
            return Err(exceeded());
        }
        Ok(Explanation {
            admitted,
            omitted: total - rows.len(),
            report: value.to_string(),
            text,
        })
    }
}

/// The report for a person, LF-terminated.
fn text(report: &Json) -> String {
    use crate::diagnostic::terminal_field;
    let field = |value: &Json| terminal_field(value.as_str().unwrap_or_default()).to_string();
    let place = |value: &Json| match value["file"].as_str() {
        Some(file) => format!(
            "{}:{}:{}",
            terminal_field(file),
            value["line"],
            value["column"]
        ),
        None => "compiler-added code".to_owned(),
    };
    let entry = field(&report["entry"]);
    if report["decision"] == "admitted" {
        return format!(
            "admitted: the reference interpreter takes {entry} ({} profile)\n",
            field(&report["profile"])
        );
    }
    let primary = &report["primary"];
    let mut text = format!(
        "blocked: the reference interpreter does not take {entry}\n{}: {}\n",
        field(&primary["code"]),
        field(&primary["message"])
    );
    for row in report["blockers"].as_array().into_iter().flatten() {
        let reason = if row["reason"].is_string() {
            &row["reason"]
        } else {
            &row["message"]
        };
        text.push_str(&format!(
            "\n{} in {} at {}{}\n",
            field(reason),
            field(&row["function"]),
            place(&row["location"]),
            if row["primary"] == true {
                " (reported first)"
            } else {
                ""
            }
        ));
        let omitted = &row["path_omitted"];
        for (index, step) in row["path"].as_array().into_iter().flatten().enumerate() {
            if omitted["after"] == index {
                text.push_str(&format!("  ... {} calls omitted\n", omitted["count"]));
            }
            let id = field(&step["id"]);
            if step["call"].is_null() {
                text.push_str(&format!("  {id}\n"));
            } else {
                text.push_str(&format!("  -> {id}, called at {}\n", place(&step["call"])));
            }
        }
    }
    if report["omitted"] != 0 {
        text.push_str(&format!(
            "\nomitted: {} blockers; raise --max-bytes\n",
            report["omitted"]
        ));
    }
    if primary["help"].is_string() {
        text.push_str(&format!("\nhelp: {}\n", field(&primary["help"])));
    }
    text
}
