//! #3384. Build the ordinary call from the authored tail, with no candidate
//! argument tree as input. The surrounding checked program and independently
//! authenticated donor worker stay borrowed during the priced construction.
//! The test-only execution image and its fresh plans have separate lifetimes.
use super::super::{inspect_commit, oracle, Count};
use super::{
    block, call, compare, direct, hir, lookup, measure, op, round_trip, with_limit_usage_refusal,
    Expr, Function, Metrics, Program, ResolvedProgram, ValueId, E, O, T,
};
use crate::ast::Span;
use crate::bounded_output::{active_usable_remaining, reserve_active_required};
use crate::hir::ExpressionId;
use crate::interpreter::{
    evaluate_resolved_profile_i64_entry, ResolvedEvaluationOutcome as Outcome,
    ResolvedFunctionProfile,
};
use std::fmt::{self, Write};
use std::mem::size_of;

mod worker;

struct Origin {
    source: ExpressionId,
    span: Span,
    root: ValueId,
    argument: ExpressionId,
    read: ExpressionId,
}

struct Replacement {
    tail: Box<Expr>,
    origins: Vec<Origin>,
}

// The caller has exactly one top-level tail, so its path is fixed. Formatting
// twice into Count / exact String avoids transient path and ID allocations.
fn spell(out: &mut impl Write, owner: &str, index: usize, inner: bool) -> fmt::Result {
    let suffix = if inner { ".arg.0" } else { "" };
    let mut path = Count(0);
    write!(path, "body.tail.arg.{index}{suffix}")?;
    write!(
        out,
        "declaration:{}:{owner}:expression:{}:body.tail.arg.{index}{suffix}",
        owner.len(),
        path.0
    )
}

fn length(owner: &str, index: usize, inner: bool) -> Option<usize> {
    let mut counter = Count(0);
    spell(&mut counter, owner, index, inner).ok()?;
    Some(counter.0)
}

fn identity(owner: &str, index: usize, inner: bool) -> Option<ExpressionId> {
    let mut text = String::with_capacity(length(owner, index, inner)?);
    spell(&mut text, owner, index, inner).ok()?;
    let id = ExpressionId::from_owned(text);
    id.owned_allocation_bytes()?;
    Some(id)
}

struct Invoice {
    buffers: usize,
    carriers: usize,
}

impl Invoice {
    fn total(&self) -> Option<usize> {
        self.buffers.checked_add(self.carriers)
    }
}

struct Site<'a> {
    caller: &'a Function,
    worker: &'a Function,
}

impl<'a> Site<'a> {
    fn checked(
        ast: &Program,
        original: &'a ResolvedProgram,
        donor: &'a ResolvedProgram,
    ) -> Option<Self> {
        for program in [original, donor] {
            hir::validate(program).ok()?;
            crate::cleanup_plan::validate_program(program).ok()?;
        }
        // #3377 independently checks the selected declaration, body, signature,
        // direct roots and commits against the original AST and checked HIR.
        compare(ast, original, donor)?;
        Some(Self {
            caller: lookup(original, "probe.render")?,
            worker: lookup(donor, "probe.2")?,
        })
    }

    fn inputs(&self) -> Option<(&Expr, &[Expr])> {
        let tail = block(&self.caller.body)?;
        let E::LiteralFormat { args, .. } = &tail.kind else {
            return None;
        };
        (args.len() == self.worker.params.len() && args.len() <= crate::literal_format::MAX_FIELDS)
            .then_some((tail, args))
    }

    fn invoice(&self) -> Option<Invoice> {
        let (_, args) = self.inputs()?;
        let owner = self.caller.id.as_str();
        let mut buffers =
            size_of::<Expr>().checked_add(args.len().checked_mul(size_of::<Origin>())?)?;
        let mut carriers = 0usize;
        for (i, (input, param)) in args.iter().zip(&self.worker.params).enumerate() {
            if !self.caller.params.iter().any(|p| direct(input, &p.id))
                || input.ty != param.ty
                || input.ownership != param.ownership
                || !crate::literal_format::accepts_hir_type(&input.ty)
            {
                return None;
            }
            // One node per ordinary argument plus one per nested take operand.
            for inner in [false, true] {
                if inner && input.ty != T::String {
                    continue;
                }
                buffers = buffers
                    .checked_add(size_of::<Expr>())?
                    .checked_add(length(owner, i, inner)?)?;
                carriers = carriers.checked_add(ExpressionId::SHARED_ALLOCATION_CARRIER_BYTES)?;
            }
        }
        Some(Invoice { buffers, carriers })
    }

    fn build(&self) -> Option<Replacement> {
        let invoice = self.invoice()?;
        let total = invoice.total()?;
        // Reserve every buffer here. ExpressionId::from_owned debits each
        // Arc carrier itself. Check space for both before the first allocation.
        if active_usable_remaining()? < total {
            assert!(!reserve_active_required(total));
            return None;
        }
        reserve_active_required(invoice.buffers).then_some(())?;
        let (site, inputs) = self.inputs()?;
        let owner = self.caller.id.as_str();
        let mut origins = Vec::with_capacity(inputs.len());
        let mut args = Vec::with_capacity(inputs.len());
        for (i, source) in inputs.iter().enumerate() {
            let E::Place(place) = &source.kind else {
                return None;
            };
            let argument = identity(owner, i, false)?;
            let take = source.ty == T::String;
            let read = if take {
                identity(owner, i, true)?
            } else {
                argument.clone()
            };
            origins.push(Origin {
                source: source.id.clone(),
                span: source.span,
                root: place.root.clone(),
                argument: argument.clone(),
                read: read.clone(),
            });
            // Direct Place only, with no projections and no owned type payload.
            let operand = Expr {
                id: read,
                ..source.clone()
            };
            args.push(if take {
                Expr {
                    id: argument,
                    span: source.span,
                    ty: T::String,
                    ownership: O::Own,
                    kind: E::Call {
                        callee: op::StringOp::Take.resolved_id(),
                        type_arguments: Vec::new(),
                        instance: None,
                        args: vec![operand],
                    },
                }
            } else {
                operand
            });
        }
        let tail = Box::new(Expr {
            id: site.id.clone(),
            span: site.span,
            ty: T::String,
            ownership: O::Own,
            kind: E::Call {
                callee: self.worker.id.clone(),
                type_arguments: Vec::new(),
                instance: None,
                args,
            },
        });
        Some(Replacement { tail, origins })
    }
}

// Compare each ID against independent resolver output. The authored args
// start at .arg.1 because the template occupied .arg.0. Ordinary args start
// at .arg.0, and a string_take's own read is one level below that argument.
fn bound(source: &Function, reference: &Function, trial: &Replacement) -> Option<()> {
    bound_at(source, reference, &trial.tail, &trial.origins, "probe.2")
}

fn bound_at(
    source: &Function,
    reference: &Function,
    actual: &Expr,
    origins: &[Origin],
    worker: &str,
) -> Option<()> {
    let old = block(&source.body)?;
    let E::LiteralFormat { args: inputs, .. } = &old.kind else {
        return None;
    };
    let expected = block(&reference.body)?;
    let args = call(actual, worker)?;
    let target = call(expected, worker)?;
    if actual.id != old.id
        || actual.id != expected.id
        || actual.span != old.span
        || actual.ty != expected.ty
        || actual.ownership != expected.ownership
        || inputs.len() != args.len()
        || args.len() != target.len()
        || args.len() != origins.len()
    {
        return None;
    }
    for (((input, arg), expected), origin) in inputs.iter().zip(args).zip(target).zip(origins) {
        let (read, expected_read) = if input.ty == T::String {
            (op::take::operand(arg)?, op::take::operand(expected)?)
        } else {
            (arg, expected)
        };
        if !direct(input, &origin.root)
            || !direct(read, &origin.root)
            || !direct(expected_read, &origin.root)
            || input.id != origin.source
            || input.span != origin.span
            || arg.id != origin.argument
            || arg.id != expected.id
            || arg.span != input.span
            || read.id != origin.read
            || read.id != expected_read.id
            || read.span != input.span
            || arg.ty != input.ty
            || arg.ownership != input.ownership
        {
            return None;
        }
    }
    Some(())
}

fn measured(site: &Site<'_>, reference: &Function) -> Replacement {
    let exact = site.invoice().unwrap().total().unwrap();
    let (((), heap), failed, paid, first) = with_limit_usage_refusal(exact, || {
        measure(|| {
            let trial = site.build().unwrap();
            bound(site.caller, reference, &trial).unwrap();
            drop(std::hint::black_box(trial));
        })
    });
    assert_eq!((failed, paid, first), (false, exact, None));
    assert!(!heap.invalid);
    assert_eq!((heap.live, heap.reallocations), (0, 0));
    assert_eq!(
        (heap.allocated, heap.highwater, heap.freed),
        (exact, exact, exact)
    );
    let (((), denied), failed, paid, first) = with_limit_usage_refusal(exact - 1, || {
        measure(|| {
            assert!(site.build().is_none());
            assert!(!reserve_active_required(1));
        })
    });
    let first = first.unwrap();
    assert_eq!(
        (failed, paid, first.requested, first.remaining),
        (true, 0, exact, exact - 1)
    );
    assert_eq!(denied, Metrics::default());
    eprintln!("OPT3384 replacement and provenance paid={exact} heap={heap:?} short={denied:?}");

    let (trial, failed, paid, first) = with_limit_usage_refusal(exact, || site.build());
    assert_eq!((failed, paid, first), (false, exact, None));
    trial.unwrap()
}

// Fixture setup, outside the call invoice. Take only the authenticated worker
// and extended declaration index from the donor. Every authored function comes
// from the original module. Recreate *all* attachments, including the worker's.
fn executable(
    original: &ResolvedProgram,
    donor: &ResolvedProgram,
    site: &Site<'_>,
    trial: Replacement,
) -> ResolvedProgram {
    bound(site.caller, lookup(donor, "probe.render").unwrap(), &trial).unwrap();
    let mut image = original.clone();
    image.declarations = donor.declarations.clone();
    image.functions.push(site.worker.clone());
    assert!(image.function_instances.is_empty());
    let caller = image
        .functions
        .iter_mut()
        .find(|f| f.id == site.caller.id)
        .unwrap();
    let E::Block { tail, .. } = &mut caller.body.kind else {
        panic!()
    };
    *tail = trial.tail;
    replan(image)
}

fn replan(mut image: ResolvedProgram) -> ResolvedProgram {
    for f in &mut image.functions {
        f.loan_plan = crate::loan_plan::LoanPlan::unresolved();
        f.cleanup = crate::cleanup::CleanupInventory::unresolved();
        f.cleanup_plan = crate::cleanup_plan::CleanupPlan::unresolved();
    }
    let scope = crate::program_scope::enter(&image);
    let plans: Vec<_> = image
        .functions
        .iter()
        .map(|f| crate::loan_plan::build_plan(&image, f).unwrap())
        .collect();
    drop(scope);
    for (f, plan) in image.functions.iter_mut().zip(plans) {
        f.loan_plan = plan;
    }
    let scope = crate::program_scope::enter(&image);
    let inventories: Vec<_> = image
        .functions
        .iter()
        .map(|f| crate::cleanup::build_inventory(&image, f).unwrap())
        .collect();
    drop(scope);
    for (f, inventory) in image.functions.iter_mut().zip(inventories) {
        f.cleanup = inventory;
    }
    crate::cleanup_plan::attach_program_plans(&mut image).unwrap();
    hir::validate(&image).unwrap();
    crate::cleanup_plan::validate_program(&image).unwrap();
    image
}

// Compare ordinary operation-failure lanes only. These calls do not
// simulate allocation refusal. In particular a failed interpreter join in
// string_append::extended selects the allocation domain, while a failed
// reserve inside render_literal_format selects string-format.v1.
fn failures(f: &Function, target: &str) -> usize {
    use crate::cleanup_plan::{StatusLane, StatusProducer};
    f.cleanup_plan
        .status_sources
        .iter()
        .filter(|s| {
            let StatusProducer::PropagatedCall { callee } = &s.producer else {
                return false;
            };
            s.id.lane == StatusLane::OperationFailure && callee.as_str() == target
        })
        .count()
}

#[test]
fn direct_tail_rebuilds_an_ordinary_call_with_funded_source_origins() {
    let before = r#"module probe.generated;
@id("probe.1") fn worker0() -> string { "" }
@id("probe.render") fn render(a:string,n:i64,b:string,byte:u8,count:usize,flag:bool,last:i64)->string { "#;
    let expression =
        r#"string_format("é\u{0}{{}}{}:{}|{}:{}:{}:{}:{}終", a,n,b,byte,count,flag,last)"#;
    let expected = "é\0{}左:-7|🙂:255:42:true:9終";
    let after = format!(
        r#" }}
@id("app.main") fn main()->i64 {{
    let got = render("左", -7, "🙂", 255u8, 42usize, true, 9);
    if string_len(got) == {} && string_starts_with(got, {}) {{0}} else {{1}}
}}"#,
        expected.len(),
        crate::format::canonical_string(expected)
    );
    let source = format!("{before}{expression}{after}");
    let ast = crate::check(&source, "original.spx").unwrap();
    let original = hir::resolve(&ast).unwrap();
    let wire = crate::cache_codec::encode(&original).unwrap();
    let revision = crate::graph::revision(&ast);
    let graph = crate::graph::to_hir_json(&original, &revision).unwrap();
    assert!(graph.contains(r#""kind":"literal_format""#));

    let authored = ast.functions.iter().find(|f| f.name == "render").unwrap();
    let reference_text = oracle(authored, before, &after);
    let reference_ast = crate::check(&reference_text, "oracle.spx").unwrap();
    let donor = round_trip(&hir::resolve(&reference_ast).unwrap());
    let reference = lookup(&donor, "probe.render").unwrap();
    let site = Site::checked(&ast, &original, &donor).unwrap();
    let mut trial = measured(&site, reference);
    let agrees = |trial: &Replacement| bound(site.caller, reference, trial).is_some();
    assert!(agrees(&trial));
    trial.origins.swap(0, 2);
    assert!(!agrees(&trial));
    trial.origins.swap(0, 2);
    let saved = trial.origins[0].source.clone();
    trial.origins[0].source = trial.origins[0].argument.clone();
    assert!(!agrees(&trial));
    trial.origins[0].source = saved;
    trial.origins[0].span.start += 1;
    assert!(!agrees(&trial));
    trial.origins[0].span.start -= 1;
    let change_read = |trial: &mut Replacement, span| {
        let E::Call { args, .. } = &mut trial.tail.kind else {
            panic!()
        };
        let E::Call { args, .. } = &mut args[0].kind else {
            panic!()
        };
        std::mem::replace(&mut args[0].span, span)
    };
    let saved = change_read(&mut trial, Span::default());
    assert!(!agrees(&trial));
    change_read(&mut trial, saved);
    assert!(agrees(&trial));

    let unsupported = source.replace("a,n,b,", "a,n + 1,b,");
    let other_ast = crate::check(&unsupported, "computed.spx").unwrap();
    let other = hir::resolve(&other_ast).unwrap();
    assert!(Site::checked(&other_ast, &other, &donor).is_none());
    // Even bypassing donor admission in this control must not clone a tree.
    let computed = Site {
        caller: lookup(&other, "probe.render").unwrap(),
        worker: site.worker,
    };
    let (((), heap), failed, paid, first) = with_limit_usage_refusal(0, || {
        measure(|| {
            assert!(computed.build().is_none());
        })
    });
    assert_eq!(
        (heap, failed, paid, first),
        (Metrics::default(), false, 0, None)
    );

    let image = executable(&original, &donor, &site, trial);
    compare(&ast, &original, &image).unwrap();
    inspect_commit(
        lookup(&image, "probe.render").unwrap(),
        lookup(&image, "probe.2").unwrap(),
    );
    let caller = lookup(&image, "probe.render").unwrap();
    let worker = lookup(&image, "probe.2").unwrap();
    assert_eq!(failures(site.caller, crate::literal_format::ID), 1);
    assert_eq!(failures(caller, crate::literal_format::ID), 0);
    assert_eq!(failures(caller, worker.id.as_str()), 1);
    // Seven values and eight maximal literal runs.
    assert_eq!(failures(worker, op::CONCAT_ID), 15);
    let evaluate = |program: &ResolvedProgram, fuel| {
        evaluate_resolved_profile_i64_entry(
            program,
            "app.main",
            fuel,
            ResolvedFunctionProfile::OwnedData,
        )
        .unwrap()
    };
    let literal = evaluate(&original, 100_000);
    let ordinary = evaluate(&image, 100_000);
    let oracle = evaluate(&donor, 100_000);
    assert_eq!(literal.outcome, Outcome::ReturnedI64(0));
    assert_eq!(ordinary.outcome, literal.outcome);
    assert_eq!(ordinary.outcome, oracle.outcome);
    assert_eq!(ordinary.steps_used, oracle.steps_used);
    assert!(ordinary.steps_used > literal.steps_used);
    assert_eq!(
        evaluate(&original, literal.steps_used).outcome,
        literal.outcome
    );
    assert_eq!(
        evaluate(&image, literal.steps_used).outcome,
        Outcome::FuelExhausted
    );
    eprintln!(
        "OPT3384 literal_steps={} ordinary_steps={} oracle_steps={} outcome={:?}",
        literal.steps_used, ordinary.steps_used, oracle.steps_used, ordinary.outcome
    );
    assert_eq!(crate::cache_codec::encode(&original).unwrap(), wire);
    assert_eq!(
        crate::graph::to_hir_json(&original, &revision).unwrap(),
        graph
    );
}
