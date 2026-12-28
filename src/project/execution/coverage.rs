//! Functions and branches the Project tests did not run, by file and line.

use super::{guard_error, ProjectExecution, ProjectExecutionOptions, ProjectRevision};
use crate::ast::Span;
use crate::diagnostic::{terminal_field, Diagnostic};
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedStatement};
use crate::interpreter::observation::{self, Observed};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

/// Default byte budget of the coverage report.
pub const DEFAULT_COVERAGE_BYTES: usize = 4096;

/// Source position first, so ordered rows follow the files.
type Site = (String, usize, usize, &'static str, String);

impl ProjectRevision {
    /// Run the tests exactly as [`ProjectRevision::execute_test`] does, and
    /// report what they did not reach within `max_bytes`.
    pub fn execute_test_with_coverage(
        &self,
        options: &ProjectExecutionOptions,
        max_bytes: usize,
    ) -> Result<(ProjectExecution, String), Vec<Diagnostic>> {
        let (execution, observed) = observation::observe(true, || self.execute_test(options));
        let execution = execution?;
        let report = report(self, &observed, max_bytes)?;
        Ok((execution, report))
    }
}

fn report(
    revision: &ProjectRevision,
    observed: &Observed,
    max_bytes: usize,
) -> Result<String, Vec<Diagnostic>> {
    // Every function of every declared source except the test module.
    let mut declared = HashMap::new();
    let mut rows = BTreeSet::<Site>::new();
    let mut functions = (0usize, 0usize);
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let (program, comments) = crate::parse_with_comments(source.source(), source.path())
            .map_err(|error| vec![error])?;
        if program.module == revision.manifest().test_module() {
            continue;
        }
        for entry in crate::doc::document(&program, &comments).entries {
            if !matches!(entry.kind, "function" | "method") {
                continue;
            }
            functions.1 += 1;
            if observed.functions.contains_key(&entry.id) {
                functions.0 += 1;
            } else {
                rows.insert((
                    source.path().to_owned(),
                    entry.location.line,
                    entry.location.column,
                    "never called",
                    entry.id.clone(),
                ));
            }
            declared.insert(entry.id, source.path());
        }
    }

    // Instances of one generic function share its source branches.
    let program = revision.test_program();
    let instances = program
        .function_instances
        .iter()
        .map(|instance| &instance.function);
    let mut branches = BTreeMap::<Site, bool>::new();
    for function in program.functions.iter().chain(instances) {
        let id = function.id.as_str();
        let Some(path) = declared.get(id) else {
            continue;
        };
        if !observed.functions.contains_key(id) {
            continue;
        }
        visit_branches(&function.body, |label, span, body| {
            let site = (
                (*path).to_owned(),
                span.line,
                span.column,
                label,
                id.to_owned(),
            );
            *branches.entry(site).or_default() |= observed.expressions.contains(&body.id);
        });
    }
    let total = branches.len();
    rows.extend(
        branches
            .into_iter()
            .filter(|(_, covered)| !covered)
            .map(|(site, _)| site),
    );
    let missed = rows.len() - (functions.1 - functions.0);

    let mut output = format!(
        "coverage: {} of {} functions called; {} of {total} branches run in them\n",
        functions.0,
        functions.1,
        total - missed,
    );
    let lines: Vec<String> = rows
        .iter()
        .map(|(path, line, column, label, id)| {
            format!(
                "{}:{line}:{column} {}: {label}\n",
                terminal_field(path),
                terminal_field(id)
            )
        })
        .collect();
    let omitted = |count: usize| format!("omitted: {count} more; raise --max-bytes\n");
    let complete = output.len() + lines.iter().map(String::len).sum::<usize>();
    if complete <= max_bytes {
        output.extend(lines);
        return Ok(output);
    }
    let reserve = omitted(lines.len()).len();
    let mut shown = 0;
    for line in &lines {
        if output.len() + line.len() + reserve > max_bytes {
            break;
        }
        output.push_str(line);
        shown += 1;
    }
    write!(output, "{}", omitted(lines.len() - shown)).unwrap();
    if output.len() > max_bytes {
        return Err(vec![guard_error(format!(
            "the smallest coverage report needs --max-bytes {}",
            output.len()
        ))]);
    }
    Ok(output)
}

/// Every conditionally run body below `root`, with an explicit stack.
fn visit_branches<'a>(
    root: &'a ResolvedExpr,
    mut visit: impl FnMut(&'static str, Span, &'a ResolvedExpr),
) {
    let mut pending = vec![root];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                visit("then branch not run", then_branch.span, then_branch);
                // The parser gives an omitted `else` an empty span.
                let label = if else_branch.span.start == else_branch.span.end {
                    "omitted else not run"
                } else {
                    "else branch not run"
                };
                visit(label, else_branch.span, else_branch);
            }
            ResolvedExprKind::Match { arms, .. } => {
                for arm in arms {
                    visit("match arm not run", arm.span, &arm.value);
                }
            }
            ResolvedExprKind::Closure { body, .. } => {
                visit("closure not run", body.span, body);
                pending.push(body);
            }
            ResolvedExprKind::Block { statements, .. }
            | ResolvedExprKind::VecConstructor { statements, .. } => {
                for statement in statements {
                    if let ResolvedStatement::While { body, .. }
                    | ResolvedStatement::LexicalWhile { body, .. } = statement
                    {
                        visit("loop body not run", body.span, body);
                    }
                }
            }
            _ => {}
        }
        crate::interpreter::push_trace_child_expressions(expression, &mut pending);
    }
}
