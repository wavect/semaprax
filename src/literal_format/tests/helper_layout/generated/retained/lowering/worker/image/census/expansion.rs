//! #719. One source invocation, no donor, clone, replan or ledger reset.
//! Nothing escapes the final observer. The independent ordinary-source
//! comparison, execution and accounting controls are outside the constructor.
//! These are active compiler charges, not a physical bound on the frontend.
use super::*;
use crate::bounded_output::{active_refused, active_remaining};
use crate::cleanup::CleanupInventory;
use crate::cleanup_plan::ReplayPhysicalReservation;

// Replace the directory while its old allocation is still held. Move each
// original function, including its body, exactly once. Never refund the old
// backing, rely on Vec growth policy, or retain an extra full program.
fn directory<T>(count: usize) -> Option<Vec<T>> {
    let bytes = count
        .checked_mul(size_of::<T>())?
        .checked_add(size_of::<Vec<T>>())?;
    reserve_active_required(bytes).then_some(())?;
    let mut rows = Vec::new();
    rows.try_reserve_exact(count).ok()?;
    (rows.capacity() == count).then_some(rows)
}

fn inventories(image: &mut ResolvedProgram) -> Option<()> {
    let mut rows = directory::<CleanupInventory>(image.functions.len())?;
    // The enclosing ledger owns the actual ceiling. PhysicalReservation
    // charges every selected allocation there, including replacement backing.
    let mut physical = ReplayPhysicalReservation::new(usize::MAX);
    let scope = crate::program_scope::enter(image);
    for f in &image.functions {
        let row = crate::cleanup::build_flat_record_inventory_with_budget(
            image,
            f,
            &mut physical,
            &mut |work| {
                reserve_active_required(work).then_some(()).ok_or_else(|| {
                    crate::diagnostic::Diagnostic::io_static("SPX-H006", "inventory work")
                })
            },
        )
        .ok()?;
        rows.push(row);
    }
    drop(scope);
    for (f, inventory) in image.functions.iter_mut().zip(rows) {
        f.cleanup = inventory;
    }
    Some(())
}

fn capacity(image: &ResolvedProgram) -> Option<()> {
    let _scope = crate::program_scope::enter(image);
    hir::analyze_byte_data_capacity(image).ok()?;
    (!active_refused()).then_some(())
}

// Rebind the generated call before releasing the literal. Check each authored
// operand against the actual argument and its origin, independently of spell()
// and the allocation path. The quoted template occupied source slot zero.
fn mapped(caller: &Function, worker: &Function, tail: &Expr, origins: &[Origin]) -> Option<()> {
    let literal = block(&caller.body)?;
    let E::LiteralFormat { args: old, .. } = &literal.kind else {
        return None;
    };
    let args = call(tail, worker.id.as_str())?;
    if tail.id != literal.id
        || tail.span != literal.span
        || tail.ty != literal.ty
        || tail.ownership != literal.ownership
        || old.len() != args.len()
        || args.len() != origins.len()
    {
        return None;
    }
    for (i, ((source, arg), origin)) in old.iter().zip(args).zip(origins).enumerate() {
        let (read, suffix) = if source.ty == T::String {
            (op::take::operand(arg)?, ".arg.0")
        } else {
            (arg, "")
        };
        let owner = caller.id.as_str();
        if !matches_id(
            arg.id.as_str(),
            owner,
            "expression",
            format_args!("body.tail.arg.{i}"),
        ) || !matches_id(
            read.id.as_str(),
            owner,
            "expression",
            format_args!("body.tail.arg.{i}{suffix}"),
        ) || !direct(source, &origin.root)
            || !direct(read, &origin.root)
            || source.id != origin.source
            || source.span != origin.span
            || arg.id != origin.argument
            || read.id != origin.read
            || source.span != arg.span
            || source.span != read.span
            || source.ty != arg.ty
            || source.ownership != arg.ownership
        {
            return None;
        }
    }
    Some(())
}

// Observe real funding frontiers without changing the enclosing limit.
#[derive(Default, Debug, PartialEq, Eq)]
struct Charges {
    // Selected only inside the nonnested allocator observer.
    expansion_allocated: Option<usize>,
    expansion_start: usize,
    expanded: usize,
    loans: usize,
    inventories: usize,
    plans: usize,
    replay: usize,
}

fn expand(
    text: &str,
    charges: &mut Charges,
    inspect: impl FnOnce(&ResolvedProgram, &[Origin]) -> Option<()>,
) -> Option<()> {
    let start = active_remaining()?;
    let paid = || start.checked_sub(active_remaining()?);
    ResolvedProgram::with_format_source(text, |ast, image| {
        let (caller, input) = unique_in(ast, &image.functions, &image.declarations)?;
        // This profile needs a real grouped transfer. It does not claim
        // scalar-only tails or repeated consumption of the same owner.
        if !input.operands.iter().any(|arg| arg.ty == T::String) {
            return None;
        }
        capacity(image)?;
        charges.expansion_start = paid()?;
        let initial = charges
            .expansion_allocated
            .map(|_| current_metrics().allocated);
        let count = image.functions.len();
        let checks = count * size_of::<&Function>()
            + caller.params.len() * size_of::<&ResolvedParam>()
            + input.operands.len().pow(2) * size_of::<&Expr>()
            + input.operands.len() * size_of::<(&Expr, &Expr, &Origin)>()
            + input.template.len();
        reserve_active_required(checks).then_some(())?;
        let index = image
            .functions
            .iter()
            .position(|f| std::ptr::eq(f, caller))?;
        for (i, operand) in input.operands.iter().enumerate() {
            if operand.ty == T::String {
                let E::Place(place) = &operand.kind else {
                    return None;
                };
                if input.operands[..i].iter().any(|a| direct(a, &place.root)) {
                    return None;
                }
            }
        }
        // The census borrows the functions independently of the index.
        let (id, name) = image.declarations.insert_format_worker()?;
        if caller.params.iter().any(|p| p.name == name) {
            return None;
        }
        let signature = Signature::build(&id, input)?;
        let inputs = input.bind(id.as_str(), &signature.params, &signature.result)?;
        let generated = super::super::super::build(&inputs)?;
        let worker = Function {
            id,
            name,
            params: signature.params,
            result_id: signature.result,
            return_type: T::String,
            effects: Vec::new(),
            yields: None,
            requires: Vec::new(),
            ensures: Vec::new(),
            body: generated,
            span: input.site,
            loan_plan: crate::loan_plan::LoanPlan::unresolved(),
            cleanup: CleanupInventory::unresolved(),
            cleanup_plan: crate::cleanup_plan::CleanupPlan::unresolved(),
        };
        body(&worker, input.template)?;
        let site = Site {
            caller,
            worker: &worker,
        };
        let replacement = site.build()?;
        mapped(caller, &worker, &replacement.tail, &replacement.origins)?;
        let mut rows = directory::<Function>(count.checked_add(1)?)?;
        let E::Block { tail, .. } = &mut image.functions[index].body.kind else {
            return None;
        };
        *tail = replacement.tail;
        rows.append(&mut image.functions);
        rows.push(worker);
        image.functions = rows;
        charges.expanded = paid()?;
        charges.expansion_allocated = initial.map(|before| current_metrics().allocated - before);

        capacity(image)?;
        image.attach_format_loans()?;
        charges.loans = paid()?;
        inventories(image)?;
        charges.inventories = paid()?;
        crate::cleanup_plan::attach_program_plans(image).ok()?;
        charges.plans = paid()?;
        // Raw HIR validation already rebuilds and independently replays
        // cleanup. Its coupled child settles back into this same ledger.
        hir::validate(image).ok()?;
        charges.replay = paid()?;
        if active_refused() {
            return None;
        }
        let caller = &image.functions[index];
        let worker = &image.functions[count];
        let tail = block(&caller.body)?;
        let args = call(tail, worker.id.as_str())?;
        reserve_active_required(
            caller
                .cleanup_plan
                .blocks
                .len()
                .checked_mul(size_of::<usize>())?,
        )
        .then_some(())?;
        let mut visits = args.len();
        for block in &caller.cleanup_plan.blocks {
            visits = visits.checked_add(1 + block.transitions.len())?;
        }
        reserve_active_required(visits.checked_mul(size_of::<usize>())?).then_some(())?;
        grouped(caller, tail, args)?;
        inspect(image, &replacement.origins)
    })
}

fn run_at(
    text: &str,
    room: usize,
    floor: usize,
    measured: bool,
    case: &Case<'_>,
    expected: &ResolvedProgram,
    original: &ResolvedProgram,
) -> (Charges, usize) {
    let mut charges = Charges {
        expansion_allocated: measured.then_some(0),
        ..Charges::default()
    };
    let (observed, failed, used, first) = with_limit_usage_refusal(room, || {
        assert!(crate::bounded_output::set_active_floor(floor));
        expand(text, &mut charges, |image, origins| {
            assert_eq!(image, expected);
            case.authenticate(original, image, origins, expected)
        })
    });
    assert_eq!(
        (observed, failed, first),
        (Some(()), false, None),
        "{charges:?}"
    );
    (charges, used)
}

fn qualified(case: &Case<'_>) {
    let text = format!("{}{} }}", case.before, case.expression);
    let ast = crate::check(&text, "census.spx").unwrap();
    let original = hir::resolve(&ast).unwrap();
    let expected = case.reference(&ast, &original);
    let run =
        |limit, floor, measured| run_at(&text, limit, floor, measured, case, &expected, &original);
    let (charges, exact) = run(ROOM, 0, false);
    let steps = [
        charges.expanded,
        charges.loans,
        charges.inventories,
        charges.plans,
        charges.replay,
        exact,
    ];
    assert!(steps.windows(2).all(|p| p[0] < p[1]));
    // Hold the oracle outside this window. Each selected program, staged
    // worker and its origins must die before the enclosing ledger closes.
    let (mut repeated, heap) =
        crate::test_allocation_observer::measure_with_capacity(65_536, || run(exact, 0, true));
    let expansion_allocated = repeated.0.expansion_allocated.take().unwrap();
    let expansion_paid = charges.expanded - charges.expansion_start;
    assert!(expansion_allocated > 0 && expansion_allocated <= expansion_paid);
    assert_eq!(repeated.0, charges);
    assert_eq!(repeated.1, exact);
    assert!(!heap.invalid && heap.allocated > 0);
    assert_eq!((heap.live, heap.freed), (0, heap.allocated));
    assert_eq!(run(exact + 19, 19, false), repeated);
    eprintln!("OPT719 continuous {charges:?} paid={exact} expansion_paid={expansion_paid} expansion_allocated={expansion_allocated} heap={heap:?}");

    // Stop at the last directory reservation, then at the entrance to each
    // successive planner, replay, and the final grouped-transfer check.
    for limit in [
        0,
        steps[0] - 1,
        steps[0],
        steps[1],
        steps[2],
        steps[3],
        exact - 1,
    ] {
        let ((result, refused, paid, first), heap) =
            crate::test_allocation_observer::measure_with_capacity(65_536, || {
                with_limit_usage_refusal(limit, || {
                    let result = expand(&text, &mut Charges::default(), |_, _| {
                        panic!("incomplete expansion reached observer at {limit}")
                    });
                    assert!(active_refused(), "limit {limit}");
                    assert!(!reserve_active_required(0));
                    result
                })
            });
        assert!(
            refused && result.is_none() && first.is_some(),
            "limit {limit}"
        );
        assert!(paid <= limit && !heap.invalid);
        assert_eq!((heap.live, heap.freed), (0, heap.allocated));
    }

    // Each interpreter invocation validates its input again. Give each
    // fuel trial its own source invocation and keep the image inside that
    // invocation through drop. Only the execution result leaves the observer.
    let evaluate = |program: &ResolvedProgram, fuel| {
        evaluate_resolved_profile_i64_entry(
            program,
            program.entrypoint.as_str(),
            fuel,
            ResolvedFunctionProfile::OwnedData,
        )
        .unwrap()
    };
    let run_image = |fuel| {
        let mut result = None;
        let (ok, failed, _, first) = with_limit_usage_refusal(ROOM, || {
            expand(&text, &mut Charges::default(), |image, origins| {
                case.authenticate(&original, image, origins, &expected)?;
                let old = lookup(&original, case.target)?;
                let worker = lookup(image, case.id)?;
                let tail = block(&lookup(image, case.target)?.body)?;
                mapped(old, worker, tail, origins)?;
                let mut swapped: Vec<_> = origins
                    .iter()
                    .map(|o| Origin {
                        source: o.source.clone(),
                        span: o.span,
                        root: o.root.clone(),
                        argument: o.argument.clone(),
                        read: o.read.clone(),
                    })
                    .collect();
                swapped.swap(0, 1);
                assert!(mapped(old, worker, tail, &swapped).is_none());
                result = Some(evaluate(image, fuel));
                Some(())
            })
        });
        assert_eq!((ok, failed, first), (Some(()), false, None));
        result.unwrap()
    };
    let prior = evaluate(&original, 100_000);
    let oracle = evaluate(&expected, 100_000);
    let ordinary = run_image(100_000);
    assert_eq!(prior.outcome, Outcome::ReturnedI64(0));
    assert_eq!(ordinary.outcome, prior.outcome);
    assert_eq!(ordinary.outcome, oracle.outcome);
    assert_eq!(ordinary.steps_used, oracle.steps_used);
    assert!(ordinary.steps_used > prior.steps_used);
    for (fuel, outcome) in [
        (ordinary.steps_used, Outcome::ReturnedI64(0)),
        (ordinary.steps_used - 1, Outcome::FuelExhausted),
    ] {
        assert_eq!(run_image(fuel).outcome, outcome);
        assert_eq!(evaluate(&expected, fuel).outcome, outcome);
    }
    eprintln!(
        "OPT719 literal_steps={} ordinary_steps={}",
        prior.steps_used, ordinary.steps_used
    );
}

#[test]
fn continuous_format_expansion_matches_ordinary_plans_through_drop() {
    qualified(&RECEIPT);
}

#[test]
fn continuous_format_expansion_preserves_mixed_fields_and_nul() {
    qualified(&Case {
        before: r#"module mixed.report;
@id("line.start") fn main() -> i64 {
    let got = display("x", 255u8, 12usize, false);
    if string_len(got) == 17 && string_starts_with(got, "é\u{0}255|false|12|x") {0} else {1}
}
@id("line.display") fn display(a:string, n:u8, count:usize, flag:bool) -> string { "#,
        expression: r#"string_format("é\u{0}{}|{}|{}|{}", n, flag, count, a)"#,
        target: "line.display",
        name: "worker0",
        id: "spx.format.0",
    });
}

#[test]
fn continuous_format_expansion_requires_one_unambiguous_owned_tail() {
    let text = receipt();
    assert!(expand(&text, &mut Charges::default(), |_, _| panic!()).is_none());
    for candidate in [
        text.replace("b, n, a)", "b, n, b)"),
        text.replace("b, n, a)", "b, n + 1, a)"),
        text.replace("a:string", "worker2:string")
            .replace("b, n, a)", "b, n, worker2)"),
        text.replace(RECEIPT.expression, r#"string_format("{}", n)"#),
        format!("{text}\n@id(\"also\") fn also(s:string)->string {{ string_format(\"{{}}\", s) }}"),
    ] {
        let (decision, refused, _, _) = with_limit_usage_refusal(ROOM, || {
            expand(&candidate, &mut Charges::default(), |_, _| {
                panic!("admitted {candidate}")
            })
        });
        assert_eq!((decision, refused), (None, false));
    }
}
