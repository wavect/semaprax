//! Internal bridge for session.py. Only emit bytes after the Project recheck.
use semaprax::{
    diagnostic::quote_json as quote,
    hir::{ResolvedExpr, ResolvedExprKind as Kind},
    project::{
        verify_project_source_trace_against_revision, with_authenticated_project,
        PreparedProjectExecutionOptions, PreparedProjectInterpreterOptions,
        ProjectExecutionCancellation, ProjectExecutionRole as Role, ProjectSnapshot,
    },
};
use std::fmt::Write;
use std::path::Path;

type Result<T> = std::result::Result<T, &'static str>;
const BYTES: usize = 2 << 20;

// The caller compares roles in the retained HIR, never raw expression IDs
// across revisions. Index both branches, even if only one was visited.
fn index(out: &mut String, function: &str, root: &ResolvedExpr, label: String) -> Result<()> {
    let mut stack = vec![(root, label)];
    while let Some((expr, path)) = stack.pop() {
        if path.len() > 512 || function.len() > 512 || expr.id.as_str().len() > 1024 {
            return Err("index-limit");
        }
        let mut child = |e, edge: &str| stack.push((e, format!("{path}.{edge}")));
        let mut target = "";
        let kind = match &expr.kind {
            Kind::Int(_)
            | Kind::Int32(_)
            | Kind::Uint8(_)
            | Kind::Char(_)
            | Kind::Usize(_)
            | Kind::Float32(_)
            | Kind::Float64(_)
            | Kind::Bool(_) => "literal",
            Kind::Place(_) => "place",
            Kind::Binary { op, left, right } => {
                child(left, "left");
                child(right, "right");
                op.text()
            }
            Kind::Unary { value, op } => {
                child(value, "operand");
                match op {
                    semaprax::ast::UnaryOp::Not => "!",
                    semaprax::ast::UnaryOp::Neg => "negate",
                }
            }
            Kind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                child(condition, "condition");
                child(then_branch, "then");
                child(else_branch, "else");
                "if"
            }
            Kind::Block { statements, tail } => {
                for (i, s) in statements.iter().enumerate() {
                    for j in 0..s.child_count() {
                        child(s.child(j).ok_or("statement")?, &format!("statement{i}.{j}"));
                    }
                }
                child(tail, "tail");
                "block"
            }
            Kind::Call {
                callee,
                args,
                instance: None,
                ..
            } => {
                for (i, arg) in args.iter().enumerate() {
                    child(arg, &format!("arg{i}"));
                }
                target = callee.as_str();
                "call"
            }
            _ => return Err("unsupported-expression"),
        };
        writeln!(
            out,
            "[{},{},{},{},{}]",
            quote(function),
            quote(expr.id.as_str()),
            quote(&path),
            quote(kind),
            quote(target)
        )
        .map_err(|_| "index")?;
        if out.len() > BYTES || stack.len() > 16384 {
            return Err("index-limit");
        }
    }
    Ok(())
}

fn capture(
    project: &ProjectSnapshot,
    role: Role,
    options: PreparedProjectExecutionOptions,
) -> Result<String> {
    let worker = project
        .prepare_interpreter(PreparedProjectInterpreterOptions::default())
        .map_err(|_| "prepare")?;
    let token = ProjectExecutionCancellation::new();
    let first = worker.execute(role, &options, &token).map_err(|_| "run")?;
    if first.trace().truncated() || first.trace().dropped_events() != 0 {
        return Err("trace-truncated");
    }
    let raw = first.trace().envelope();
    verify_project_source_trace_against_revision(project, raw).map_err(|_| "binding")?;
    let plain = worker
        .execute_untraced(role, options.max_steps, &token)
        .map_err(|_| "untraced")?;
    let second = worker
        .execute(role, &options, &token)
        .map_err(|_| "repeat")?;
    if first != second
        || first.outcome() != plain.outcome()
        || first.steps_used() != plain.steps_used()
    {
        return Err("run-drift");
    }
    let program = match role {
        Role::Entry => project.entry_program(),
        Role::Test => project.test_program(),
    };
    let mut out = String::new();
    // Bind every source, including paths not visited on this execution.
    for source in project.sources() {
        writeln!(
            out,
            "[{},{}]",
            quote(source.path()),
            quote(source.source_digest())
        )
        .map_err(|_| "index")?;
        if out.len() > BYTES {
            return Err("index-limit");
        }
    }
    for f in &program.functions {
        for (i, c) in f.requires.iter().enumerate() {
            index(&mut out, f.id.as_str(), c, format!("requires{i}"))?;
        }
        index(&mut out, f.id.as_str(), &f.body, "body".into())?;
        for (i, c) in f.ensures.iter().enumerate() {
            index(&mut out, f.id.as_str(), c, format!("ensures{i}"))?;
        }
    }
    out.push_str(raw);
    Ok(out)
}

fn run() -> Result<String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [manifest, role, steps, events] = args.as_slice() else {
        return Err("usage");
    };
    let role = match role.as_str() {
        "entry" => Role::Entry,
        "test" => Role::Test,
        _ => return Err("role"),
    };
    let opts = PreparedProjectExecutionOptions::new(
        steps.parse().map_err(|_| "steps")?,
        1 << 20,
        events.parse().map_err(|_| "events")?,
    )
    .map_err(|_| "limits")?;
    if !Path::new(manifest).is_absolute()
        || opts.max_steps > 1_000_000
        || opts.max_trace_events > 4096
    {
        return Err("limits");
    }
    with_authenticated_project(Path::new(manifest), |project| {
        Ok(capture(project, role, opts))
    })
    .map_err(|_| "project")?
}
fn main() {
    match run() {
        Ok(result) => println!("{result}"),
        Err(code) => {
            eprintln!("{code}");
            std::process::exit(2)
        }
    }
}
