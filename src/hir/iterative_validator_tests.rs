use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::*;
use crate::{hir, parse};

#[test]
fn hostile_declaration_index_rejects_reserved_host_id_for_every_authored_kind() {
    let source = r#"
module test.reserved_host_index;
@id("token") resource Token { @id("token.drop") drop trivial; }
@id("pair") record Pair { @id("pair.x") x: i64, }
@id("choice") variant Choice { @id("choice.a") A { @id("choice.a.x") x: i64, }, }
@id("class") class Class { @id("class.x") x: i64, @id("class.value") fn value(self: Class) -> i64 { self.x } }
@id("host") interface Host permits {} {
    @id("host.echo") import rust fn echo(value: i64) -> i64 effects {} failure infallible;
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let parsed = parse(source, Path::new("reserved-host-index.spx")).unwrap();
    let resolved = hir::resolve(&parsed).unwrap();
    for identity in [
        "token",
        "token.drop",
        "pair",
        "pair.x",
        "choice",
        "choice.a",
        "choice.a.x",
        "class",
        "class.x",
        "class.value",
        "host",
        "host.echo",
    ] {
        let mut hostile = resolved.clone();
        let original = DeclarationId::new(identity);
        let mut declaration = hostile
            .declarations
            .declarations
            .remove(&original)
            .expect("fixture declaration is indexed");
        declaration.id = DeclarationId::new(crate::host_io_ops::STDOUT_WRITE_ID);
        hostile
            .declarations
            .declarations
            .insert(declaration.id.clone(), declaration);
        let diagnostic = hir::validate(&hostile).unwrap_err();
        assert!(
            diagnostic
                .message
                .contains("aliases a compiler-owned host I/O operation"),
            "reserved hostile declaration kind `{identity}` was not rejected first: {diagnostic:?}"
        );
    }
}

#[test]
fn iterative_resolver_matches_recursive_reference_outside_builder_accounting() {
    let source = r#"
module test.resolver_oracle;
permit { host.echo }
@id("choice")
variant Choice {
  @id("choice.a") A { @id("choice.a.v") v: i64, },
  @id("choice.b") B,
}

@id("pair")
record Pair {
  @id("pair.a") a: i64,
  @id("pair.b") b: i64,
}
@id("host.echo.interface")
interface HostEcho permits { host.echo } {
  @id("host.echo") import rust fn host_echo(value: i64) -> i64
    effects { host.echo }
    failure status "host.echo.v1";
}
@id("callee") fn callee(a: i64, b: i64) -> i64 { a + b }
@id("identity") fn identity<T>(value: T) -> T { value }
@id("option_use") fn option_use(value: Option<i64>) -> Option<bool> {
  let checked = value?;
  Option<bool>::Some { value: checked > 0 }
}
@id("result_use") fn result_use(value: Result<i64, bool>) -> Result<bool, bool> {
  let checked = value?;
  Result<bool, bool>::Ok { value: checked > 0 }
}
@id("match_value") fn match_value(value: i64) -> i64 {
  match value { _ => value, }
}
@id("match_own") fn match_own(value: Choice) -> i64 {
  match value { Choice::A { v } => v, Choice::B {} => 0, }
}
@id("match_borrow") fn match_borrow(value: Choice) -> i64 {
  match value { Choice::A { v } => v, Choice::B {} => 0, }
}
@id("exercise") fn exercise(flag: bool, choice: Choice, pair: Pair) -> i64
  uses { host.echo }
{
  let x = callee(1, 2);
  let mut total = x;
  total = total + x;
  let native = host_echo(identity<i64>(total));
  let rebuilt = if flag && !false { Choice::A { v: Pair { a: native, b: 3 }.a } } else { choice };
  let y = pair with { b: 4 }.b;
  match rebuilt { Choice::A { v } => y + v, Choice::B {} => -y, }
}
@id("main") fn main() -> i64 { 0 }
"#;
    let parsed = parse(source, Path::new("resolver-oracle.spx")).unwrap();
    let resolved = hir::resolve(&parsed).unwrap();
    let resolver = Resolver {
        function_cells: crate::source_verify::function_cells(&parsed).into(),
        program: &parsed,
        byte_helpers: crate::loop_calls::byte_writer::SourceIndex::new(&parsed),
        declarations: DeclarationIndex::from_verified(&parsed).unwrap(),
        reuse: None,
        function_work: FunctionResolutionWork::default(),
        fused_producer: None,
        partition_profile: false,
    };
    for source_function in &parsed.functions {
        let Some(resolved_function) = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == source_function.stable_id)
        else {
            continue;
        };
        let execution = FunctionExecutionId::Monomorphic(resolved_function.id.clone());
        let bindings = source_function
            .params
            .iter()
            .zip(&resolved_function.params)
            .map(|(source, resolved)| {
                (
                    source.name.clone(),
                    Binding {
                        traversal_row: None,
                        id: resolved.id.clone(),
                        ty: resolved.ty.clone(),
                        ownership: resolved.ownership,
                        mutable: false,
                    },
                )
            })
            .collect();
        let iterative =
            resolver.resolve_expr_iterative(&execution, &source_function.body, &bindings, "body");
        assert_eq!(
            iterative,
            super::borrowed_root_oracle::Resolver(&resolver).expression(
                &execution,
                &source_function.body,
                &bindings,
                "body"
            ),
            "complete frozen nonrecursive receiver, including every Diagnostic field"
        );
        let recursive = resolver.resolve_expr_recursive_reference(
            &execution,
            &source_function.body,
            &bindings,
            "body",
        );
        match (iterative, recursive) {
            (Ok(iterative), Ok(recursive)) => assert_eq!(iterative, recursive),
            (Err(iterative), Err(recursive)) => {
                assert_eq!(iterative.code, recursive.code);
                assert_eq!(iterative.severity, recursive.severity);
                assert_eq!(iterative.message, recursive.message);
                assert_eq!(iterative.path, recursive.path);
                assert_eq!(iterative.span, recursive.span);
                assert_eq!(iterative.help, recursive.help);
            }
            (iterative, recursive) => panic!(
                "resolver oracle outcome differs: iterative={iterative:?}, recursive={recursive:?}"
            ),
        }
    }

    for (function_id, expected_mode) in [
        ("match_value", ResolvedMatchMode::Value),
        ("match_own", ResolvedMatchMode::Value),
        ("match_borrow", ResolvedMatchMode::Value),
    ] {
        let function = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == function_id)
            .expect("match-mode fixture is resolved");
        let ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
            panic!("match-mode fixture body is a block with a tail")
        };
        let ResolvedExprKind::Match { mode, .. } = &tail.kind else {
            panic!("match-mode fixture tail is a match")
        };
        assert_eq!(*mode, expected_mode);
    }

    let invalid = parse(
        "module test.resolver_invalid; @id(\"main\") fn main() -> i64 { missing }",
        Path::new("resolver-invalid.spx"),
    )
    .unwrap();
    let execution = FunctionExecutionId::Monomorphic(DeclarationId::new("main"));
    let iterative = resolver.resolve_expr_iterative(
        &execution,
        &invalid.functions[0].body,
        &BTreeMap::new(),
        "body",
    );
    let recursive = resolver.resolve_expr_recursive_reference(
        &execution,
        &invalid.functions[0].body,
        &BTreeMap::new(),
        "body",
    );
    let (Err(iterative), Err(recursive)) = (iterative, recursive) else {
        panic!("unresolved-value oracle must fail in both evaluators")
    };
    assert_eq!(iterative.code, recursive.code);
    assert_eq!(iterative.severity, recursive.severity);
    assert_eq!(iterative.message, recursive.message);
    assert_eq!(iterative.path, recursive.path);
    assert_eq!(iterative.span, recursive.span);
    assert_eq!(iterative.help, recursive.help);
}

pub(super) const SOURCE: &str = r#"
module test.validator_oracle_hostiles;
permit { host.echo }

@id("token.type")
resource Token { @id("token.drop") drop trivial; }

@id("owned.box")
record OwnedBox { @id("owned.box.token") token: Token, }

@id("choice.type")
variant Choice { @id("choice.a") A, @id("choice.b") B, }

@id("host.echo.interface")
interface HostEcho permits { host.echo } {
    @id("host.echo")
    import rust fn host_echo(value: i64) -> i64
        effects { host.echo }
        failure status "host.echo.v1";
}

@id("token.consume")
fn consume(token: own Token) -> i64 { 1 }

@id("token.consume_bool")
fn consume_bool(token: own Token) -> bool { true }

@id("hostile.call")
fn call_hostile(token: own Token) -> i64 { consume(token) }

@id("hostile.native")
fn native_hostile(token: own Token, value: i64) -> i64
    uses { host.echo }
{ host_echo(value) }

@id("hostile.construct")
fn construct_hostile(token: own Token) -> OwnedBox { OwnedBox { token: token } }

@id("hostile.update")
fn update_hostile(input: own OwnedBox, token: own Token) -> OwnedBox {
    input with { token: token }
}

@id("hostile.block_statement")
fn block_statement_hostile(token: own Token) -> i64 {
    let used = consume(token);
    used
}

@id("hostile.block_tail")
fn block_tail_hostile(token: own Token) -> i64 {
    let zero = 0;
    consume(token)
}

@id("hostile.if")
fn if_hostile(flag: bool, token: own Token) -> i64 {
    if flag { consume(token) } else { 0 }
}

@id("hostile.lazy")
fn lazy_hostile(flag: bool, token: own Token) -> bool {
    flag && consume_bool(token)
}

@id("hostile.match")
fn match_hostile(choice: Choice, token: own Token) -> i64 {
    match choice { Choice::A {} => consume(token), Choice::B {} => 0, }
}

@id("checkpoint.guarded")
fn guarded(choice: Choice, flag: bool) -> i64 {
    match choice {
        Choice::A {} if flag => 1,
        Choice::A {} => 2,
        Choice::B {} => 3,
    }
}

@id("checkpoint.assignment")
fn assignment(value: i64) -> i64 {
    let mut changed = value;
    changed = changed + 1;
    changed
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

fn program() -> ResolvedProgram {
    hir::resolve(&parse(SOURCE, Path::new("validator-oracle-hostiles.spx")).unwrap()).unwrap()
}

fn function_index(program: &ResolvedProgram, id: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| function.id.as_str() == id)
        .unwrap()
}

fn tail_mut(function: &mut ResolvedFunction) -> &mut ResolvedExpr {
    let ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("fixture function body must remain a block")
    };
    tail
}

fn validation_scope(function: &ResolvedFunction) -> BTreeMap<ValueId, ValidationBinding> {
    function
        .params
        .iter()
        .map(|param| {
            (
                param.id.clone(),
                ValidationBinding {
                    contract_local: false,
                    mutable: false,
                    ty: param.ty.clone(),
                    ownership: param.ownership,
                    availability: Availability::Available,
                    active_loans: BTreeSet::new(),
                    moved_places: BTreeMap::new(),
                    definitely_partial: BTreeSet::new(),
                },
            )
        })
        .collect()
}

fn validate_expression_hostile(
    program: &ResolvedProgram,
    function_id: &str,
    expression: &ResolvedExpr,
    path: &str,
) -> BTreeMap<String, Availability> {
    let function = &program.functions[function_index(program, function_id)];
    let execution = FunctionExecutionId::Monomorphic(function.id.clone());
    let mut scope = validation_scope(function);
    let mut recursive_scope = scope.clone();
    let mut owned_scope = scope.clone();
    let mut validator = HirValidator::new(program).unwrap();
    let mut recursive_validator = validator.clone();
    let mut owned_validator = validator.clone();
    let allowed_effects = function.effects.iter().cloned().collect();
    let recursive = recursive_validator.validate_expr_recursive_reference(
        &execution,
        expression,
        &mut recursive_scope,
        path,
        true,
        Some(&allowed_effects),
    );
    let iterative = validator.validate_expr_iterative(
        &execution,
        expression,
        &mut scope,
        path,
        true,
        Some(&allowed_effects),
    );
    HirValidator::assert_validation_oracle(
        &iterative,
        &recursive,
        &validator,
        &recursive_validator,
        &scope,
        &recursive_scope,
        path,
    );
    let owned = owned_validator.validate_expr_iterative_owned_oracle(
        &execution,
        expression,
        &mut owned_scope,
        path,
        true,
        Some(&allowed_effects),
    );
    HirValidator::assert_validation_oracle(
        &iterative,
        &owned,
        &validator,
        &owned_validator,
        &scope,
        &owned_scope,
        path,
    );
    HirValidator::assert_scope_auxiliary_oracle(&validator, &owned_validator);
    let diagnostic = iterative.unwrap_err();
    assert_eq!(diagnostic.code, "SPX-H006", "{function_id}");
    function
        .params
        .iter()
        .map(|param| {
            (
                param.name.clone(),
                scope.get(&param.id).unwrap().availability,
            )
        })
        .collect()
}

#[test]
fn validator_oracle_preserves_direct_child_scope_on_late_errors() {
    for (function_id, expected_token, expected_input) in [
        ("hostile.call", Availability::Moved, None),
        ("hostile.native", Availability::Available, None),
        ("hostile.construct", Availability::Moved, None),
        (
            "hostile.update",
            Availability::Moved,
            Some(Availability::Moved),
        ),
    ] {
        let mut hostile = program();
        let index = function_index(&hostile, function_id);
        tail_mut(&mut hostile.functions[index]).ownership = match function_id {
            "hostile.construct" | "hostile.update" => OwnershipMode::Value,
            "hostile.call" | "hostile.native" => OwnershipMode::Borrow,
            _ => unreachable!(),
        };
        let expression = tail_mut(&mut hostile.functions[index]).clone();
        let scope = validate_expression_hostile(&hostile, function_id, &expression, "body.tail");
        assert_eq!(scope["token"], expected_token);
        if let Some(expected) = expected_input {
            assert_eq!(scope["input"], expected);
        }
    }
}

#[test]
fn validator_oracle_suppresses_failed_block_branch_lazy_and_match_child_scopes() {
    for function_id in [
        "hostile.block_statement",
        "hostile.block_tail",
        "hostile.if",
        "hostile.lazy",
        "hostile.match",
    ] {
        let mut hostile = program();
        let index = function_index(&hostile, function_id);
        let body = &mut hostile.functions[index].body;
        match function_id {
            "hostile.block_statement" => {
                let ResolvedExprKind::Block { statements, .. } = &mut body.kind else {
                    unreachable!()
                };
                let ResolvedStatement::Let { binding, .. } = &mut statements[0] else {
                    unreachable!("fixture statement is a let")
                };
                binding.ty = ResolvedType::Bool;
            }
            "hostile.block_tail" => {
                tail_mut(&mut hostile.functions[index]).ownership = OwnershipMode::Borrow;
            }
            "hostile.if" => {
                let ResolvedExprKind::If { then_branch, .. } =
                    &mut tail_mut(&mut hostile.functions[index]).kind
                else {
                    unreachable!()
                };
                then_branch.ownership = OwnershipMode::Borrow;
            }
            "hostile.lazy" => {
                let ResolvedExprKind::Binary { right, .. } =
                    &mut tail_mut(&mut hostile.functions[index]).kind
                else {
                    unreachable!()
                };
                right.ownership = OwnershipMode::Borrow;
            }
            "hostile.match" => {
                let ResolvedExprKind::Match { arms, .. } =
                    &mut tail_mut(&mut hostile.functions[index]).kind
                else {
                    unreachable!()
                };
                arms[0].value.ownership = OwnershipMode::Borrow;
            }
            _ => unreachable!(),
        }
        let expression = hostile.functions[index].body.clone();
        let scope = validate_expression_hostile(&hostile, function_id, &expression, "body");
        assert_eq!(scope["token"], Availability::Available, "{function_id}");
    }
}

#[test]
fn validator_oracle_handles_an_exact_depth_512_late_error_with_a_nonempty_scope() {
    fn run() {
        const UNARY_NODES: usize = 510;
        let source = "module test.validator_depth; @id(\"token.type\") resource Token { @id(\"token.drop\") drop trivial; } @id(\"token.consume\") fn consume(token: own Token) -> i64 { 1 } @id(\"hostile.depth\") fn deep(token: own Token) -> i64 { consume(token) } @id(\"app.main\") fn main() -> i64 { 0 }";
        let mut hostile =
            hir::resolve(&parse(source, Path::new("validator-depth-hostile.spx")).unwrap())
                .unwrap();
        let index = function_index(&hostile, "hostile.depth");
        // This owner tests the expression validator's exact 512-node boundary,
        // and keeps the ordinary no-exit subject outside the narrower lexical
        // contour. Keep the independently checked constructor subject intact while
        // supplying the hostile expression to both saved expression drivers.
        let original_body = hostile.functions[index].body.clone();
        let execution = FunctionExecutionId::Monomorphic(hostile.functions[index].id.clone());
        let mut nested = tail_mut(&mut hostile.functions[index]).clone();
        let call_path = format!("body.tail{}", ".value".repeat(UNARY_NODES));
        nested.id = ExpressionId::new(&execution, &call_path);
        let ResolvedExprKind::Call { args, .. } = &mut nested.kind else {
            panic!("exact-depth fixture tail must remain a call")
        };
        args[0].id = ExpressionId::new(&execution, &format!("{call_path}.arg.0"));
        for ordinal in 0..UNARY_NODES {
            let span = nested.span;
            let path = format!("body.tail{}", ".value".repeat(UNARY_NODES - ordinal - 1));
            nested = ResolvedExpr {
                id: ExpressionId::new(&execution, &path),
                ty: ResolvedType::I64,
                ownership: OwnershipMode::Value,
                kind: ResolvedExprKind::Unary {
                    op: crate::ast::UnaryOp::Neg,
                    value: Box::new(nested),
                },
                span,
            };
        }
        *tail_mut(&mut hostile.functions[index]) = nested;
        let expression = tail_mut(&mut hostile.functions[index]);
        let mut depth = 0;
        let mut cursor = &*expression;
        loop {
            depth += 1;
            match &cursor.kind {
                ResolvedExprKind::Unary { value, .. } => cursor = value,
                ResolvedExprKind::Call { args, .. } => cursor = &args[0],
                ResolvedExprKind::Place(_) => break,
                _ => panic!("unexpected exact-depth fixture shape"),
            }
        }
        assert_eq!(depth, 512);
        expression.ownership = OwnershipMode::Borrow;
        let expression = expression.clone();
        // No exit selects the narrower lexical contour. The ordinary exact
        // expression boundary remains available, while full validation still
        // independently refuses the forged ownership before publication.
        assert!(HirValidator::new(&hostile).is_ok());
        assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
        hostile.functions[index].body = original_body;
        assert!(!hir::lexical_exit::requires(&hostile.functions[index]).unwrap());
        assert_eq!(
            crate::loan_plan::build_plan(&hostile, &hostile.functions[index]).unwrap(),
            hostile.functions[index].loan_plan,
            "the full constructor still independently replays the checked source subject"
        );
        let scope =
            validate_expression_hostile(&hostile, "hostile.depth", &expression, "body.tail");
        assert_eq!(scope["token"], Availability::Moved);
    }

    std::thread::Builder::new()
        .name("validator-depth-oracle".to_owned())
        .stack_size(16 * 1024 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn checkpoint_validator_preserves_full_saved_iterative_success_corpus() {
    let program = program();
    for function in &program.functions {
        let execution = FunctionExecutionId::Monomorphic(function.id.clone());
        let mut scope = validation_scope(function);
        let mut old_scope = scope.clone();
        let mut validator = HirValidator::new(&program).unwrap();
        let mut old_validator = validator.clone();
        let effects = function.effects.iter().cloned().collect();
        let old = old_validator.validate_expr_iterative_owned_oracle(
            &execution,
            &function.body,
            &mut old_scope,
            "body",
            true,
            Some(&effects),
        );
        let current = validator.validate_expr_iterative(
            &execution,
            &function.body,
            &mut scope,
            "body",
            true,
            Some(&effects),
        );
        HirValidator::assert_validation_oracle(
            &current,
            &old,
            &validator,
            &old_validator,
            &scope,
            &old_scope,
            function.id.as_str(),
        );
        HirValidator::assert_scope_auxiliary_oracle(&validator, &old_validator);
        current.unwrap();
    }
}

// Ownership agreement fixtures for #3027, #3033 and #3048.
const PINS: &str = r#"
module test.validator_oracle_pins;
permit { process.stdin.read, fs.read }

@id("token.type")
resource Token { @id("token.drop") drop trivial; }

@id("token.consume")
fn consume(token: own Token) -> i64 { 1 }

@id("token.consume_bool")
fn consume_bool(token: own Token) -> bool { true }

@id("pin.assigned_move")
fn assigned_move(token: own Token) -> i64 {
    let mut total = 0;
    total = total + consume(token);
    total
}

@id("pin.scalar_move")
fn scalar_move(n: i64, token: own Token) -> i64 {
    let spent = consume(token);
    match n { 0 => spent, _ => spent, }
}

@id("pin.renew_vector")
fn renew_vector(text: string) -> usize {
    let mut items = vec_with_capacity<string>(1usize);
    items = vec_push<string>(items, text);
    vec_len<string>(items)
}

@id("pin.scalar_guard")
fn scalar_guard(n: i64, token: own Token) -> i64 {
    let spent = consume_bool(token);
    match n { 0 if spent => 1, _ => 0, }
}

@id("pin.host_command")
fn host_command() -> bool uses { process.stdin.read } {
    let mut reader = stdin_stream_open();
    reader = stdin_stream_next(reader);
    stdin_stream_eof(reader)
}

@id("pin.takev")
fn takev(v: own Vec<string>) -> usize { vec_len<string>(v) }

@id("pin.compared_view")
fn compared_view(names: own Vec<string>, spare: own Vec<string>, others: own Vec<string>) -> bool { names[0] == others[takev(spare)] }

@id("pin.takeim")
fn takeim(m: own Map<i64, i64>) -> i64 { i64_from_usize(map_len<i64, i64>(m)) }

@id("pin.lent_map")
fn lent_map(m: own Map<i64, i64>, spare: own Map<i64, i64>) -> i64 { map_get_or<i64, i64>(m, takeim(spare), 7) }

@id("pin.takeb")
fn takeb(b: own Bytes) -> usize { byte_len(bytes_as_slice(b)) }

@id("pin.host_view")
fn host_view(path: own Bytes, spare: own Bytes) -> usize uses { fs.read } { file_stat(bytes_as_slice(path), takeb(spare)) }

@id("app.main")
fn main() -> i64 { 0 }
"#;

fn pins() -> ResolvedProgram {
    hir::resolve(&parse(PINS, Path::new("validator-oracle-pins.spx")).unwrap()).unwrap()
}

/// One function body through the three validator copies, which must agree and
/// accept; the scope of the parameters afterwards.
fn validate_body_agreeing(
    program: &ResolvedProgram,
    function_id: &str,
) -> BTreeMap<String, Availability> {
    let function = &program.functions[function_index(program, function_id)];
    let execution = FunctionExecutionId::Monomorphic(function.id.clone());
    let mut scope = validation_scope(function);
    let mut recursive_scope = scope.clone();
    let mut owned_scope = scope.clone();
    let mut validator = HirValidator::new(program).unwrap();
    let mut recursive_validator = validator.clone();
    let mut owned_validator = validator.clone();
    let allowed_effects = function.effects.iter().cloned().collect();
    let recursive = recursive_validator.validate_expr_recursive_reference(
        &execution,
        &function.body,
        &mut recursive_scope,
        "body",
        true,
        Some(&allowed_effects),
    );
    let iterative = validator.validate_expr_iterative(
        &execution,
        &function.body,
        &mut scope,
        "body",
        true,
        Some(&allowed_effects),
    );
    HirValidator::assert_validation_oracle(
        &iterative,
        &recursive,
        &validator,
        &recursive_validator,
        &scope,
        &recursive_scope,
        function_id,
    );
    let owned = owned_validator.validate_expr_iterative_owned_oracle(
        &execution,
        &function.body,
        &mut owned_scope,
        "body",
        true,
        Some(&allowed_effects),
    );
    HirValidator::assert_validation_oracle(
        &iterative,
        &owned,
        &validator,
        &owned_validator,
        &scope,
        &owned_scope,
        function_id,
    );
    iterative.unwrap();
    function
        .params
        .iter()
        .map(|param| {
            (
                param.name.clone(),
                scope.get(&param.id).unwrap().availability,
            )
        })
        .collect()
}

/// A call inside an assigned value gives its argument away in every copy: the
/// checkpoint validator used to go on from the scope before the value.
#[test]
fn validator_copies_keep_a_move_inside_an_assigned_value() {
    let scope = validate_body_agreeing(&pins(), "pin.assigned_move");
    assert_eq!(scope["token"], Availability::Moved);
}

/// The arm scopes must feed the surrounding scope even for a Copy scrutinee.
#[test]
fn validator_copies_join_scalar_arm_moves() {
    // Resolve a legal program first. The cleanup planner separately forbids
    // liveness changes in refutable source matches. Move the resolved call
    // into each arm here to exercise the validators before cleanup planning.
    let mut program = pins();
    let index = function_index(&program, "pin.scalar_move");
    let function = &mut program.functions[index];
    let execution = FunctionExecutionId::Monomorphic(function.id.clone());
    let ResolvedExprKind::Block { statements, tail } = &mut function.body.kind else {
        unreachable!()
    };
    let ResolvedStatement::Let { value, .. } = statements.remove(0) else {
        unreachable!()
    };
    let ResolvedExprKind::Match { arms, .. } = &mut tail.kind else {
        unreachable!()
    };
    assert_eq!(arms.len(), 2);
    for (i, arm) in arms.iter_mut().enumerate() {
        let path = format!("body.tail.arm.{i}.value");
        arm.value = value.clone();
        arm.value.id = ExpressionId::new(&execution, &path);
        let ResolvedExprKind::Call { args, .. } = &mut arm.value.kind else {
            unreachable!()
        };
        args[0].id = ExpressionId::new(&execution, &format!("{path}.arg.0"));
    }
    let scope = validate_body_agreeing(&program, "pin.scalar_move");
    assert_eq!(scope["token"], Availability::Moved);
    assert_eq!(scope["n"], Availability::Available);
}

/// Reading the new vector must succeed. The text passed to the same call
/// remains moved, so restoring the entire pre-assignment scope would fail.
#[test]
fn validator_copies_renew_only_the_vector_target() {
    let scope = validate_body_agreeing(&pins(), "pin.renew_vector");
    assert_eq!(scope["text"], Availability::Moved);
}

/// `reader = stdin_stream_next(reader)`: the host command takes its reader and
/// the assignment reopens it, in every copy.
#[test]
fn validator_copies_agree_on_a_host_command_that_takes_its_owner() {
    let program = pins();
    let function = &program.functions[function_index(&program, "pin.host_command")];
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        unreachable!()
    };
    let ResolvedStatement::Assign { value, .. } = &statements[1] else {
        unreachable!()
    };
    let ResolvedExprKind::HostCommandCall(call) = &value.kind else {
        unreachable!()
    };
    assert_eq!(
        call.operation,
        ResolvedHostCommandOperation::StdinStreamNext
    );
    assert_eq!(call.args[0].ownership, OwnershipMode::Own);
    // reopen_reader requires the argument to have been moved exactly once.
    validate_body_agreeing(&program, "pin.host_command");
}

/// A scalar guard that consumes an owner of outside is refused by every copy.
/// The source verifier refuses the source form, so the guard is put in place
/// here: the call that binds `spent` becomes the guard of the first arm.
#[test]
fn validator_copies_refuse_a_scalar_guard_that_consumes_an_owner() {
    let mut hostile = pins();
    let index = function_index(&hostile, "pin.scalar_guard");
    let execution = FunctionExecutionId::Monomorphic(hostile.functions[index].id.clone());
    let ResolvedExprKind::Block { statements, tail } = &mut hostile.functions[index].body.kind
    else {
        unreachable!()
    };
    let ResolvedStatement::Let { value, .. } = &mut statements[0] else {
        unreachable!("fixture statement is a let")
    };
    let mut call = value.clone();
    value.kind = ResolvedExprKind::Bool(true);
    let ResolvedExprKind::Match { arms, .. } = &mut tail.kind else {
        unreachable!()
    };
    call.id = ExpressionId::new(&execution, "body.tail.arm.0.guard");
    let ResolvedExprKind::Call { args, .. } = &mut call.kind else {
        unreachable!("fixture let value is a call")
    };
    args[0].id = ExpressionId::new(&execution, "body.tail.arm.0.guard.arg.0");
    arms[0].guard = Some(Box::new(call));
    let expression = hostile.functions[index].body.clone();
    let scope = validate_expression_hostile(&hostile, "pin.scalar_guard", &expression, "body");
    assert_eq!(scope["token"], Availability::Available);
}

/// A view that is compared is read after the right operand has run, so every
/// copy refuses a right operand that moves the owner of that view. The source
/// verifier refuses the source form, so the taking call is pointed at `names`
/// here: the argument of `takev` becomes the vector the left operand reads.
#[test]
fn validator_copies_refuse_a_right_operand_that_moves_a_compared_view_owner() {
    validate_body_agreeing(&pins(), "pin.compared_view");
    let mut hostile = pins();
    let index = function_index(&hostile, "pin.compared_view");
    let ResolvedExprKind::Block { tail, .. } = &mut hostile.functions[index].body.kind else {
        unreachable!()
    };
    let ResolvedExprKind::Binary { left, right, .. } = &mut tail.kind else {
        unreachable!("fixture tail is a comparison")
    };
    let ResolvedExprKind::Call { args: read, .. } = &left.kind else {
        unreachable!("fixture left operand reads a slot")
    };
    let ResolvedExprKind::Place(viewed) = &read[0].kind else {
        unreachable!("fixture slot owner is a place")
    };
    let ResolvedExprKind::Call { args: slot, .. } = &mut right.kind else {
        unreachable!("fixture right operand reads a slot")
    };
    let ResolvedExprKind::Call { args: taken, .. } = &mut slot[1].kind else {
        unreachable!("fixture index is a call")
    };
    let ResolvedExprKind::Place(taken) = &mut taken[0].kind else {
        unreachable!("fixture argument is a place")
    };
    taken.root = viewed.root.clone();
    let expression = &hostile.functions[index].body;
    let ResolvedExprKind::Block { tail, .. } = &expression.kind else {
        unreachable!()
    };
    let scope = validate_expression_hostile(&hostile, "pin.compared_view", tail, "body.tail");
    assert_eq!(scope["names"], Availability::Moved);
    // The failed block discards its child scope, including the move.
    let outer = validate_expression_hostile(&hostile, "pin.compared_view", expression, "body");
    assert_eq!(outer["names"], Availability::Available);
}

/// A built-in reads a lent map after its arguments have run, so every copy
/// refuses a later argument that moves that map. The source verifier refuses
/// the source form, so the taking call is pointed at `m` here: the argument of
/// `takeim` becomes the map the lookup reads.
#[test]
fn validator_copies_refuse_an_argument_that_moves_a_lent_map() {
    validate_body_agreeing(&pins(), "pin.lent_map");
    let mut hostile = pins();
    let index = function_index(&hostile, "pin.lent_map");
    let ResolvedExprKind::Block { tail, .. } = &mut hostile.functions[index].body.kind else {
        unreachable!()
    };
    let ResolvedExprKind::Call { args, .. } = &mut tail.kind else {
        unreachable!("fixture tail is a lookup")
    };
    let (read, rest) = args.split_at_mut(1);
    let ResolvedExprKind::Place(lent) = &read[0].kind else {
        unreachable!("fixture map is a place")
    };
    let ResolvedExprKind::Call { args: taken, .. } = &mut rest[0].kind else {
        unreachable!("fixture key is a call")
    };
    let ResolvedExprKind::Place(taken) = &mut taken[0].kind else {
        unreachable!("fixture argument is a place")
    };
    taken.root = lent.root.clone();
    let expression = &hostile.functions[index].body;
    let ResolvedExprKind::Block { tail, .. } = &expression.kind else {
        unreachable!()
    };
    let scope = validate_expression_hostile(&hostile, "pin.lent_map", tail, "body.tail");
    assert_eq!(scope["m"], Availability::Moved);
    // The failed block discards its child scope, including the move.
    let outer = validate_expression_hostile(&hostile, "pin.lent_map", expression, "body");
    assert_eq!(outer["m"], Availability::Available);
}

/// `file_stat(bytes_as_slice(path), takeb(path))`: the host operation reads
/// the view after the length argument has moved its owner. The source
/// verifier refuses the source form, so the taker's argument is retargeted
/// here; every copy refuses it.
#[test]
fn validator_copies_refuse_an_argument_that_moves_the_owner_of_a_host_view() {
    validate_body_agreeing(&pins(), "pin.host_view");
    let mut hostile = pins();
    let index = function_index(&hostile, "pin.host_view");
    let ResolvedExprKind::Block { tail, .. } = &mut hostile.functions[index].body.kind else {
        unreachable!()
    };
    let ResolvedExprKind::HostCommandCall(call) = &mut tail.kind else {
        unreachable!("fixture tail is a host command")
    };
    let (read, rest) = call.args.split_at_mut(1);
    let ResolvedExprKind::BorrowPlace { place: viewed, .. } = &read[0].kind else {
        unreachable!("fixture path is a view of a place")
    };
    let ResolvedExprKind::Call { args: taken, .. } = &mut rest[0].kind else {
        unreachable!("fixture length is a call")
    };
    let ResolvedExprKind::Place(taken) = &mut taken[0].kind else {
        unreachable!("fixture argument is a place")
    };
    taken.root = viewed.root.clone();
    let expression = &hostile.functions[index].body;
    let ResolvedExprKind::Block { tail, .. } = &expression.kind else {
        unreachable!()
    };
    let scope = validate_expression_hostile(&hostile, "pin.host_view", tail, "body.tail");
    assert_eq!(scope["path"], Availability::Moved);
    // The failed block discards its child scope, including the move.
    let outer = validate_expression_hostile(&hostile, "pin.host_view", expression, "body");
    assert_eq!(outer["path"], Availability::Available);
}
