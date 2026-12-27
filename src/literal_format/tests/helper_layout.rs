//! OPT-3272. Nonpublishing layout for a candidate private format helper.
//! The sole storage invoice here covers the owned layout below, including
//! its source identities, operation slots and decoded literals. It does not
//! pay for HIR nodes, cleanup plans or validation. OPT-719 still needs those
//! precharges, independent body and call replay, grouped transfer and backend
//! qualification before ordinary helper calls could replace LiteralFormat.
use super::reference_scan;
use crate::ast::{Expr, ExprKind};
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::hir::{self, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedType};
use crate::literal_format::{scan_with, Fragment, Piece, MAX_TEMPLATE_BYTES, NAME};
use crate::test_allocation_observer::{measure, Metrics};
use std::mem::size_of;

// Never enter the textual DeclarationId namespace. The key is meaningful
// only within the source revision whose complete layout is replayed.
#[derive(Debug, Eq, PartialEq)]
struct PrivateSite(String);

#[derive(Debug, Eq, PartialEq)]
struct Layout {
    site: PrivateSite,
    steps: Vec<Step>,
}

#[derive(Debug, Eq, PartialEq)]
enum Step {
    EmptyAccumulator,
    Literal(String),
    Field {
        source_index: usize,
        expression: String,
        render: Render,
    },
    Join,
}

#[derive(Debug, Eq, PartialEq)]
enum Render {
    TakeString,
    Signed,
    WidenByte,
    Unsigned,
    ChooseBool,
}

fn render(arg: &ResolvedExpr) -> Option<Render> {
    match (&arg.ty, arg.ownership) {
        (ResolvedType::String, OwnershipMode::Own) => Some(Render::TakeString),
        (ResolvedType::I64, OwnershipMode::Value) => Some(Render::Signed),
        (ResolvedType::U8, OwnershipMode::Value) => Some(Render::WidenByte),
        (ResolvedType::Usize, OwnershipMode::Value) => Some(Render::Unsigned),
        (ResolvedType::Bool, OwnershipMode::Value) => Some(Render::ChooseBool),
        _ => None,
    }
}

// Input HIR is borrowed. Both walks use the same immutable bytes. The first
// allocates nothing, including for the private site and argument identities.
fn construct(site: &str, template: &str, args: &[ResolvedExpr]) -> Option<Layout> {
    if template.len() > MAX_TEMPLATE_BYTES {
        return None;
    }
    let mut payload = Some(site.len());
    let counts = scan_with(template, |part| {
        if let Fragment::Literal { raw, escapes, .. } = part {
            payload = payload.and_then(|n| n.checked_add(raw.len().checked_sub(escapes)?));
        }
    })
    .ok()?;
    if counts.fields != args.len() {
        return None;
    }
    let bytes = args.iter().try_fold(payload?, |n, arg| {
        render(arg)?;
        n.checked_add(arg.id.as_str().len())
    })?;
    let slots = counts.pieces.checked_mul(2)?.checked_add(1)?;
    if !reserve_active_required(bytes.checked_add(slots.checked_mul(size_of::<Step>())?)?) {
        return None;
    }

    let mut steps = Vec::with_capacity(slots);
    steps.push(Step::EmptyAccumulator);
    let mut index = 0;
    scan_with(template, |part| {
        steps.push(match part {
            Fragment::Literal { raw, escapes, .. } => {
                let mut decoded = String::with_capacity(raw.len() - escapes);
                let mut chars = raw.chars();
                while let Some(c) = chars.next() {
                    decoded.push(c);
                    if matches!(c, '{' | '}') {
                        assert_eq!(chars.next(), Some(c));
                    }
                }
                Step::Literal(decoded)
            }
            Fragment::Field => {
                let arg = &args[index];
                index += 1;
                Step::Field {
                    source_index: index,
                    expression: arg.id.as_str().to_owned(),
                    render: render(arg).unwrap(),
                }
            }
        });
        steps.push(Step::Join);
    })
    .ok()?;
    Some(Layout {
        site: PrivateSite(site.to_owned()),
        steps,
    })
}

// Independent oracle for the fixture grammar. Walk the parsed AST, encode
// paths directly and use the character scanner, never HIR IDs or scan_with.
fn source_sites(expr: &Expr, path: &str, owner: &str, expected: &mut Vec<Layout>) {
    match &expr.kind {
        ExprKind::Block { statements, tail } if statements.is_empty() => {
            source_sites(tail, &format!("{path}.tail"), owner, expected);
        }
        ExprKind::Binary { left, right, .. } => {
            source_sites(left, &format!("{path}.left"), owner, expected);
            source_sites(right, &format!("{path}.right"), owner, expected);
        }
        ExprKind::Call { name, args, .. } if name == "string_len" => {
            source_sites(&args[0], &format!("{path}.arg.0"), owner, expected);
        }
        ExprKind::Call { name, args, .. } if name == NAME => {
            let ExprKind::String(template) = &args[0].kind else {
                panic!("expected a template literal");
            };
            let identity = |p: &str| {
                format!(
                    "declaration:{}:{owner}:expression:{}:{p}",
                    owner.len(),
                    p.len()
                )
            };
            let mut steps = vec![Step::EmptyAccumulator];
            let mut i = 0;
            for piece in reference_scan(template).unwrap() {
                steps.push(match piece {
                    Piece::Literal(text) => Step::Literal(text.into_owned()),
                    Piece::Field => {
                        i += 1;
                        Step::Field {
                            source_index: i,
                            expression: identity(&format!("{path}.arg.{i}")),
                            render: match &args[i].kind {
                                ExprKind::String(_) => Render::TakeString,
                                ExprKind::Int(_) => Render::Signed,
                                ExprKind::Uint8(_) => Render::WidenByte,
                                ExprKind::Usize(_) => Render::Unsigned,
                                ExprKind::Bool(_) => Render::ChooseBool,
                                _ => panic!("unexpected source field"),
                            },
                        }
                    }
                });
                steps.push(Step::Join);
            }
            assert_eq!(i + 1, args.len());
            expected.push(Layout {
                site: PrivateSite(identity(path)),
                steps,
            });
        }
        _ => panic!("unexpected source shape at {path}"),
    }
}

fn backing(layout: &Layout) -> usize {
    let mut total = layout.site.0.len() + layout.steps.len() * size_of::<Step>();
    for step in &layout.steps {
        total += match step {
            Step::Literal(text) => text.len(),
            Step::Field { expression, .. } => expression.len(),
            _ => 0,
        };
    }
    total
}

fn observe(site: &str, template: &str, args: &[ResolvedExpr], expected: &Layout) {
    let exact = backing(expected);
    let (((), metrics), failed, used, first) = with_limit_usage_refusal(exact, || {
        measure(|| {
            let actual = construct(site, template, args).unwrap();
            assert_eq!(&actual, expected);
            drop(std::hint::black_box(actual));
        })
    });
    assert_eq!((failed, used, first), (false, exact, None));
    assert!(!metrics.invalid);
    assert_eq!(metrics.reallocations, 0);
    assert_eq!((metrics.allocated, metrics.highwater), (exact, exact));
    assert_eq!((metrics.freed, metrics.live), (exact, 0));

    let (((), denied), failed, used, first) = with_limit_usage_refusal(exact - 1, || {
        measure(|| {
            assert!(construct(site, template, args).is_none());
            assert!(!reserve_active_required(1));
        })
    });
    assert!(failed);
    assert_eq!(used, 0);
    let first = first.unwrap();
    assert_eq!((first.requested, first.remaining), (exact, exact - 1));
    assert_eq!(denied, Metrics::default());
    eprintln!("OPT3272 fields={} exact={exact} {metrics:?}", args.len());
}

// LiteralFormat itself remains inadmissible in generic templates. Use real
// scalar instances to check only private site separation at the same path.
fn instance_keys() {
    let source = r#"module layout.generic;
@id("layout.tag") fn tag<T>(value: T) -> i64 { 7 }
@id("layout.main") fn main() -> i64 { tag<i64>(1) + tag<bool>(true) }
"#;
    let program = crate::check(source, "instances.spx").unwrap();
    let hir = hir::resolve(&program).unwrap();
    assert_eq!(hir.function_instances.len(), 2);
    let mut keys = Vec::new();
    for ty in ["i64", "bool"] {
        let id = format!(
            "semaprax.function-instance.v1:10:layout.tag:1:{}:{ty}",
            ty.len()
        );
        let instance = hir
            .function_instances
            .iter()
            .find(|f| f.id.as_str() == id)
            .unwrap();
        let owner = format!("semaprax.function-execution.v1:generic:{}:{id}", id.len());
        let path = format!(
            "function-execution:{}:{owner}:expression:4:body",
            owner.len()
        );
        let layout = construct(instance.function.body.id.as_str(), "same", &[]).unwrap();
        assert_eq!(layout.site.0, path);
        keys.push(layout.site);
    }
    assert_ne!(keys[0], keys[1]);
}

fn oracle(source: &str) -> Vec<Layout> {
    let parsed = crate::parse(source, std::path::Path::new("source.spx")).unwrap();
    let [main] = parsed.functions.as_slice() else {
        panic!("one source function");
    };
    let mut expected = Vec::new();
    source_sites(&main.body, "body", &main.stable_id, &mut expected);
    expected
}

#[test]
fn private_layout_reconstructs_and_prepays_each_site() {
    instance_keys();
    for fields in [0, 5, 32] {
        let template = r"é\u{0}{{x}}".to_owned() + &"{}!".repeat(fields);
        let operands: String = [", \"owned\"", ", 4", ", 5u8", ", 6usize", ", true"]
            .into_iter()
            .cycle()
            .take(fields)
            .collect();
        let call = format!("string_len(string_format(\"{template}\"{operands}))");
        let source = format!(
            "module layout.test;\n@id(\"layout.main\") fn main() -> i64 {{ {call} + {call} }}\n"
        );
        let expected = oracle(&source);
        assert_eq!(expected.len(), 2);
        assert_ne!(expected[0].site, expected[1].site);
        let changed = oracle(&source.replacen('é', "ñ", 1));
        assert_eq!(backing(&changed[0]), backing(&expected[0]));
        assert_ne!(changed[0], expected[0]);
        assert_eq!(changed[1], expected[1]);
        if fields != 0 {
            let altered = oracle(&source.replacen("6usize", "false ", 1));
            assert_eq!(backing(&altered[0]), backing(&expected[0]));
            assert_ne!(altered[0], expected[0]);
        }

        let program = crate::check(&source, "layout.spx").unwrap();
        let hir = hir::resolve(&program).unwrap();
        let mut seen = [false; 2];
        hir::function_value::walk(&hir.functions[0], |expr| {
            let ResolvedExprKind::LiteralFormat { template, args } = &expr.kind else {
                return;
            };
            assert!(template.contains("é\0{{x}}"));
            assert_eq!(args.len(), fields);
            let id = expr.id.as_str();
            let index = expected.iter().position(|item| item.site.0 == id).unwrap();
            assert!(!std::mem::replace(&mut seen[index], true));
            observe(id, template, args, &expected[index]);
            let actual = construct(id, template, args).unwrap();
            assert_ne!(actual, expected[1 - index]);
            if index == 0 {
                assert_ne!(actual, changed[0]);
                if fields != 0 {
                    let mut forged = args.clone();
                    forged[0].ownership = OwnershipMode::Borrow;
                    assert!(construct(id, template, &forged).is_none());
                }
            }
        });
        assert_eq!(seen, [true; 2]);
    }
}

mod generated;
mod ordinary;
