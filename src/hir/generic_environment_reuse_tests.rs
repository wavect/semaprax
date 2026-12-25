use super::*;
const LIMIT: usize = 67_108_864;
const SOURCE: &str = r#"module reuse.generic;
@id("reuse.first") fn first<T>(one:T,two:T)->T {one}
@id("reuse.other") fn other<T>(one:T,two:T)->T {two}
@id("reuse.relay") fn relay<T>(one:T,two:T)->T {first<T>(one,two)}
@id("reuse.helper") fn helper()->i64 {relay<i64>(3,4)}
@id("reuse.main") fn main()->i64 {if relay<i64>(3,4)==3 {helper()+1} else {0}}
"#;
fn parse(source: &str) -> Program {
    crate::parse(source, "generic-reuse.spx").unwrap()
}
// Full ordinary current source resolution is the independent nonreuse oracle.
fn fresh(program: &Program) -> (ResolvedProgram, FunctionResolutionWork) {
    let (result, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
        resolve_with_function_reuse(program, None, None, None, None)
    });
    assert!(!refused);
    result.unwrap()
}
fn reuse(
    current: &Program,
    previous: &Program,
    old: &ResolvedProgram,
    costs: &BTreeMap<String, usize>,
) -> (ResolvedProgram, FunctionResolutionWork) {
    let (result, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
        resolve_with_function_reuse(current, Some(previous), Some(old), Some(costs), None)
    });
    assert!(!refused);
    result.unwrap()
}
fn parity(
    current: &Program,
    previous: &Program,
    old: &ResolvedProgram,
    costs: &BTreeMap<String, usize>,
) -> ResolvedProgram {
    let oracle = fresh(current);
    let actual = reuse(current, previous, old, costs);
    assert_eq!(actual.0, oracle.0);
    assert_eq!(actual.1.static_text(), oracle.1.static_text());
    assert!(actual.1.reused() > 0);
    assert!(!actual.0.function_instances.is_empty());
    // Complete Eq above includes ordered current template/instance bodies,
    // identities, substitutions and every rebuilt cleanup/loan attachment.
    actual.0
}
#[test]
fn generic_environment_reuses_call_bearing_helpers_and_rebuilds_current_closure() {
    let previous = parse(SOURCE);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    for source in [
        SOURCE.replace("helper()+1", "helper()+2"),
        SOURCE.replace("->T {one}", "->T {two}"),
        SOURCE.replace("{first<T>(one,two)}", "{other<T>(one,two)}"),
    ] {
        let current = parse(&source);
        assert!(function_reuse_environment_is_exact(&current, &previous));
        parity(&current, &previous, &old, &costs);
    }
    // Keep the original longer boolean replacement as an explicit drift
    // case: function_signature_is_exact includes the complete function span.
    let drifted = parse(&SOURCE.replace("relay<i64>(3,4)==3", "relay<bool>(true,false)    "));
    assert!(!function_reuse_environment_is_exact(&drifted, &previous));
    let expected = fresh(&drifted);
    let actual = reuse(&drifted, &previous, &old, &costs);
    assert_eq!(actual.0, expected.0);
    assert_eq!(actual.1.static_text(), expected.1.static_text());
    assert_eq!(actual.1.reused(), 0);
    assert!(!actual.0.function_instances.is_empty());

    // A separately resolved padded prior source gives the admitted boolean
    // call the exact original body width, preserving all declaration spans.
    let original_call = "relay<i64>(3,4)==3";
    let boolean_call = "relay<bool>(true,false)";
    let padding = " ".repeat(boolean_call.len() - original_call.len());
    let padded = parse(&SOURCE.replace(original_call, &format!("{original_call}{padding}")));
    let (padded_old, padded_work) = fresh(&padded);
    let changed = parse(&SOURCE.replace(original_call, boolean_call));
    assert!(function_reuse_environment_is_exact(&changed, &padded));
    parity(&changed, &padded, &padded_old, &padded_work.costs());

    // Deliberately corrupt every previous generic payload. None is a reuse
    // source: only complete previous monomorphic functions can be cloned.
    let mut stale = old.clone();
    stale.function_templates.reverse();
    stale.function_templates[0].body.ty = ResolvedType::String;
    stale.function_instances.reverse();
    stale.function_instances[0].type_arguments = vec![ResolvedType::String];
    stale.function_instances[0].function.body.ty = ResolvedType::Bytes;
    let current = parse(&SOURCE.replace("helper()+1", "helper()+2"));
    parity(&current, &previous, &stale, &costs);
    stale.function_instances.clear();
    stale.function_templates.clear();
    parity(&current, &previous, &stale, &costs);
}
#[test]
fn generic_environment_drift_disables_reuse_and_detached_capability_is_not_current() {
    let previous = parse(SOURCE);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    let mut reordered = previous.clone();
    reordered.functions.swap(0, 1);
    let mut removed = previous.clone();
    removed.functions.remove(1);
    let mut added = previous.clone();
    let extra = parse("module reuse.generic; @id(\"reuse.extra\") fn extra()->i64 {0}");
    added.functions.push(extra.functions[0].clone());
    let mut parameter = previous.clone();
    parameter.functions[0].type_parameters[0].name = "U".into();
    for current in [&reordered, &removed, &added, &parameter] {
        assert!(!function_reuse_environment_is_exact(current, &previous));
    }
    for current in [&reordered, &removed, &added] {
        let oracle = fresh(current);
        let actual = reuse(current, &previous, &old, &costs);
        assert_eq!(actual.0, oracle.0);
        assert_eq!(actual.1.reused(), 0);
    }
    let detached = previous.clone();
    let oracle = fresh(&detached);
    let (actual, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
        resolve_verified(
            &detached,
            Some(FunctionReuse {
                current: &previous,
                program: &previous,
                resolved: &old,
                costs: &costs,
            }),
        )
    });
    assert!(!refused);
    let actual = actual.unwrap();
    assert_eq!(actual.0, oracle.0);
    assert_eq!(actual.1.reused(), 0);
}
#[test]
fn yields_and_follows_signature_drift_matches_full_nonreuse_verdict() {
    let previous = parse(SOURCE);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    let mut clauses = previous.clone();
    let span = clauses.functions[0].span;
    clauses.functions[0].yields = Some(crate::ast::YieldsClause {
        request_type: crate::ast::Type::I64,
        response_type: crate::ast::Type::Bool,
        span,
    });
    clauses.functions[0].follows = Some(Box::new(crate::ast::FunctionAnnex::Follows(
        crate::ast::SessionProtocolFollowsClause {
            protocol_id: "reuse.missing.protocol".into(),
            protocol_id_span: span,
            span,
        },
    )));
    fn follows(
        function: &mut crate::ast::Function,
    ) -> &mut crate::ast::SessionProtocolFollowsClause {
        match function.follows.as_deref_mut() {
            Some(crate::ast::FunctionAnnex::Follows(clause)) => clause,
            _ => panic!("the function has a follows clause"),
        }
    }
    // Direct AST mutations also exercise hostile clauses without relying
    // on the source parser admitting an invalid generic/effect profile.
    let mut variants = vec![clauses.clone()];
    for attack in 0..6 {
        let mut changed = clauses.clone();
        let function = &mut changed.functions[0];
        match attack {
            0 => function.yields.as_mut().unwrap().request_type = crate::ast::Type::Bool,
            1 => function.yields.as_mut().unwrap().response_type = crate::ast::Type::I64,
            2 => function.yields.as_mut().unwrap().span = function.name_span,
            3 => follows(function).protocol_id = "reuse.other.protocol".into(),
            4 => follows(function).protocol_id_span = function.name_span,
            _ => follows(function).span = function.name_span,
        }
        assert!(!function_signature_is_exact(
            &changed.functions[0],
            &clauses.functions[0]
        ));
        assert!(!function_reuse_environment_is_exact(&changed, &clauses));
        variants.push(changed);
    }
    for current in &variants {
        let mut pairs = vec![(current, &previous), (&previous, current)];
        if current != &clauses {
            pairs.push((current, &clauses));
            pairs.push((&clauses, current));
        }
        for (current, prior) in pairs {
            assert!(!function_reuse_environment_is_exact(current, prior));
            let run = |reuse: bool| {
                let (result, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
                    resolve_with_function_reuse(
                        current,
                        reuse.then_some(prior),
                        reuse.then_some(&old),
                        reuse.then_some(&costs),
                        None,
                    )
                });
                assert!(!refused);
                result.map(|(resolved, work)| {
                    assert_eq!(work.reused(), 0);
                    resolved
                })
            };
            // Complete programs on success, or all diagnostics in exact
            // order including spans/messages on refusal, stay identical.
            assert_eq!(run(true), run(false));
        }
    }
}
fn full_verdict(
    current: &Program,
    previous: Option<(&Program, &ResolvedProgram, &BTreeMap<String, usize>)>,
) -> Result<(ResolvedProgram, usize), Vec<Diagnostic>> {
    let (result, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
        resolve_with_function_reuse(
            current,
            previous.map(|p| p.0),
            previous.map(|p| p.1),
            previous.map(|p| p.2),
            None,
        )
    });
    assert!(!refused);
    result.map(|(program, work)| (program, work.reused()))
}
#[test]
fn current_byte_helper_body_proofs_keep_full_fresh_verdict_and_scalar_generic_reuse() {
    const BYTES: &str = include_str!("../../tests/owned_data/byte_helper_renewal.spx");
    let source = format!(
        "{BYTES}\n@id(\"reuse.scalar\") fn scalar<T>(value:T)->T {{value}}\n@id(\"reuse.extra\") fn extra()->i64 {{scalar<i64>(7)}}\n"
    );
    let previous = parse(&source);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    for id in ["helper.relay", "app.main"] {
        let function = old.functions.iter().find(|f| f.id.as_str() == id).unwrap();
        assert!(function_requires_current_byte_helper_resolution(
            &previous, function
        ));
    }
    let scalar = old
        .functions
        .iter()
        .find(|f| f.id.as_str() == "reuse.extra")
        .unwrap();
    assert!(!function_requires_current_byte_helper_resolution(
        &previous, scalar
    ));
    assert!(costs["reuse.extra"] > 0);
    let original = "next=bytes_set(next,index,value);";
    let cycle = "next=leaf(next,index,value);";
    let cycle = format!("{cycle}{}", " ".repeat(original.len() - cycle.len()));
    let mut allocating = previous.clone();
    let donor = parse(
        "module donor; @id(\"donor.main\") fn main()->i64 {let ignored=bytes_zeroed(1usize);0}",
    );
    let crate::ast::ExprKind::Block {
        statements: donor, ..
    } = &donor.functions[0].body.kind
    else {
        panic!("donor block")
    };
    let crate::ast::ExprKind::Block { statements, .. } = &mut allocating.functions[0].body.kind
    else {
        panic!("helper block")
    };
    statements.insert(0, donor[0].clone());
    // Keep exact declaration spans/signatures while changing a source-valid
    // callee body into an allocating profile. Its unchanged loop callers
    // must reproduce the ordinary source refusal, before HIR replay.
    assert!(function_reuse_environment_is_exact(&allocating, &previous));
    assert_eq!(
        allocating.functions[1], previous.functions[1],
        "wrapper caller is unchanged"
    );
    let (_, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
        let index = crate::loop_calls::byte_writer::SourceIndex::new(&allocating);
        assert!(!index.target(&allocating.functions[1]));
        assert!(
            index.failure().is_none(),
            "body profile refusal is not resource refusal"
        );
    });
    assert!(!refused);
    let invalid_oracle = full_verdict(&allocating, None);
    assert_eq!(invalid_oracle.as_ref().unwrap_err()[0].code, "SPX-T252");
    assert!(invalid_oracle.as_ref().unwrap_err()[0]
        .message
        .contains("call `leaf` is not admitted in loop bodies"));
    assert_eq!(
        full_verdict(&allocating, Some((&previous, &old, &costs)))
            .as_ref()
            .map(|p| &p.0),
        invalid_oracle.as_ref().map(|p| &p.0),
    );
    let variants = [
        (source.clone(), true),
        (
            source.replace("bytes_set(next,index,value)", "bytes_set(next,index,33u8 )"),
            true,
        ),
        (source.replace("at=at+1usize", "at=at+2usize"), true),
        (source.replace(original, &cycle), false),
    ];
    for (variant, (source, admitted)) in variants.into_iter().enumerate() {
        let current = parse(&source);
        assert!(function_reuse_environment_is_exact(&current, &previous));
        let oracle = full_verdict(&current, None);
        let actual = full_verdict(&current, Some((&previous, &old, &costs)));
        assert_eq!(actual.as_ref().map(|p| &p.0), oracle.as_ref().map(|p| &p.0));
        assert_eq!(actual.is_ok(), admitted);
        if let Ok((_, reused)) = actual {
            assert!(
                reused > 0,
                "ordinary generic scalar helper remains genuinely reusable"
            );
            if variant == 1 {
                // Leaf changed, relay/main require current proofs, and the
                // generic declaration resolves fresh. Only extra can clone.
                assert_eq!(
                    reused, 1,
                    "the unchanged generic call-bearing extra was reused"
                );
            }
        }
    }
    let ((result, observed), refused, required) =
        crate::bounded_output::with_limit_usage(LIMIT, || {
            crate::test_allocation_observer::measure(|| {
                let actual = resolve_with_function_reuse(
                    &previous,
                    Some(&previous),
                    Some(&old),
                    Some(&costs),
                    None,
                )?;
                assert_eq!(actual.0, old);
                assert!(actual.1.reused() > 0);
                drop(actual);
                Ok::<_, Vec<Diagnostic>>(())
            })
        });
    result.unwrap();
    assert!(!refused && !observed.invalid);
    assert!(observed.allocated > 0);
    assert_eq!(observed.live, 0);
    assert_eq!(observed.allocated, observed.freed);
    assert!(required > 0);
    let (exact, refused, used) = crate::bounded_output::with_limit_usage(required, || {
        resolve_with_function_reuse(&previous, Some(&previous), Some(&old), Some(&costs), None)
    });
    assert!(!refused);
    assert_eq!(used, required);
    assert_eq!(exact.unwrap().0, old);
    let (short, refused, _) = crate::bounded_output::with_limit_usage(required - 1, || {
        resolve_with_function_reuse(&previous, Some(&previous), Some(&old), Some(&costs), None)
    });
    assert!(refused);
    assert!(short.is_err());
}
#[test]
fn current_agent_metadata_replays_with_no_previous_agent_authority() {
    let source = format!(
        "{}\n@id(\"reuse.scalar\") fn scalar<T>(value:T)->T {{value}}\n@id(\"reuse.extra\") fn extra()->i64 {{scalar<i64>(7)}}\n",
        crate::parser::agent_embedded_tests::source()
    );
    let previous = parse(&source);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    let mut stale = old.clone();
    stale.agents[0].name = "stale".into();
    stale.agents[0].runtime_v1_json = "stale authority".into();
    stale.agents[0].operations.clear();
    let mut renamed = previous.clone();
    renamed.agents[0].name = "CurrentAgent".into();
    let mut invalid_origin = previous.clone();
    invalid_origin.agents[0].operations[0].embedded_function_index = Some(usize::MAX);
    let mut invalid_target = previous.clone();
    invalid_target.agents[0].operations[0].stable_id = "missing.operation".into();
    let mut invalid_kind = previous.clone();
    invalid_kind.agents[0].operations[0].kind = crate::ast::AgentOperationKind::Model;
    let mut invalid_wait = previous.clone();
    invalid_wait.agents[0].model_wait = Some(Box::new(crate::ast::AgentModelWaitBinding {
        helper_id: "op.initialize".into(),
        span: previous.agents[0].span,
    }));
    for (current, admitted) in [
        (&renamed, true),
        (&invalid_origin, false),
        (&invalid_target, false),
        (&invalid_kind, false),
        (&invalid_wait, false),
    ] {
        assert!(function_reuse_environment_is_exact(current, &previous));
        let oracle = full_verdict(current, None);
        let actual = full_verdict(current, Some((&previous, &stale, &costs)));
        assert_eq!(actual.as_ref().map(|p| &p.0), oracle.as_ref().map(|p| &p.0));
        assert_eq!(actual.is_ok(), admitted);
        if let Ok((resolved, reused)) = actual {
            assert!(reused > 0);
            assert_eq!(resolved.agents[0].name, "CurrentAgent");
            assert_eq!(
                resolved.agents[0].runtime_v1_json,
                current.agents[0].runtime_v1_json
            );
            assert!(!resolved.agents[0].operations.is_empty());
        }
    }
}
fn helper_call(body: &mut ResolvedExpr) -> &mut ResolvedExpr {
    if matches!(&body.kind, ResolvedExprKind::Block { .. }) {
        let ResolvedExprKind::Block { tail, .. } = &mut body.kind else {
            unreachable!()
        };
        helper_call(tail)
    } else {
        body
    }
}
#[test]
fn stale_reused_generic_call_identity_and_arguments_fail_current_binding() {
    let previous = parse(SOURCE);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    let current = parse(&SOURCE.replace("helper()+1", "helper()+2"));
    for attack in 0..3 {
        let mut stale = old.clone();
        let helper = stale
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "reuse.helper")
            .unwrap();
        let ResolvedExprKind::Call {
            callee,
            instance,
            type_arguments,
            ..
        } = &mut helper_call(&mut helper.body).kind
        else {
            panic!("call-bearing helper")
        };
        match attack {
            0 => *instance = Some(FunctionInstanceId::derive(callee, &[ResolvedType::Bool])),
            1 => type_arguments[0] = ResolvedType::Bool,
            _ => {
                *callee = DeclarationId::new("reuse.missing");
                *instance = Some(FunctionInstanceId::derive(callee, type_arguments));
            }
        }
        let (result, refused, _) = crate::bounded_output::with_limit_usage(LIMIT, || {
            resolve_with_function_reuse(&current, Some(&previous), Some(&stale), Some(&costs), None)
        });
        assert!(!refused);
        let errors = result.err().expect("stale generic binding rejects");
        assert_eq!(errors[0].code, "SPX-H006");
        assert_eq!(
            errors[0].message,
            if attack == 2 {
                "generic function call has no resolved template"
            } else {
                "generic function call has an inconsistent instance identity"
            }
        );
    }
}
#[test]
fn generic_reuse_paid_clone_and_current_instances_settle_and_keep_exact_limit() {
    let previous = parse(SOURCE);
    let (old, work) = fresh(&previous);
    let costs = work.costs();
    assert!(costs["reuse.helper"] > 0);
    let current = parse(&SOURCE.replace("helper()+1", "helper()+2"));
    let oracle = fresh(&current);
    let ((result, observed), refused, required) =
        crate::bounded_output::with_limit_usage(LIMIT, || {
            crate::test_allocation_observer::measure(|| {
                let actual = resolve_with_function_reuse(
                    &current,
                    Some(&previous),
                    Some(&old),
                    Some(&costs),
                    None,
                )?;
                assert_eq!(actual.0, oracle.0);
                assert!(actual.1.reused() > 0);
                drop(actual);
                Ok::<_, Vec<Diagnostic>>(())
            })
        });
    result.unwrap();
    assert!(!refused);
    assert!(required > 0);
    assert!(!observed.invalid);
    assert!(observed.allocated > 0);
    assert_eq!(observed.live, 0);
    assert_eq!(observed.allocated, observed.freed);
    let (exact, refused, used) = crate::bounded_output::with_limit_usage(required, || {
        resolve_with_function_reuse(&current, Some(&previous), Some(&old), Some(&costs), None)
    });
    assert!(!refused);
    assert_eq!(used, required);
    assert_eq!(exact.unwrap().0, oracle.0);
    let (short, refused, _) = crate::bounded_output::with_limit_usage(required - 1, || {
        resolve_with_function_reuse(&current, Some(&previous), Some(&old), Some(&costs), None)
    });
    assert!(refused);
    assert!(short.is_err());
}
