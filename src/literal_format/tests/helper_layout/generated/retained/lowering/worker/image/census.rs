//! #3419. A source-only trial before initial planning. No chosen target,
//! supplied HIR, generated declarations or donor body. Only a borrow of the
//! unique checked site survives the walk, and only inside the invocation.
use super::*;

const VISITS: usize = 4096;
const DEPTH: usize = 32;

// One paid borrowed row per visited expression. Unknown shapes refuse, in
// particular even a single format under an ordinary expression. No heap
// worklist or recursion controlled by an unrestricted source depth.
fn ordinary(expr: &Expr, remaining: &mut usize, depth: usize) -> Option<()> {
    if depth == 0 || !reserve_active_required(size_of::<(&Expr, usize)>()) {
        return None;
    }
    *remaining = remaining.checked_sub(1)?;
    let mut next = |child: &Expr| ordinary(child, remaining, depth - 1);
    match &expr.kind {
        E::Block { statements, tail } => {
            for statement in statements {
                let Statement::Let {
                    mutable: false,
                    value,
                    ..
                } = statement
                else {
                    return None;
                };
                next(value)?;
            }
            next(tail)
        }
        E::Call {
            args,
            instance: None,
            type_arguments,
            ..
        } if args.len() <= lf::MAX_FIELDS && type_arguments.is_empty() => {
            for arg in args {
                next(arg)?;
            }
            Some(())
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            next(condition)?;
            next(then_branch)?;
            next(else_branch)
        }
        E::Binary { left, right, .. } => {
            next(left)?;
            next(right)
        }
        E::Unary { value, .. } => next(value),
        E::Int(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) | E::String(_) => Some(()),
        E::Place(place) if place.projections.is_empty() => Some(()),
        _ => None,
    }
}

fn unique<'a>(ast: &'a Program, image: &'a ResolvedProgram) -> Option<(&'a Function, Source<'a>)> {
    unique_in(ast, &image.functions, &image.declarations)
}

fn unique_in<'a>(
    ast: &'a Program,
    functions: &'a [Function],
    declarations: &hir::DeclarationIndex,
) -> Option<(&'a Function, Source<'a>)> {
    active_usable_remaining()?;
    let count = functions.len();
    if !(1..=64).contains(&count)
        || count != ast.functions.len()
        || !reserve_active_required(count * size_of::<(&crate::ast::Function, &Function)>())
    {
        return None;
    }
    let mut remaining = VISITS;
    let mut found = None;
    for (f, resolved) in ast.functions.iter().zip(functions) {
        if resolved.params.len() > lf::MAX_FIELDS
            || resolved.params.len() != f.params.len()
            || resolved.id.as_str().len() > 256
            || f.stable_id != resolved.id.as_str()
            || f.name != resolved.name
            || f.span != resolved.span
            || !resolved.requires.is_empty()
            || !resolved.ensures.is_empty()
            || !resolved.effects.is_empty()
            || resolved.yields.is_some()
            || declarations.function_id(&f.name) != Some(&resolved.id)
        {
            return None;
        }
        let Some(Expr {
            kind: E::LiteralFormat { template, args },
            ..
        }) = block(&resolved.body)
        else {
            ordinary(&resolved.body, &mut remaining, DEPTH)?;
            continue;
        };
        if found.is_some() || template.len() > lf::MAX_TEMPLATE_BYTES || args.len() > lf::MAX_FIELDS
        {
            return None;
        }
        // source() searches the source inventory once and parameter roots
        // once per argument. Fund those bounded scans plus template equality,
        // decoding, direct AST/HIR operand checks and root-identity matches.
        let field = size_of::<(&crate::ast::Expr, &Expr)>()
            + resolved.params.len() * size_of::<&ResolvedParam>();
        let debit = count * size_of::<&crate::ast::Function>()
            + 2 * template.len()
            + size_of::<Source<'_>>()
            + args.len() * field;
        if !reserve_active_required(debit) {
            return None;
        }
        remaining = remaining.checked_sub(2 + args.len())?;
        found = Some((resolved, source(ast, resolved)?));
    }
    found
}

// The decision cannot export any part of the unplanned image. The observer
// runs only after a complete census, including functions after the site.
fn admit_text(
    text: &str,
    observe: impl FnOnce(&ResolvedProgram, &Function, Source<'_>),
) -> Option<()> {
    ResolvedProgram::inspect_format_source(text, |ast, image| {
        let (caller, input) = unique(ast, image)?;
        observe(image, caller, input);
        Some(())
    })
}

const ROOM: usize = 64 * 1024 * 1024;

fn receipt() -> String {
    format!("{}{} }}", RECEIPT.before, RECEIPT.expression)
}

fn reference(text: &str) -> ResolvedProgram {
    let ast = crate::check(text, "census.spx").unwrap();
    let mut image = hir::resolve(&ast).unwrap();
    hir::validate(&image).unwrap();
    crate::cleanup_plan::validate_program(&image).unwrap();
    // Only the independent reference loses attachments. Compare every
    // declaration, root, span, expression ID, payload and ownership mode.
    for f in &mut image.functions {
        f.loan_plan = crate::loan_plan::LoanPlan::unresolved();
        f.cleanup = crate::cleanup::CleanupInventory::unresolved();
        f.cleanup_plan = crate::cleanup_plan::CleanupPlan::unresolved();
    }
    image
}

#[test]
fn preplan_census_binds_the_entire_fresh_module_before_any_attachments() {
    let text = receipt();
    let old = reference(&text);
    let changed = text.replace("{ 4 }", "{ 5 }");
    let later = format!("{text}\n@id(\"later.one\") fn after() -> i64 {{ 6 }}");
    for candidate in [&text, &changed, &later] {
        let expected = reference(candidate);
        let (decision, failed, _, first) = with_limit_usage_refusal(ROOM, || {
            admit_text(candidate, |image, caller, input| {
                assert_eq!(image, &expected);
                assert_eq!(image == &old, candidate == &text);
                assert_eq!(caller.id.as_str(), RECEIPT.target);
                assert_eq!(input.template, "{}/{}/{}");
                assert_eq!(input.operands.len(), 3);
            })
        });
        assert_eq!((decision, failed, first), (Some(()), false, None));
    }
}

#[test]
fn preplan_census_is_paid_without_heap_or_a_short_success() {
    let text = receipt();
    assert!(admit_text(&text, |_, _, _| panic!()).is_none());
    let (none, failed, used, first) =
        with_limit_usage_refusal(0, || admit_text(&text, |_, _, _| panic!()));
    assert_eq!((none, failed, used), (None, true, 0));
    assert!(first.is_some());
    // Isolate only the incremental walk under test limits on the *same*
    // immutable pre-plan borrows. The entry point itself never resets them.
    let (observed, failed, _, first) = with_limit_usage_refusal(ROOM, || {
        ResolvedProgram::inspect_format_source(&text, |ast, image| {
            let check = || {
                let (result, heap) = measure(|| unique(ast, image).is_some());
                assert_eq!(heap, Metrics::default());
                if !result {
                    assert!(crate::bounded_output::active_refused());
                    assert!(!reserve_active_required(0));
                }
                result
            };
            let (ok, failed, exact, first) = with_limit_usage_refusal(ROOM, check);
            assert_eq!((ok, failed, first), (true, false, None));
            assert!(exact > 0);
            assert_eq!(
                with_limit_usage_refusal(exact, check),
                (true, false, exact, None)
            );
            for limit in [0, exact - 1] {
                let (accepted, failed, paid, first) = with_limit_usage_refusal(limit, check);
                let refusal = first.unwrap();
                assert!(!accepted && failed);
                assert_eq!(paid + refusal.remaining, limit);
                if limit != 0 {
                    assert_eq!(refusal.requested, refusal.remaining + 1);
                }
            }
            eprintln!("OPT3419 census_paid={exact} heap=0");
            Some(())
        })
    });
    assert_eq!((observed, failed, first), (Some(()), false, None));
}

fn refused_text(text: &str) {
    let (decision, failed, _, _) = with_limit_usage_refusal(ROOM, || {
        admit_text(text, |_, _, _| panic!("admitted {text}"))
    });
    assert_eq!(decision, None);
    assert!(!failed, "unexpected budget refusal");
}

#[test]
fn preplan_census_rejects_nested_duplicate_contract_and_unsupported_sites() {
    let text = receipt();
    let another = r#"@id("other.print") fn other(x:i64)->string { string_format("{}", x) }"#;
    let nested =
        r#"@id("other.print") fn other(x:i64)->i64 { string_len(string_format("{}", x)) }"#;
    for extra in [another, nested] {
        let after = format!("{text}\n{extra}");
        crate::check(&after, "census.spx").unwrap();
        refused_text(&after);
        refused_text(&text.replace(
            "@id(\"store.start\")",
            &format!("{extra}\n@id(\"store.start\")"),
        ));
    }
    let deep = format!("{{ {}4 }}", "1 + ".repeat(DEPTH));
    for bad in [
        text.replace("{ 4 }", &deep),
        text.replace(RECEIPT.expression, "\"none\""),
        text.replace("b, n, a)", "b, n + 1, a)"),
        text.replace("store.display", "store.start"),
        text.replace("store.display", &"x".repeat(257)),
        text.replace(
            "{ 4 }",
            "requires string_len(string_format(\"a\")) > 0 { 4 }",
        ),
        text.replace("{ 4 }", "{ let mut x = 1; x = 2; x }"),
    ] {
        refused_text(&bad);
    }
}

#[test]
fn preplan_census_limits_the_inventory_and_parameters_before_traversal() {
    let mut text = receipt();
    for i in 0..61 {
        text.push_str(&format!("\n@id(\"more.{i}\") fn extra{i}()->i64 {{ 1 }}"));
    }
    let params = (0..32)
        .map(|i| format!("n{i}:i64"))
        .collect::<Vec<_>>()
        .join(",");
    let operands = (0..32)
        .map(|i| format!("n{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let fields = "{}".repeat(32);
    let full = format!(
        r#"module maxcase;
@id("app.main") fn main()->i64 {{ 0 }}
@id("app.show") fn show({params})->string {{ string_format("{fields}", {operands}) }}"#
    );
    for ok in [&text, &full] {
        let (decision, failed, _, _) =
            with_limit_usage_refusal(ROOM, || admit_text(ok, |_, _, _| {}));
        assert_eq!((decision, failed), (Some(()), false));
    }
    refused_text(&format!("{text}\n@id(\"last.one\") fn last()->i64 {{ 2 }}"));
    refused_text(&full.replace("n31:i64", "n31:i64,n32:i64"));
    refused_text(
        &full
            .replace(&fields, &"{}".repeat(33))
            .replace("n31)", "n31,n31)"),
    );
}

mod expansion;
