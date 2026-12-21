//! Local, bounded projection of authenticated HIR for graph review.
#![forbid(unsafe_code)]
use semaprax::hir::{
    self, IdentityOrigin, ResolvedExpr, ResolvedExprKind as E, ResolvedProgram, ResolvedStatement,
    ResolvedType as T,
};
use serde_json::{json, Value};
use std::path::Path;
mod linked_shapes;

fn ty(t: &T) -> Option<&'static str> {
    match t {
        T::I64 | T::I32 | T::U8 | T::Usize | T::Bool | T::Char => Some("scalar"),
        T::Function { parameters, result }
            if parameters.iter().all(|p| ty(p) == Some("scalar"))
                && ty(result) == Some("scalar") =>
        {
            Some("function")
        }
        _ => None,
    }
}
fn expr(
    e: &ResolvedExpr,
    depth: usize,
    budget: &mut usize,
    shapes: Option<&linked_shapes::Shapes>,
) -> Value {
    let id = e.id.as_str();
    let unsupported = || json!({"id":id,"kind":"unsupported"});
    if depth >= 128 || *budget == 0 || shape(&e.ty, shapes).is_none() {
        return unsupported();
    }
    *budget -= 1;
    let child = |e: &ResolvedExpr, budget: &mut usize| expr(e, depth + 1, budget, shapes);
    match &e.kind {
        E::Int(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Int32(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Uint8(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Usize(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Char(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Bool(v) => json!({"id":id,"kind":"literal","value":v}),
        E::Place(p) if p.projections.is_empty() && shapes.is_none() => {
            json!({"id":id,"kind":"place","root":p.root.as_str()})
        }
        E::FunctionReference { target } => {
            json!({"id":id,"kind":"function","target":target.as_str()})
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            json!({"id":id,"kind":"if","condition":child(condition,budget),"then":child(then_branch,budget),"else":child(else_branch,budget)})
        }
        E::Block { statements, tail }
            if statements.len() < *budget
                && statements
                    .iter()
                    .all(|s| matches!(s, ResolvedStatement::Let { mutable: false, .. })) =>
        {
            let statements: Vec<_> = statements
                .iter()
                .map(|s| match s {
                    ResolvedStatement::Let { binding, value, .. } => {
                        json!({"binding":binding.id.as_str(),"value":child(value,budget)})
                    }
                    _ => unreachable!(),
                })
                .collect();
            json!({"id":id,"kind":"block","statements":statements,"tail":child(tail,budget)})
        }
        E::Call {
            callee,
            type_arguments,
            instance,
            args,
        } if type_arguments.is_empty() && instance.is_none() && args.len() < *budget => {
            json!({"id":id,"kind":"call","callee":callee.as_str(),"args":args.iter().map(|a| child(a,budget)).collect::<Vec<_>>()})
        }
        E::Invoke { callable, args } if args.len() < *budget => {
            json!({"id":id,"kind":"invoke","callable":child(callable,budget),"args":args.iter().map(|a| child(a,budget)).collect::<Vec<_>>()})
        }
        E::Binary { op, left, right } => {
            json!({"id":id,"kind":"binary","op":op.text(),"lazy":matches!(op, semaprax::ast::BinaryOp::And | semaprax::ast::BinaryOp::Or),"left":child(left,budget),"right":child(right,budget)})
        }
        E::Unary { op, value } => {
            json!({"id":id,"kind":"unary","op":match op { semaprax::ast::UnaryOp::Neg => "-", semaprax::ast::UnaryOp::Not => "!" },"value":child(value,budget)})
        }
        _ => shapes
            .and_then(|s| s.expr(e, depth, budget))
            .unwrap_or_else(unsupported),
    }
}
fn shape<'a>(t: &'a T, shapes: Option<&'a linked_shapes::Shapes>) -> Option<&'a str> {
    shapes.and_then(|s| s.shape(t)).or_else(|| ty(t))
}
fn project(program: &ResolvedProgram, graph: Value, structured: bool) -> Result<Value, String> {
    hir::validate(program).map_err(|e| format!("{e:?}"))?;
    let shapes = if structured {
        Some(linked_shapes::Shapes::new(program)?)
    } else {
        None
    };
    let mut remaining = 50_000;
    let explicit: std::collections::BTreeSet<_> = program
        .declarations
        .declarations()
        .filter(|d| d.identity_origin == IdentityOrigin::Explicit)
        .map(|d| d.id.as_str())
        .collect();
    let functions: Vec<_> = program
        .functions
        .iter()
        .filter_map(|f| {
            if !f.requires.is_empty()
                || !f.ensures.is_empty()
                || !f.effects.is_empty()
                || f.yields.is_some()
                || !explicit.contains(f.id.as_str())
            {
                return None;
            }
            let result = shape(&f.return_type, shapes.as_ref())?;
            let param_types = f
                .params
                .iter()
                .map(|p| shape(&p.ty, shapes.as_ref()))
                .collect::<Option<Vec<_>>>()?;
            let params = f.params.iter().map(|p| p.id.as_str()).collect::<Vec<_>>();
            Some(json!({
                "id": f.id.as_str(), "params": params, "param_types": param_types,
                "result": result, "body": expr(&f.body, 0, &mut remaining, shapes.as_ref())
            }))
        })
        .collect();
    if remaining == 0 || functions.len() > 4096 {
        return Err("linked HIR projection limit".into());
    }
    Ok(match shapes {
        Some(shapes) => {
            json!({"schema":"semaprax.linked-hir.v2","project":graph,"types":shapes.types,"functions":functions})
        }
        None => json!({"schema":"semaprax.linked-hir.v1","project":graph,"functions":functions}),
    })
}
fn run() -> Result<Value, String> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().ok_or("expected one absolute input path")?;
    let structured = first == "--structured";
    let path = if structured {
        args.next().ok_or("expected one absolute input path")?
    } else {
        first
    };
    if args.next().is_some() || !Path::new(&path).is_absolute() {
        return Err("expected one absolute input path".into());
    }
    let path = Path::new(&path);
    if path.file_name().is_some_and(|n| n == "semaprax.toml") {
        semaprax::project::with_authenticated_project(path, |snapshot| {
            Ok(serde_json::from_str(snapshot.semantic_graph())
                .map_err(|_| "invalid project graph".to_string())
                .and_then(|graph| project(snapshot.entry_program(), graph, structured)))
        })
        .map_err(|e| format!("{e:?}"))?
    } else {
        let ast = semaprax::compile_file(path).map_err(|e| format!("{e:?}"))?;
        let program = hir::resolve(&ast).map_err(|e| format!("{e:?}"))?;
        project(&program, Value::Null, structured)
    }
}
fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
