use super::*;

const SOURCE: &str = r#"
module test.closures;
@id("closure.helper") fn helper(value:i64)->i64{value+1}
@id("closure.main") fn main()->i64{
    let mut left=2;
    let right=3;
    let callback=fn(value:i64)->i64{value+left+right};
    left=100;
    callback(37)
}
"#;

fn resolved() -> ResolvedProgram {
    let checked = crate::check(SOURCE, "closures.spx").unwrap();
    crate::hir::resolve(&checked).unwrap()
}

fn local<'a>(block: &'a mut ResolvedExpr, name: &str) -> (&'a mut ResolvedExpr, &'a mut bool) {
    let ResolvedExprKind::Block { statements, .. } = &mut block.kind else {
        panic!("expected block containing {name}")
    };
    statements
        .iter_mut()
        .find_map(|statement| match statement {
            ResolvedStatement::Let {
                binding,
                value,
                mutable,
                ..
            } if binding.name == name => Some((value, mutable)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing local {name}"))
}

fn creation(program: &mut ResolvedProgram) -> &mut ResolvedExpr {
    let main = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "closure.main")
        .unwrap();
    local(&mut main.body, "callback").0
}

fn rejects(program: &ResolvedProgram) {
    assert_eq!(crate::hir::validate(program).unwrap_err().code, "SPX-H006");
}

#[test]
fn closures_hir_replays_snapshot_inventory_and_private_body() {
    let program = resolved();
    crate::hir::validate(&program).unwrap();
    let sites = inventory(&program);
    assert_eq!(sites.len(), 1);
    let ResolvedExprKind::Closure {
        captures,
        parameters,
        ..
    } = &sites[0].kind
    else {
        panic!("closure")
    };
    assert_eq!(captures.len(), 2);
    assert_eq!(parameters.len(), 1);
    let product = closure_function(&program, sites[0]).unwrap();
    assert_eq!(product.id, closure_id(&sites[0].id));
    assert_eq!(product.params.len(), 3);
    assert_eq!(product.params[0].id, captures[0].binding.id);
    assert_eq!(product.params[2].id, parameters[0].id);
}

#[test]
fn closures_hir_rejects_effectful_capture_creation() {
    let mut program = resolved();
    let ResolvedExprKind::Closure { captures, .. } = &mut creation(&mut program).kind else {
        panic!("closure")
    };
    captures[0].value.kind = ResolvedExprKind::Call {
        callee: DeclarationId::new("closure.helper"),
        instance: None,
        type_arguments: Vec::new(),
        args: vec![captures[0].value.clone()],
    };
    rejects(&program);
}

#[test]
fn closures_hir_rejects_capture_type_and_order_forgery() {
    let mut program = resolved();
    let ResolvedExprKind::Closure { captures, .. } = &mut creation(&mut program).kind else {
        panic!("closure")
    };
    captures[0].binding.ty = ResolvedType::Bool;
    rejects(&program);

    let mut program = resolved();
    let ResolvedExprKind::Closure { captures, .. } = &mut creation(&mut program).kind else {
        panic!("closure")
    };
    // Preserve the canonical private slots while reversing only the snapshot
    // roots. Independent validation must enforce the ordered outer inventory.
    let first = captures[0].value.kind.clone();
    captures[0].value.kind = captures[1].value.kind.clone();
    captures[1].value.kind = first;
    rejects(&program);
}

#[test]
fn closures_hir_rejects_private_binding_and_body_identity_forgery() {
    let mut program = resolved();
    let ResolvedExprKind::Closure {
        parameters,
        captures,
        ..
    } = &mut creation(&mut program).kind
    else {
        panic!("closure")
    };
    parameters[0].id = captures[0].binding.id.clone();
    rejects(&program);

    let mut program = resolved();
    let expression = creation(&mut program);
    let outer_id = expression.id.clone();
    let ResolvedExprKind::Closure { body, .. } = &mut expression.kind else {
        panic!("closure")
    };
    body.id = outer_id;
    rejects(&program);
}

#[test]
fn closures_hir_rejects_authored_private_identity_collision() {
    let program = resolved();
    let derived = closure_id(&inventory(&program)[0].id);
    let colliding = SOURCE.replace("closure.helper", derived.as_str());
    let checked = crate::check(&colliding, "closures.spx").unwrap();
    let diagnostics = crate::hir::resolve(&checked).unwrap_err();
    assert!(diagnostics
        .iter()
        .any(|d| d.code == "SPX-H006" && d.message.contains("collid")));
}

fn generic_resolved() -> ResolvedProgram {
    let source = r#"module test.generic_closures;
@id("gc.fill") fn fill<T>(values:own Vec<T>, replacement:T)->Vec<T>{
 let callback=fn(item:T)->T{let mut copy:T=item;copy=replacement;copy};
 vec_push<T>(values,callback(replacement))
}
@id("gc.main") fn main()->i64{
 let left=fill<i64>(vec_with_capacity<i64>(1usize),7);
 let right=fill<bool>(vec_with_capacity<bool>(1usize),true);
 vec_get<i64>(left,0usize)
}"#;
    crate::hir::resolve(&crate::check(source, "generic-closures.spx").unwrap()).unwrap()
}

#[test]
fn generic_closure_materialization_uses_distinct_execution_identities() {
    let program = generic_resolved();
    crate::hir::validate(&program).unwrap();
    let sites = inventory(&program);
    assert_eq!(sites.len(), 2);
    assert_ne!(closure_id(&sites[0].id), closure_id(&sites[1].id));
    for site in sites {
        let product = closure_function(&program, site).unwrap();
        assert!(product
            .params
            .iter()
            .all(|p| super::super::function_value::scalar(&p.ty)));
    }
}

#[test]
fn generic_closure_template_rejects_forged_capture_scope_and_shape() {
    for mutation in 0..4 {
        let mut program = generic_resolved();
        let template = program
            .function_templates
            .iter_mut()
            .find(|t| t.id.as_str() == "gc.fill")
            .unwrap();
        let (value, _) = local(&mut template.body, "callback");
        let ResolvedExprKind::Closure { captures, body, .. } = &mut value.kind else {
            panic!("closure")
        };
        match mutation {
            0 => captures[0].value.kind = ResolvedExprKind::Bool(true),
            1 => {
                captures[0].binding.ty = ResolvedType::TypeParameter {
                    owner: DeclarationId::new("forged.owner"),
                    index: 0,
                }
            }
            2 => body.id = value.id.clone(),
            _ => {
                let (_, mutable) = local(body, "copy");
                assert!(*mutable);
                *mutable = false;
            }
        }
        rejects(&program);
    }
}

#[test]
fn generic_closure_arithmetic_checks_reached_scalar_substitutions() {
    let source = r#"module test.generic_closure_all_scalars;
@id("gc.fill") fn fill<T>(values:own Vec<T>, replacement:T)->Vec<T>{
 let callback=fn(item:T)->T{item+replacement};
 vec_push<T>(values,callback(replacement))
}
@id("gc.main") fn main()->i64{0}
"#;
    let path = "generic-closure-all-scalars.spx";
    crate::check(source, path).unwrap();
    let integer = source.replace(
        "i64{0}",
        "i64{let x=fill<i64>(vec_with_capacity<i64>(1usize),7);vec_get<i64>(x,0usize)}",
    );
    crate::check(&integer, path).unwrap();
    let boolean = source.replace(
        "i64{0}",
        "i64{let x=fill<bool>(vec_with_capacity<bool>(1usize),true);if vec_get<bool>(x,0usize){1}else{0}}",
    );
    let diagnostics = crate::check(&boolean, path).unwrap_err();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-T208"),
        "{diagnostics:?}"
    );
}

#[test]
fn private_execution_checks_the_identity_used_for_captured_parameters() {
    use crate::test_allocation_observer::measure;
    let source = r#"module test.private_execution;
@id("closure.consume") fn consume(payload: own Bytes) -> i64 { 42 }
@id("closure.make") fn make() -> FnOnce() -> i64 {
    let payload = bytes_zeroed(4usize);
    once fn() -> i64 { consume(payload) }
}
@id("closure.update") fn update(state:i64, value:i64)->i64 { state+value }
@id("closure.factory") fn factory(state: i64) -> FnMutI64(i64) -> i64 {
    mut fn(value: i64) -> i64 { update(state, value) }
}
@id("closure.compute") fn compute(view:borrow str, arg:i64)->i64 { str_len_bytes(view)+arg }
@id("closure.run") fn run(view:borrow str, arg:i64)->i64 {
    let callback=fn(value:i64)->i64 { compute(view,value) };
    callback(arg)
}
@id("closure.main") fn main() -> i64 { 0 }
"#;
    fn resolve(text: &str) -> ResolvedProgram {
        crate::hir::resolve(&crate::check(text, "private-execution.spx").unwrap()).unwrap()
    }
    let program = resolve(source);
    let sites = inventory(&program);
    assert_eq!(sites.len(), 3);
    assert!(sites.iter().any(|site| borrowed::is_borrowed(site)));
    assert!(sites.iter().any(|site| site.ty.is_once_function()));
    assert!(sites.iter().any(|site| site.ty.is_mut_function()));
    for site in sites {
        let expected = closure_id(&site.id);
        assert_eq!(validate_shape(&program, site), Ok(expected.clone()));
        let body = closure_function(&program, site).unwrap();
        assert_eq!(body.id, expected);
        let build = paid::prepare_function(&program, site).unwrap();
        assert_eq!(build().unwrap(), body);
        let (actual, observed) = measure(|| {
            validation::private_execution(&program.declarations, &site.id, || {
                panic!("unexpected collision")
            })
        });
        assert_eq!(
            actual,
            Ok(FunctionExecutionId::Monomorphic(expected.clone()))
        );
        let (_, baseline) = measure(|| paid::identity(&site.id).unwrap());
        assert_eq!(observed, baseline);

        let collision_source = source.replace("closure.main", expected.as_str());
        let checked = crate::check(&collision_source, "private-execution.spx").unwrap();
        let errors = crate::hir::resolve(&checked).unwrap_err();
        let resolution_message = match site.ty {
            ResolvedType::OnceFunction => "affine closure identity collides with declared identity",
            ResolvedType::MutFunctionI64 => "mutable closure identity collides with a declaration",
            _ => "closure identity collides with a declared identity",
        };
        let owner = match site.ty {
            ResolvedType::OnceFunction => "make",
            ResolvedType::MutFunctionI64 => "factory",
            _ => "run",
        };
        let function = checked.functions.iter().find(|f| f.name == owner).unwrap();
        assert_eq!(
            errors,
            vec![hir_error(resolution_message)
                .refused_at(function.span)
                .at_path("private-execution.spx")]
        );

        let collision = resolve(&format!(
            "module test.collision; @id(\"{}\") fn main() -> i64 {{ 0 }}",
            expected.as_str()
        ));
        let message = match site.ty {
            ResolvedType::OnceFunction => {
                "affine closure identity collides with a declared function"
            }
            ResolvedType::MutFunctionI64 => {
                "mutable closure capture and parameter identities are invalid"
            }
            _ if borrowed::is_borrowed(site) => {
                "borrowed closure is outside the synchronous parameter-rooted profile"
            }
            _ => panic!("unexpected closure profile"),
        };
        assert_eq!(validate_shape(&collision, site), Err(hir_error(message)));
    }
}

#[test]
fn private_execution_funds_spelling_and_shared_backing_before_use() {
    use crate::bounded_output::with_limit_usage_refusal;
    use crate::test_allocation_observer::measure;
    let program = resolved();
    let expression = &inventory(&program)[0].id;
    let expected = closure_id(expression);
    let spelling = expected.as_str().len();
    let backing = DeclarationId::shared_backing_bytes(spelling).unwrap();
    let exact = spelling + backing;
    for limit in [0, spelling - 1, spelling, exact - 1, exact] {
        let ((outcome, metrics), refused, used, receipt) = with_limit_usage_refusal(limit, || {
            let acquire = || {
                validation::private_execution(&program.declarations, expression, || {
                    panic!("unexpected collision")
                })
            };
            let measured = measure(|| {
                let result = acquire();
                if let Ok(FunctionExecutionId::Monomorphic(id)) = &result {
                    assert_eq!(id, &expected);
                }
                result.map(drop)
            });
            if limit < exact {
                let (retry, after) = measure(acquire);
                assert!(retry.is_err());
                assert_eq!(after.allocated, 0);
            }
            measured
        });
        assert!(!metrics.invalid);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.allocated, metrics.freed);
        assert!(metrics.allocated <= used && metrics.highwater <= used);
        if limit == exact {
            outcome.unwrap();
            assert_eq!((refused, used, receipt), (false, exact, None));
        } else {
            assert!(refused);
            assert_eq!(outcome.unwrap_err().code, "SPX-H006");
            let first = receipt.unwrap();
            let (debit, requested) = if limit < spelling {
                (0, spelling)
            } else {
                (spelling, backing)
            };
            assert_eq!(
                (used, first.requested, first.remaining),
                (debit, requested, limit - debit)
            );
        }
    }
}

#[test]
fn preparing_a_body_only_pays_for_one_shape_check_and_drops_the_unused_identity() {
    use crate::bounded_output::with_limit_usage_refusal;
    use crate::test_allocation_observer::measure;

    let program = resolved();
    let site = inventory(&program)[0];
    let observe = |limit, prepare| {
        with_limit_usage_refusal(limit, || {
            measure(|| {
                if prepare {
                    paid::prepare_function(&program, site).map(drop)
                } else {
                    validate_shape(&program, site).map(drop)
                }
            })
        })
    };
    let ((result, metrics), refused, paid, first) = observe(usize::MAX, false);
    result.unwrap();
    assert!(!refused && first.is_none() && paid > 0);
    assert!(!metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed);
    for limit in [0, paid - 1, paid, usize::MAX] {
        assert_eq!(observe(limit, true), observe(limit, false));
    }
}
