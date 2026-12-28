//! Test-only bridge from checked scalar fixtures to RangeReplay.
//! Render only enum tags, booleans and numbers, never source text or HIR names.
pub use semaprax::{ast, hir, parse};

mod range_walk;
#[path = "../../../src/wasm/ranges.rs"]
mod ranges;

use ast::BinaryOp as Op;
use hir::{ResolvedExpr as Expr, ResolvedExprKind as E, ResolvedStatement as S, ResolvedType as T};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::fs;

type Ids<'a> = HashMap<&'a str, usize>;

fn local(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        E::Place(p) if p.projections.is_empty() => Some(p.root.as_str()),
        _ => None,
    }
}

fn operation(op: Op) -> &'static str {
    match op {
        Op::Add => ".add",
        Op::Sub => ".sub",
        Op::Mul => ".mul",
        Op::Div => ".div",
        Op::Rem => ".rem",
        _ => panic!("unsupported integer operator {op:?}"),
    }
}

fn query(expr: &Expr, ids: &Ids<'_>) -> String {
    let q = match &expr.kind {
        E::Int(v) => format!("(.literal ({v}))"),
        E::Usize(v) => format!("(.literal ({v}))"),
        E::Place(_) => format!("(.binding {})", ids[local(expr).unwrap()]),
        E::Binary { op, left, right } => format!(
            "(.binary {} {} {})",
            operation(*op),
            query(left, ids),
            query(right, ids)
        ),
        // The inventory walk still visits all children of these opaque leaves.
        E::If { .. } | E::Block { .. } | E::Unary { .. } => ".unknown".into(),
        _ => panic!("unsupported query"),
    };
    format!("(.expr {q})")
}

struct Step<'a> {
    id: &'a str,
    counter: &'a str,
    limit: &'a Expr,
    copies: Vec<&'a str>,
}

// Only a prefix of plain reads may separate the guard from its increment.
fn step<'a>(condition: &'a Expr, body: &'a Expr) -> Option<Step<'a>> {
    let E::Binary {
        op: Op::Lt,
        left,
        right: limit,
    } = &condition.kind
    else {
        return None;
    };
    let counter = local(left)?;
    if !matches!(limit.kind, E::Int(_) | E::Usize(_)) && local(limit).is_none() {
        return None;
    }
    let E::Block { statements, .. } = &body.kind else {
        return None;
    };
    let mut copies = Vec::new();
    for statement in statements {
        if let S::Let { binding, value, .. } = statement {
            if local(value)? == counter {
                copies.push(binding.id.as_str());
            }
            continue;
        }
        let S::Assign { binding, value, .. } = statement else {
            return None;
        };
        let E::Binary {
            op: Op::Add,
            left,
            right,
        } = &value.kind
        else {
            return None;
        };
        return (binding.id.as_str() == counter
            && local(left)? == counter
            && matches!(right.kind, E::Int(1) | E::Usize(1)))
        .then_some(Step {
            id: value.id.as_str(),
            counter,
            limit,
            copies,
        });
    }
    None
}

fn capture(function: &hir::ResolvedFunction, expressions: &[&Expr]) -> String {
    let ty = &function.body.ty;
    let span = match ty {
        T::I64 => "signed",
        T::Usize => "unsigned",
        _ => panic!("expected integer result"),
    };
    let mut ids = Ids::new();
    let mut defs = Vec::new();
    let mut writes: HashMap<&str, Vec<&Expr>> = HashMap::new();
    let mut steps = Vec::new();
    for expr in expressions {
        // A discarded while body can end in an i64 zero even when all
        // arithmetic and bindings are usize. Only queries share a span.
        if let E::Binary { left, right, .. } = &expr.kind {
            if expr.ty != T::Bool {
                assert_eq!(&expr.ty, ty);
                assert_eq!(&left.ty, ty);
                assert_eq!(&right.ty, ty);
            }
        }
        let E::Block { statements, .. } = &expr.kind else {
            continue;
        };
        for statement in statements {
            match statement {
                S::Let { binding, value, .. } => {
                    assert_eq!(&binding.ty, ty);
                    let id = binding.id.as_str();
                    assert!(ids.insert(id, defs.len()).is_none());
                    defs.push((id, value));
                }
                S::Assign { binding, value, .. } => {
                    writes.entry(binding.id.as_str()).or_default().push(value);
                }
                S::While {
                    condition, body, ..
                }
                | S::LexicalWhile {
                    condition, body, ..
                } => steps.extend(step(condition, body)),
                S::CopyDiscard { .. } => {}
                _ => panic!("unhandled statement"),
            }
        }
    }

    let mut guards = HashSet::new();
    let mut special = HashMap::new();
    for s in steps {
        assert!(guards.insert(s.id));
        if writes[s.counter].len() == 1 {
            let init = defs[ids[s.counter]].1;
            special.insert(
                s.counter,
                format!(".counter {} {}", query(init, &ids), query(s.limit, &ids)),
            );
            for copy in s.copies {
                if !writes.contains_key(copy) {
                    special.insert(copy, format!(".copy {}", ids[s.counter]));
                }
            }
        }
    }
    let mut output = String::from("private def defs : Inventory\n");
    for (i, (id, value)) in defs.iter().enumerate() {
        let term = special.remove(id).unwrap_or_else(|| {
            let updates = writes
                .get(id)
                .into_iter()
                .flatten()
                .map(|v| query(v, &ids))
                .collect::<Vec<_>>()
                .join(", ");
            format!("writes {} [{updates}]", query(value, &ids))
        });
        writeln!(output, "  | {i} => some ({term})").unwrap();
    }
    assert!(special.is_empty());
    output.push_str("  | _ => none\nprivate def rows : List Decision := [\n");

    let mut raw = ranges::cannot_fail(function);
    let mut rows = Vec::new();
    for expr in expressions {
        if let E::Binary { op, left, right } = &expr.kind {
            if expr.ty == T::Bool {
                continue;
            }
            let guarded = guards.remove(expr.id.as_str());
            let elided = raw.remove(&expr.id);
            assert!(ranges::opcode(*op, ty).is_some());
            rows.push(format!(
                "  ⟨{guarded}, {}, {}, {}, {elided}⟩",
                operation(*op),
                query(left, &ids),
                query(right, &ids)
            ));
        }
    }
    assert!(!rows.is_empty() && guards.is_empty() && raw.is_empty());
    writeln!(
        output,
        "{}\n]\n#guard verify 256 {span} defs rows",
        rows.join(",\n")
    )
    .unwrap();
    output
}

#[test]
fn export_decisions() {
    let dir = std::env::var_os("RANGE_CASES").unwrap();
    let mut rejected = false;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("spx") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let checked = semaprax::check(&source, &path).unwrap();
        let program = hir::resolve(&checked).unwrap();
        let f = program
            .functions
            .iter()
            .find(|f| f.name == "probe")
            .unwrap();
        let result = range_walk::walk(f);
        if path.file_stem().unwrap() == "unsupported" {
            assert!(result.unwrap_err().starts_with("unsupported expression:"));
            rejected = true;
        } else {
            fs::write(path.with_extension("txt"), capture(f, &result.unwrap())).unwrap();
        }
    }
    assert!(rejected);
}
