use super::*;

fn first_join(candidate: &mut Expr) -> &mut [Expr] {
    let E::Block { statements, .. } = &mut candidate.kind else {
        panic!()
    };
    let Statement::Let { value, .. } = &mut statements[0] else {
        panic!()
    };
    let E::Call { args, .. } = &mut value.kind else {
        panic!()
    };
    args
}

fn reject_substitutions(input: &Inputs<'_>, candidate: &Expr, reference: &Expr) {
    for mutate in [
        (|args: &mut [Expr]| args.swap(0, 1)) as fn(&mut [Expr]),
        |args| args[1].ty = T::I64,
        |args| args[1].id = args[0].id.clone(),
        |args| args[1].span.start += 1,
        |args| {
            let E::String(text) = &mut args[1].kind else {
                panic!()
            };
            assert!(text.starts_with('é'));
            text.replace_range(..'é'.len_utf8(), "è");
        },
    ] {
        let mut changed = candidate.clone();
        mutate(first_join(&mut changed));
        assert!(!agrees(input, &changed, reference));
    }
}

fn reject_inputs(ast: &Program, caller: &Function, signature: &Function) {
    let mut changed = signature.clone();
    changed.params[1].ty = T::Usize;
    assert!(checked(ast, caller, &changed).is_none());
    let mut changed = signature.clone();
    changed.params.swap(1, 6); // Both i64.
    assert!(checked(ast, caller, &changed).is_none());
    let mut changed = signature.clone();
    changed.id = caller.id.clone();
    assert!(checked(ast, caller, &changed).is_none());
    for mutate in [
        (|args: &mut [Expr]| args[0].span.start += 1) as fn(&mut [Expr]),
        |args| args[0].id = args[1].id.clone(),
    ] {
        let mut changed = caller.clone();
        let E::Block { tail, .. } = &mut changed.body.kind else {
            panic!()
        };
        let E::LiteralFormat { args, .. } = &mut tail.kind else {
            panic!()
        };
        mutate(args);
        assert!(checked(ast, &changed, signature).is_none());
    }
}

#[test]
fn constructed_worker_retains_exact_typed_pieces_commits_and_oracle_fuel() {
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

    // Only the declaration inventory and signature still come from the donor.
    // The impossible body has the wrong type and no generated identities.
    let caller = lookup(&original, "probe.render").unwrap();
    let oracle_worker = lookup(&donor, "probe.2").unwrap();
    let sentinel = Expr {
        id: caller.body.id.clone(),
        ty: T::I64,
        ownership: O::Value,
        kind: E::Int(0),
        span: Span::default(),
    };
    let signature = assembled(oracle_worker, sentinel);
    let input = checked(&ast, caller, &signature).unwrap();
    let candidate = super::measured(&input);
    assert!(agrees(&input, &candidate, &oracle_worker.body));
    reject_substitutions(&input, &candidate, &oracle_worker.body);
    reject_inputs(&ast, caller, &signature);
    let altered = crate::check(&source.replacen('é', "è", 1), "original.spx").unwrap();
    assert!(checked(&altered, caller, &signature).is_none());

    // Independently check the reference, rebuild the caller from authored
    // arguments, then rebuild every plan on the new execution image.
    Site::checked(&ast, &original, &donor).unwrap();
    let site = Site {
        caller,
        worker: &signature,
    };
    let reference = lookup(&donor, "probe.render").unwrap();
    let trial = super::super::measured(&site, reference);
    super::super::bound(site.caller, reference, &trial).unwrap();
    let mut image = original.clone();
    image.declarations = donor.declarations.clone();
    image.functions.push(assembled(&signature, candidate));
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
    let image = round_trip(&replan(image));
    assert!(agrees(
        &input,
        &lookup(&image, "probe.2").unwrap().body,
        &oracle_worker.body
    ));
    // Includes typed substitutions and a reversed two-owner commit.
    super::super::super::observe(&ast, &original, &image);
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
    for program in [&image, &donor] {
        assert_eq!(
            evaluate(program, ordinary.steps_used).outcome,
            ordinary.outcome
        );
        assert_eq!(
            evaluate(program, ordinary.steps_used - 1).outcome,
            Outcome::FuelExhausted
        );
    }
    eprintln!(
        "OPT3392 literal_steps={} ordinary_steps={} oracle_steps={} outcome={:?}",
        literal.steps_used, ordinary.steps_used, oracle.steps_used, ordinary.outcome
    );
    assert_eq!(crate::cache_codec::encode(&original).unwrap(), wire);
    assert_eq!(
        crate::graph::to_hir_json(&original, &revision).unwrap(),
        graph
    );
}
