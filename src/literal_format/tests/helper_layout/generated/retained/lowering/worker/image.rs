//! #3394. Construct one nonpublishing, ordinary execution image. The only
//! inputs are the trusted checked AST/HIR pair and an authored function ID.
//! Scope: a small pure module, one direct monomorphic formatting tail, no
//! generics, imports, authored types, user protocols or external capabilities.
//! Up to 64 functions, 32 direct operands and 64 worker slots. An occupied
//! local name refuses the trial rather than trying to rebind an authored root.
//! Signature accounting owns the parameters and result identity. Insertion
//! owns the declaration ID and name, and the worker body owns its locals.
//! The whole-image clone, attachments, validation and execution still have no
//! integrated prepayment or publication path. This does not close #719.
use super::super::super::super::reference_source;
use super::super::super::{body, grouped};
use super::*;
use crate::hir::{DeclarationId, FunctionExecutionId};
use crate::test_allocation_observer::current_metrics;

struct Signature {
    params: Vec<ResolvedParam>,
    result: ValueId,
}

impl Signature {
    fn price(id: &DeclarationId, source: Source<'_>) -> Option<Price> {
        let owner = id.as_str();
        if owner.len() > 64 || source.operands.len() > lf::MAX_FIELDS {
            return None;
        }
        let mut price = Price::default();
        let mut value = |kind: &str, path: fmt::Arguments<'_>| -> Option<()> {
            let mut path_len = Count(0);
            path_len.write_fmt(path).ok()?;
            let mut len = Count(0);
            write!(
                len,
                "declaration:{}:{owner}:value:{kind}:{}:{path}",
                owner.len(),
                path_len.0
            )
            .ok()?;
            price.retained += DeclarationId::shared_backing_bytes(len.0)?;
            // As in the body, cover format!, growth and trimming before the
            // Arc<str> transfer. Include the decimal parameter index string.
            price.temporary += 6 * len.0 + path_len.0;
            Some(())
        };
        value("result", format_args!(""))?;
        for i in 0..source.operands.len() {
            value("param", format_args!("{i}"))?;
        }
        for i in 1..=source.operands.len() {
            price.retained += size_of::<ResolvedParam>() + if i < 10 { 2 } else { 3 };
        }
        Some(price)
    }

    fn build(id: &DeclarationId, source: Source<'_>) -> Option<Self> {
        let exact = Self::price(id, source)?.total();
        reserve_active_required(exact).then_some(())?;
        let mut params = Vec::with_capacity(source.operands.len());
        for (i, operand) in source.operands.iter().enumerate() {
            let mut name = String::with_capacity(if i < 9 { 2 } else { 3 });
            write!(name, "p{}", i + 1).ok()?;
            params.push(ResolvedParam {
                id: ValueId::monomorphic_parameter(id.as_str(), i),
                ty: operand.ty.clone(),
                ownership: operand.ownership,
                name,
                span: operand.span,
            });
        }
        let result = ValueId::result(&FunctionExecutionId::Monomorphic(id.clone()));
        Some(Self { params, result })
    }

    fn measured(id: &DeclarationId, source: Source<'_>) -> Self {
        let price = Self::price(id, source).unwrap();
        let exact = price.total();
        let ((held, heap), failed, paid, first) = with_limit_usage_refusal(exact, || {
            measure(|| {
                let signature = Self::build(id, source).unwrap();
                source
                    .bind(id.as_str(), &signature.params, &signature.result)
                    .unwrap();
                let held = current_metrics().live;
                drop(std::hint::black_box(signature));
                held
            })
        });
        assert_eq!((failed, paid, first), (false, exact, None));
        assert_eq!(held, price.retained);
        assert!(!heap.invalid && heap.highwater >= held && heap.allocated <= exact);
        assert_eq!((heap.live, heap.freed), (0, heap.allocated));
        let (((), short), failed, paid, first) = with_limit_usage_refusal(exact - 1, || {
            measure(|| {
                assert!(Self::build(id, source).is_none());
                assert!(!reserve_active_required(1));
            })
        });
        let first = first.unwrap();
        assert_eq!(
            (failed, paid, first.requested, first.remaining),
            (true, 0, exact, exact - 1)
        );
        assert_eq!(short, Metrics::default());
        eprintln!(
            "OPT3394 signature paid={exact} {price:?} held={held} heap={heap:?} short={short:?}"
        );
        let (signature, failed, paid, first) =
            with_limit_usage_refusal(exact, || Self::build(id, source));
        assert_eq!((failed, paid, first), (false, exact, None));
        signature.unwrap()
    }
}

fn admit<'a>(
    ast: &'a Program,
    original: &'a ResolvedProgram,
    target: &str,
) -> Option<(&'a Function, Source<'a>)> {
    if original.module != ast.module
        || !ast.module_uses.is_empty()
        || !ast.types.is_empty()
        || !ast.protocols.is_empty()
        || !ast.implementations.is_empty()
        || !ast.session_protocols.is_empty()
        || !original.interfaces.is_empty()
        || !original.permits.is_empty()
        || !original.agents.is_empty()
        || !original.function_templates.is_empty()
        || !original.function_instances.is_empty()
        || original.functions.len() > 64
        || original
            .functions
            .iter()
            .any(|f| !f.effects.is_empty() || f.yields.is_some())
    {
        return None;
    }
    hir::validate(original).ok()?;
    crate::cleanup_plan::validate_program(original).ok()?;
    let caller = lookup(original, target)?;
    let input = source(ast, caller)?;
    // A caller identity is bounded separately from the fresh worker namespace.
    if target.len() > 256 || caller.params.len() > lf::MAX_FIELDS {
        return None;
    }
    Some((caller, input))
}

fn construct(
    ast: &Program,
    original: &ResolvedProgram,
    target: &str,
) -> Option<(ResolvedProgram, Vec<Origin>)> {
    let (caller, input) = admit(ast, original, target)?;
    let mut image = original.clone();
    let index = &mut image.declarations;
    let invoice = index.format_worker_bytes()?;
    let (inserted, failed, paid, first) =
        with_limit_usage_refusal(invoice, || index.insert_format_worker());
    let (id, name) = inserted?;
    assert_eq!((failed, paid, first), (false, invoice, None));
    if caller.params.iter().any(|p| p.name == name) {
        return None;
    }
    let signature = Signature::measured(&id, input);
    let inputs = input.bind(id.as_str(), &signature.params, &signature.result)?;
    let body = measured_for(&inputs, "OPT3394");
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
        body,
        span: input.site,
        loan_plan: crate::loan_plan::LoanPlan::unresolved(),
        cleanup: crate::cleanup::CleanupInventory::unresolved(),
        cleanup_plan: crate::cleanup_plan::CleanupPlan::unresolved(),
    };
    let site = Site {
        caller,
        worker: &worker,
    };
    let exact = site.invoice()?.total()?;
    let (trial, failed, paid, first) = with_limit_usage_refusal(exact, || site.build());
    assert_eq!((failed, paid, first), (false, exact, None));
    let Replacement {
        tail: replacement,
        origins,
    } = trial?;
    let selected = image.functions.iter_mut().find(|f| f.id == caller.id)?;
    let E::Block { tail, .. } = &mut selected.body.kind else {
        return None;
    };
    *tail = replacement;
    eprintln!(
        "OPT3394 caller={target} worker={} index_paid={invoice} call_paid={exact}",
        worker.id.as_str()
    );
    image.functions.push(worker);
    Some((replan(image), origins))
}

// Generate a source oracle only *after* constructing the image. Fixtures put
// the selected function last, so every unchanged source location still agrees.
// Map only the new sites and the two enclosing spans that end after the edit.
// Neither identities nor planning data come from the candidate.
struct Case<'a> {
    before: &'a str,
    expression: &'a str,
    target: &'a str,
    name: &'a str,
    id: &'a str,
}

impl Case<'_> {
    fn reference(&self, ast: &Program, original: &ResolvedProgram) -> ResolvedProgram {
        let authored = ast.functions.last().unwrap();
        assert_eq!(authored.stable_id, self.target);
        let text = reference_source(authored, self.before, " }", self.name, self.id);
        let reference_ast = crate::check(&text, "ordinary.spx").unwrap();
        let mut reference = hir::resolve(&reference_ast).unwrap();
        hir::validate(&reference).unwrap();
        crate::cleanup_plan::validate_program(&reference).unwrap();
        let original_caller = lookup(original, self.target).unwrap();
        let source = source(ast, original_caller).unwrap();
        let caller = reference
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == self.target)
            .unwrap();
        caller.span = original_caller.span;
        caller.body.span = original_caller.body.span;
        let E::Block { tail, .. } = &mut caller.body.kind else {
            panic!()
        };
        tail.span = source.site;
        let E::Call { args, .. } = &mut tail.kind else {
            panic!()
        };
        assert_eq!(args.len(), source.operands.len());
        for (arg, operand) in args.iter_mut().zip(source.operands) {
            relocate(arg, operand.span).unwrap();
        }
        let worker = reference
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == self.id)
            .unwrap();
        assert_eq!(worker.name, self.name);
        worker.span = source.site;
        for (param, operand) in worker.params.iter_mut().zip(source.operands) {
            param.span = operand.span;
        }
        let input = source
            .bind(self.id, &worker.params, &worker.result_id)
            .unwrap();
        worker.body = expected(&input, &worker.body).unwrap();
        // Keep the *ordinary resolver's own* plans. They must still pass
        // validation after relocating spans, with no plan or ID repairs.
        hir::validate(&reference).unwrap();
        crate::cleanup_plan::validate_program(&reference).unwrap();
        reference
    }

    fn authenticate(
        &self,
        original: &ResolvedProgram,
        image: &ResolvedProgram,
        origins: &[Origin],
        reference: &ResolvedProgram,
    ) -> Option<()> {
        let prior = lookup(original, self.target)?;
        let caller = lookup(image, self.target)?;
        let worker = lookup(image, self.id)?;
        let site = block(&caller.body)?;
        let E::LiteralFormat { template, .. } = &block(&prior.body)?.kind else {
            return None;
        };
        super::super::bound_at(
            prior,
            lookup(reference, self.target)?,
            site,
            origins,
            self.id,
        )?;
        body(worker, template)?;
        grouped(caller, site, call(site, self.id)?)?;
        (image == reference).then_some(())
    }

    fn run(&self) {
        let text = format!("{}{} }}", self.before, self.expression);
        let ast = crate::check(&text, "original.spx").unwrap();
        let original = hir::resolve(&ast).unwrap();
        let wire = crate::cache_codec::encode(&original).unwrap();
        let revision = crate::graph::revision(&ast);
        let graph = crate::graph::to_hir_json(&original, &revision).unwrap();
        assert!(graph.contains(r#""kind":"literal_format""#));
        let (image, mut origins) = construct(&ast, &original, self.target).unwrap();
        let image = round_trip(&image);
        let reference = self.reference(&ast, &original);
        let verify = |candidate: &ResolvedProgram, mapping: &[Origin]| {
            self.authenticate(&original, candidate, mapping, &reference)
        };
        assert_eq!(image.declarations, reference.declarations);
        for (f, expected) in image.functions.iter().zip(&reference.functions) {
            assert_eq!(f.id, expected.id);
            assert_eq!(f.body, expected.body, "ordinary body of {}", f.name);
            assert_eq!(f.cleanup_plan, expected.cleanup_plan, "plan of {}", f.name);
        }
        verify(&image, &origins).expect("entire private image, original roots and grouped commit");
        // An unchanged HIR and plan still cannot vouch for a forged mapping.
        origins.swap(0, 1);
        assert!(verify(&image, &origins).is_none());
        origins.swap(0, 1);
        hostile(self, &original, &image, &origins, &reference);
        costs(&image);
        execute(&original, &image, &reference);
        assert_eq!(crate::cache_codec::encode(&original).unwrap(), wire);
        assert_eq!(
            crate::graph::to_hir_json(&original, &revision).unwrap(),
            graph
        );
        assert!(lookup(&original, self.id).is_none());
    }
}

fn hostile(
    case: &Case<'_>,
    original: &ResolvedProgram,
    image: &ResolvedProgram,
    origins: &[Origin],
    reference: &ResolvedProgram,
) {
    use crate::cleanup_plan::CleanupTransition;
    let refused = |candidate: &ResolvedProgram| {
        case.authenticate(original, candidate, origins, reference)
            .is_none()
    };
    let mut broken = image.clone();
    let caller = broken
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == case.target)
        .unwrap();
    let commit = caller
        .cleanup_plan
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.transitions)
        .find_map(|op| match op {
            CleanupTransition::CallCommit { arguments, .. } if arguments.len() == 2 => {
                Some(arguments)
            }
            _ => None,
        })
        .unwrap();
    commit.swap(0, 1);
    assert!(refused(&broken));
    assert!(crate::cleanup_plan::validate_program(&broken).is_err());

    // A changed identity on an otherwise unchanged signature is not admitted.
    let mut forged = image.clone();
    let worker = forged
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == case.id)
        .unwrap();
    worker.result_id = worker.params[0].id.clone();
    assert!(refused(&forged));
    assert!(hir::validate(&forged).is_err());

    // This edit is a well-typed ordinary program with valid cleanup. It no
    // longer implements the requested template, even though its plans fit.
    let mut changed = image.clone();
    let worker = changed
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == case.id)
        .unwrap();
    let E::Block { statements, .. } = &mut worker.body.kind else {
        panic!()
    };
    let literal = statements
        .iter_mut()
        .find_map(|s| {
            let Statement::Let { value, .. } = s else {
                return None;
            };
            let E::Call { args, .. } = &mut value.kind else {
                return None;
            };
            let E::String(text) = &mut args[1].kind else {
                return None;
            };
            Some(text)
        })
        .unwrap();
    literal.push('!');
    hir::validate(&changed).unwrap();
    crate::cleanup_plan::validate_program(&changed).unwrap();
    assert!(refused(&changed));
}

// Separate physical controls on a complete ordinary image. These two windows
// overlap in what they charge. Do not add them, or confuse them with a bound
// for the integrated compiler. Each observes a complete release.
fn costs(image: &ResolvedProgram) {
    for rebuild in [false, true] {
        let ((), heap) = crate::test_allocation_observer::measure_with_capacity(65_536, || {
            let copy = image.clone();
            let copy = if rebuild { replan(copy) } else { copy };
            drop(std::hint::black_box(copy));
        });
        assert!(!heap.invalid && heap.allocated > 0);
        assert_eq!((heap.live, heap.freed), (0, heap.allocated));
        eprintln!("OPT3394 ordinary_image_clone replan_and_validate={rebuild} heap={heap:?}");
    }
}

fn execute(original: &ResolvedProgram, image: &ResolvedProgram, reference: &ResolvedProgram) {
    let run = |program: &ResolvedProgram, fuel| {
        evaluate_resolved_profile_i64_entry(
            program,
            program.entrypoint.as_str(),
            fuel,
            ResolvedFunctionProfile::OwnedData,
        )
        .unwrap()
    };
    let prior = run(original, 100_000);
    let ordinary = run(image, 100_000);
    let oracle = run(reference, 100_000);
    assert_eq!(prior.outcome, Outcome::ReturnedI64(0));
    assert_eq!(ordinary.outcome, prior.outcome);
    assert_eq!(ordinary.outcome, oracle.outcome);
    assert_eq!(ordinary.steps_used, oracle.steps_used);
    assert!(ordinary.steps_used > prior.steps_used);
    for program in [image, reference] {
        assert_eq!(run(program, ordinary.steps_used).outcome, ordinary.outcome);
        assert_eq!(
            run(program, ordinary.steps_used - 1).outcome,
            Outcome::FuelExhausted
        );
    }
    eprintln!(
        "OPT3394 module={} literal_steps={} ordinary_steps={} oracle_steps={} outcome={:?}",
        image.module, prior.steps_used, ordinary.steps_used, oracle.steps_used, ordinary.outcome
    );
}

const RECEIPT: Case<'static> = Case {
    before: r#"module store.receipt;
@id("spx.format.1") fn worker0() -> i64 { 4 }
@id("store.start") fn main() -> i64 {
    let got = display("sea", 5, "雪");
    if string_len(got) == 9 && string_starts_with(got, "雪/5/sea") {0} else {1}
}
@id("store.display") fn display(a:string, n:i64, b:string) -> string { "#,
    expression: r#"string_format("{}/{}/{}", b, n, a)"#,
    target: "store.display",
    name: "worker2",
    id: "spx.format.2",
};

#[test]
fn original_inventory_builds_two_private_images_with_independent_plans_and_fuel() {
    // One declaration consumes the first name and the second identity.
    RECEIPT.run();
    // Invert the conflict order, then skip a fully occupied pair. The two
    // consumed strings now occupy argument slots 1 and 4 rather than 0 and 2.
    let stock = Case {
        before: r#"module report.stock;
@id("spx.format.0") fn spare() -> i64 { 8 }
@id("spx.format.2") fn worker2() -> i64 { 7 }
@id("report.line") fn worker1() -> i64 { 6 }
@id("report.start") fn main() -> i64 {
    let got = describe("z", 255u8, 12usize, false, "a");
    if string_len(got) == 20 && string_starts_with(got, "é255|a|false|12|z{}") {0} else {1}
}
@id("report.line.describe") fn describe(last:string, n:u8, count:usize, flag:bool, first:string) -> string { "#,
        expression: r#"string_format("é{}|{}|{}|{}|{}{{}}", n, first, flag, count, last)"#,
        target: "report.line.describe",
        name: "worker3",
        id: "spx.format.3",
    };
    stock.run();
}

#[test]
fn original_inventory_refuses_unpaired_source_computation_and_shadowing() {
    let text = format!("{}{} }}", RECEIPT.before, RECEIPT.expression);
    let ast = crate::check(&text, "original.spx").unwrap();
    let original = hir::resolve(&ast).unwrap();
    let target = RECEIPT.target;
    let swapped = crate::check(&text.replace("b, n, a)", "a, n, b)"), "swapped.spx").unwrap();
    assert!(construct(&swapped, &original, target).is_none());
    assert!(construct(&ast, &original, "store.start").is_none());
    for unsupported in [
        text.replace("b, n, a)", "b, n + 1, a)"),
        text.replace("a:string", "worker2:string")
            .replace("b, n, a)", "b, n, worker2)"),
    ] {
        let changed = crate::check(&unsupported, "other.spx").unwrap();
        let other = hir::resolve(&changed).unwrap();
        let before = crate::cache_codec::encode(&other).unwrap();
        assert!(construct(&changed, &other, target).is_none());
        assert_eq!(crate::cache_codec::encode(&other).unwrap(), before);
    }
}
