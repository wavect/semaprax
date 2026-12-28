use super::*;
use std::path::Path;

fn source_diagnostics(source: &str) -> Vec<Diagnostic> {
    let program = crate::parse(source, Path::new("borrowed-bytes-call-source-v1.spx"))
        .expect("fixture parses");
    verify(&program)
}

#[test]
fn reserved_result_local_has_a_stable_rename_hint_and_oracle_parity() {
    for preceding in ["", "let seed = 0; "] {
        let source = format!(
            "module test.reserved_result;\n@id(\"app.main\") fn main() -> i64 ensures true {{ {preceding}let result = 3; result }}\n"
        );
        let diagnostics = source_diagnostics(&source);
        assert_eq!(
            diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code)
                .collect::<Vec<_>>(),
            ["SPX-S109", "SPX-T201"]
        );
        assert_eq!(
            diagnostics[0].message,
            "`result` is reserved and cannot name a local binding"
        );
        assert_eq!(
            diagnostics[1].message,
            "`result` is only available in postconditions"
        );
        for (diagnostic, start) in diagnostics.iter().zip([
            source.find("result =").unwrap(),
            source.rfind("result").unwrap(),
        ]) {
            let span = diagnostic.span.expect("diagnostic remains source-bound");
            assert_eq!((span.start, span.end), (start, start + "result".len()));
            assert_eq!(diagnostic.help.as_deref(), Some(hints::RESULT_NAME_HELP));
        }
        compare_scalar_body(&source);
        let repaired = source.replace("result", "outcome");
        assert!(source_diagnostics(&repaired).is_empty());
        compare_scalar_body(&repaired);
    }
    let postcondition = "module test.result_postcondition;\n@id(\"app.main\") fn main() -> i64 ensures result == 3 { let outcome = 3; outcome }\n";
    assert!(source_diagnostics(postcondition).is_empty());
}

#[test]
fn monomorphic_borrowed_bytes_calls_admit_named_and_direct_owned_field_places() {
    let source = r#"
module test.borrowed_bytes_call_source;
@id("packet.type") record Packet {
  @id("packet.payload") payload: Bytes,
  @id("packet.sibling") sibling: Bytes,
}
@id("packet.measure") fn measure(value: borrow Bytes) -> usize {
  byte_len(bytes_as_slice(value))
}
@id("packet.pair") fn pair(value: borrow Bytes, sibling: own Bytes) -> usize {
  byte_len(bytes_as_slice(value))
}
@id("packet.forward") fn forward(value: borrow Bytes) -> usize { measure(value) }
@id("packet.field") fn field(packet: own Packet) -> usize { measure(packet.payload) }
@id("packet.sibling-call") fn sibling(packet: own Packet) -> usize {
  pair(packet.payload, packet.sibling)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let diagnostics = source_diagnostics(source);
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
}

#[test]
fn later_direct_or_nested_parent_transfer_overlapping_a_borrowed_field_is_t265() {
    let cases = [
        r#"
module test.borrowed_bytes_call_overlap;
@id("packet.type") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.consume") fn consume(value: borrow Bytes, packet: own Packet) -> usize { 0usize }
@id("packet.invalid") fn invalid(packet: own Packet) -> usize {
  consume(packet.payload, packet)
}
@id("app.main") fn main() -> i64 { 0 }
"#,
        r#"
module test.borrowed_bytes_call_nested_overlap;
@id("packet.type") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.take") fn take(packet: own Packet) -> Packet { packet }
@id("packet.consume") fn consume(value: borrow Bytes, packet: own Packet) -> usize { 0usize }
@id("packet.invalid") fn invalid(packet: own Packet) -> usize {
  consume(packet.payload, take(packet))
}
@id("app.main") fn main() -> i64 { 0 }
"#,
    ];
    for source in cases {
        let diagnostics = source_diagnostics(source);
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-T265"),
            "{diagnostics:#?}"
        );
    }
}

#[test]
fn borrowed_bytes_call_rejects_temporary_borrowed_root_and_generic_projection() {
    let cases = [
        r#"
module test.borrowed_bytes_call_temporary;
@id("packet.type") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.make") fn make(value: own Bytes) -> Packet { Packet { payload: value } }
@id("packet.measure") fn measure(value: borrow Bytes) -> usize { 0usize }
@id("packet.invalid") fn invalid(value: own Bytes) -> usize { measure(make(value).payload) }
@id("app.main") fn main() -> i64 { 0 }
"#,
        r#"
module test.borrowed_bytes_call_borrowed_root;
@id("packet.type") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.measure") fn measure(value: borrow Bytes) -> usize { 0usize }
@id("packet.invalid") fn invalid(packet: borrow Packet) -> usize { measure(packet.payload) }
@id("app.main") fn main() -> i64 { 0 }
"#,
        r#"
module test.borrowed_bytes_call_generic;
@id("packet.type") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.measure") fn measure<T>(value: borrow Bytes, marker: T) -> T { marker }
@id("packet.invalid") fn invalid(packet: own Packet) -> i64 { measure<i64>(packet.payload, 0) }
@id("app.main") fn main() -> i64 { 0 }
"#,
        r#"
module test.borrowed_bytes_call_generic_named;
@id("packet.measure") fn measure<T>(value: borrow Bytes, marker: T) -> T { marker }
@id("packet.invalid") fn invalid(value: own Bytes) -> i64 { measure<i64>(value, 0) }
@id("app.main") fn main() -> i64 { 0 }
"#,
    ];
    for source in cases {
        let diagnostics = source_diagnostics(source);
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-T266"),
            "{diagnostics:#?}"
        );
    }
}

#[test]
fn byte_parameters_retain_the_closed_own_or_monomorphic_borrow_modes() {
    for (label, mode) in [("value", ""), ("shared", "shared ")] {
        let source = format!(
            r#"
module test.borrowed_bytes_parameter_mode;
@id("packet.invalid") fn invalid(value: {mode}Bytes) -> usize {{ 0usize }}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
        );
        let diagnostics = source_diagnostics(&source);
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-T263"),
            "{label}: {diagnostics:#?}"
        );
    }
}

#[allow(clippy::type_complexity)]
fn diagnostics_key(
    diagnostics: &[Diagnostic],
) -> Vec<(
    &'static str,
    crate::diagnostic::Severity,
    &str,
    Option<&str>,
    Option<Span>,
    Option<&str>,
)> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code,
                diagnostic.severity,
                diagnostic.message.as_ref(),
                diagnostic.path.as_deref(),
                diagnostic.span,
                diagnostic.help.as_deref(),
            )
        })
        .collect()
}

fn compare_scalar_receivers(source: &str, intentional: bool) {
    compare_receivers(source, intentional, None);
}

fn compare_receivers(source: &str, intentional: bool, member_hint: Option<(&str, &str)>) {
    let program = crate::parse(source, Path::new("iterative-verifier.spx")).unwrap();
    let current = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .unwrap();
    let expression = match &current.body.kind {
        ExprKind::Block { statements, tail } if statements.is_empty() => tail.as_ref(),
        _ => &current.body,
    };
    let function_cells = crate::source_verify::capacity::source_capacity_functions(&program);
    let functions = function_cells
        .iter()
        .take(program.functions.len())
        .map(|(_, function)| (function.name(), function))
        .collect::<crate::source_verify::function_map::FunctionMap<'_>>();
    let types = TypeTable::new(&program);
    let mut oracle_scope = HashMap::new();
    for parameter in &current.params {
        oracle_scope.insert(
            parameter.name.clone(),
            Binding {
                contract_local: false,
                traversal_row: None,
                ty: parameter.ty.clone(),
                mode: parameter.mode,
                availability: Availability::Available,
                moved_places: HashMap::new(),
                definitely_partial: HashSet::new(),
                native_unit_discard: false,
                mutable: false,
                active_loans: BTreeSet::new(),
                borrow_origin: None,
            },
        );
    }
    let iterative_scope = oracle_scope.clone();
    let live_entry_scope = iterative_scope.clone();
    let mut oracle_diagnostics = Vec::new();
    let oracle = check_expr(
        &program,
        current,
        expression,
        &mut oracle_scope,
        &functions,
        &types,
        None,
        true,
        &mut oracle_diagnostics,
    );
    let mut iterative_diagnostics = Vec::new();
    let mut iterative = IterativeVerifier::new(
        &program,
        functions
            .get(current.name.as_str())
            .expect("frozen current declaration cell"),
        iterative_scope,
        &functions,
        &types,
        None,
        true,
        &mut iterative_diagnostics,
    );
    iterative.operators_before_799 = true;
    let actual = iterative.run(expression).unwrap();
    assert_eq!(
        oracle
            .as_ref()
            .map(|value| (&value.ty, value.mode, value.native_unit)),
        actual
            .as_ref()
            .map(|value| (&value.ty, value.mode, value.native_unit))
    );
    assert_eq!(oracle_scope.len(), iterative.scopes[0].bindings.len());
    for (name, expected) in oracle_scope {
        let actual = &iterative.scopes[0].bindings[&name];
        assert_eq!(expected.ty, actual.ty);
        assert_eq!(expected.mode, actual.mode);
        assert_eq!(expected.availability, actual.availability);
        assert_eq!(expected.moved_places, actual.moved_places);
        assert_eq!(expected.definitely_partial, actual.definitely_partial);
        assert_eq!(expected.native_unit_discard, actual.native_unit_discard);
    }
    let saved_bindings = iterative.scopes[0].bindings.clone();
    drop(iterative);
    let mut live_diagnostics = Vec::new();
    let mut live = IterativeVerifier::new(
        &program,
        functions
            .get(current.name.as_str())
            .expect("frozen current declaration cell"),
        live_entry_scope,
        &functions,
        &types,
        None,
        true,
        &mut live_diagnostics,
    );
    let live_value = live.run(expression).unwrap();
    // Success keeps the complete original value; error-only type withdrawal
    // is separately pinned against the complete saved receiver in operators_799.
    if iterative_diagnostics.is_empty() {
        assert_eq!(
            actual
                .as_ref()
                .map(|value| (&value.ty, value.mode, value.native_unit)),
            live_value
                .as_ref()
                .map(|value| (&value.ty, value.mode, value.native_unit))
        );
        assert_eq!(saved_bindings.len(), live.scopes[0].bindings.len());
        for (name, expected) in &saved_bindings {
            let actual = &live.scopes[0].bindings[name];
            assert_eq!(expected.ty, actual.ty);
            assert_eq!(expected.mode, actual.mode);
            assert_eq!(expected.availability, actual.availability);
            assert_eq!(expected.moved_places, actual.moved_places);
            assert_eq!(expected.definitely_partial, actual.definitely_partial);
            assert_eq!(expected.native_unit_discard, actual.native_unit_discard);
        }
    }
    drop(live);
    if let Some((code, help)) = member_hint {
        // The saved pre-799 receiver predates spelling advice. Pin its
        // complete primary diagnostic and the only intentional addition.
        assert!(!intentional);
        if code == "SPX-M104" {
            // As in intentional_wrong_field, the recursive oracle also
            // diagnoses reading the rejected binding. Pin all three paths.
            let diagnostic = |code: &'static str, message: &str, start: usize, end: usize| {
                Diagnostic::error(
                    code,
                    message,
                    Span {
                        start,
                        end,
                        line: 1,
                        column: start + 1,
                    },
                )
                .at_path("iterative-verifier.spx")
            };
            let wrong = diagnostic(
                "SPX-M104",
                "unknown or duplicate pattern field `widht` in `Choice::Box`",
                102,
                110,
            );
            let missing = diagnostic(
                "SPX-M104",
                "pattern `Choice::Box` is missing payload field `width`",
                88,
                112,
            );
            let read = diagnostic("SPX-T202", "unknown value `x` in `main`", 116, 117);
            assert_eq!(iterative_diagnostics, [wrong.clone(), missing.clone()]);
            let advised = wrong.with_help(help);
            assert_eq!(live_diagnostics, [advised.clone(), missing.clone()]);
            assert_eq!(oracle_diagnostics, [advised, missing, read]);
            return;
        }
        assert_eq!(live_diagnostics, oracle_diagnostics, "{source}");
        let mut expected = iterative_diagnostics;
        let mut matching = expected.iter_mut().filter(|d| d.code == code);
        let primary = matching.next().expect("expected failed member lookup");
        assert!(matching.next().is_none());
        assert_eq!(primary.help, None, "{source}");
        primary.help = Some(help.to_owned());
        assert_eq!(live_diagnostics, expected, "{source}");
        return;
    }
    assert_eq!(live_diagnostics, iterative_diagnostics);

    if intentional {
        // Only the exact pinned wrong-field fixture reaches this branch; it
        // asserts full old/current diagnostics instead of equality.
        crate::source_verify::recovery_tests::intentional_wrong_field::assert_scalar(
            source,
            &oracle_diagnostics,
            &iterative_diagnostics,
        );
    } else {
        assert_eq!(
            diagnostics_key(&oracle_diagnostics),
            diagnostics_key(&iterative_diagnostics)
        );
    }
}

fn compare_scalar_body(source: &str) {
    compare_scalar_receivers(source, false);
}

#[test]
fn generic_inference_v2_frame_machine_matches_recursive_oracle() {
    let prefix =
        "module t; fn first<T,U>(a:T,b:U)->T{a} fn identity<T>(v:T)->T{v} fn declared()->i64{7} ";
    for body in [
        "fn main()->i64{first(declared()+1,!false)}",
        "fn main()->i64{identity(if true {declared()} else {0})}",
        "fn main()->i64{identity(identity<i64>(1))}",
        "fn main()->i64{identity(identity(1))}",
        "fn main()->i64{first(1,true)+identity(false)}",
    ] {
        compare_scalar_body(&format!("{prefix}{body}"));
    }
}

#[test]
fn scalar_frame_machine_matches_recursive_oracle() {
    compare_scalar_body(
        "module t; fn main() -> i64 { let text = \"x\"; let first = string_concat(text, \"y\"); string_len(text) }",
    );
    compare_scalar_body(
        "module t; fn main(flag: bool) -> i64 { let text = \"x\"; let result = if flag { let joined = string_concat(text, \"y\"); 1 } else { 0 }; string_len(text) + result }",
    );
    compare_scalar_body(
        "module t; fn main() -> i64 { let values = vec_with_capacity<i64>(1usize); for item in values { let seen = item; 0usize } 0 }",
    );
    compare_scalar_body("module t; fn main() -> i64 { -(1 + true) }");
    compare_scalar_body("module t; fn main() -> bool { missing_left == missing_right }");
    compare_scalar_body("module t; fn main(flag: bool) -> bool { flag && missing }");
    compare_scalar_body("module t; fn main(flag: bool) -> i64 { if flag { 1 } else { true } }");
    compare_scalar_body(
            "module t; fn main(flag: bool) -> i64 { if missing_condition { missing_then } else { missing_else } }",
        );
    compare_scalar_body(
            "module t; fn main(flag: bool) -> i64 { let value = 1 + true; let value = missing; if flag { value } else { missing_tail } }",
        );
    compare_scalar_body(
        "module t; fn zero() -> i64 { 0 } fn main() -> i64 { zero(missing_a, missing_b) }",
    );
    compare_scalar_body(
            "module t; fn one(value: i64) -> i64 { value } fn main() -> i64 { one(true) + one(missing) }",
        );
    compare_scalar_body(
            "module t; fn identity<T>(value: T) -> T { value } fn main() -> i64 { identity<i64>(1) + identity<bool>(true) }",
        );
    compare_scalar_body(
            "module t; @id(\"t.host\") interface Host permits {  } { @id(\"t.host.ping\") import rust fn ping(value: i64) -> unit effects {  } failure infallible; } fn main() -> i64 { let acknowledged = ping(1); let copied = acknowledged; 1 }",
        );
    compare_scalar_body(
            "module t; @id(\"t.buffer\") resource Buffer { @id(\"t.buffer.drop\") drop trivial; } fn inspect(value: borrow Buffer) -> i64 { 1 } fn consume(value: own Buffer) -> i64 { 1 } fn main(buffer: own Buffer) -> i64 { let first = consume(buffer) + missing; inspect(buffer) }",
        );
    compare_scalar_body(
            "module t; @id(\"t.buffer\") resource Buffer { @id(\"t.buffer.drop\") drop trivial; } fn inspect(value: borrow Buffer) -> i64 { 1 } fn consume(value: own Buffer) -> bool { true } fn main(buffer: own Buffer, left: bool, right: bool) -> i64 { let selected = left && (right && consume(buffer)); inspect(buffer) }",
        );
    compare_scalar_body(
            "module t; @id(\"t.pair\") record Pair { @id(\"t.pair.x\") x: i64, @id(\"t.pair.y\") y: i64, } fn main() -> Pair { Pair { missing: missing_rhs, x: true, x: missing_duplicate } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.pair\") record Pair { @id(\"t.pair.x\") x: i64, @id(\"t.pair.y\") y: i64, } fn main() -> Pair { let pair = Pair { x: 1, y: 2 }; pair with { missing: missing_rhs, x: true, x: missing_duplicate } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.choice\") variant Choice { @id(\"t.choice.none\") None, @id(\"t.choice.value\") Value { @id(\"t.choice.value.v\") value: i64, }, } fn main(choice: Choice) -> i64 { match choice { Choice::Value { value: item } => item, Choice::None {} => 0, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.choice\") variant Choice { @id(\"t.choice.none\") None, @id(\"t.choice.value\") Value { @id(\"t.choice.value.v\") value: i64, }, } fn main(choice: Choice) -> i64 { match choice { Choice::Value { missing: binding } => missing_arm, _ => true, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.choice\") variant Choice { @id(\"t.choice.value\") Value { @id(\"t.choice.value.v\") value: i64, }, } fn main() -> Choice { Choice::Value { missing: missing_rhs, value: true, value: missing_duplicate } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.pair\") record Pair { @id(\"t.pair.x\") x: i64, } fn main(pair: Pair) -> i64 { match pair { Pair { x } => x, _ => missing_unreachable, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.inner\") record Inner { @id(\"t.inner.value\") value: i64, @id(\"t.inner.flag\") flag: bool, } @id(\"t.outer\") record Outer { @id(\"t.outer.inner\") inner: Inner, @id(\"t.outer.other\") other: i64, } fn main(input: Outer) -> i64 { match input { Outer { inner: Inner { value: item, missing: skipped, value: duplicate }, other: item } => missing_arm, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.pair\") record Pair { @id(\"t.pair.x\") x: i64, } fn main(pair: Pair) -> i64 { pair.x }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { Shape::Dot {} | Shape::Empty {} => 0, Shape::Square { side: s } => s, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { Shape::Square { side: s } => s, Shape::Empty {} | Shape::Dot {} => 0, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { Shape::Dot {} | Shape::Square { side: s } => s, Shape::Empty {} => 1, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { Shape::Dot {} | Shape::Dot {} => 0, _ => 1, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { Shape::Dot {} | Shape::Empty {} => 0, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(shape: Shape) -> i64 { match shape { _ => 1, Shape::Dot {} | Shape::Emty {} => 0, } }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(left: Shape, right: Shape) -> bool { left == right }",
        );
    compare_scalar_body(
            "module t; @id(\"t.shape\") variant Shape { @id(\"t.shape.dot\") Dot, @id(\"t.shape.empty\") Empty, @id(\"t.shape.square\") Square { @id(\"t.shape.square.side\") side: i64, }, } fn main(left: Shape) -> bool { left != Shape::Dot {} }",
        );
    compare_scalar_body(
            "module t; @id(\"t.status\") variant Status { @id(\"t.status.todo\") Todo, @id(\"t.status.done\") Done, } fn main(left: Status, right: Status) -> bool { left == right && left != Status::Done {} }",
        );
    compare_scalar_body(
            "module t; @id(\"t.status\") variant Status { @id(\"t.status.todo\") Todo, @id(\"t.status.done\") Done, } fn main(left: Status) -> bool { left == 1 }",
        );
    compare_scalar_body("module t; fn main() -> i64 { missing.field }");
    compare_scalar_body("module t; fn main() -> i64 { missing? }");
}

#[test]
fn wide_scalar_blocks_and_record_literals_verify_without_quadratic_rescans() {
    use std::fmt::Write as _;

    let mut statements = String::from(
        "module test.wide_scalars;\n@id(\"work.main\") fn main() -> i64 {\nlet v0 = 0;\n",
    );
    for index in 1..1_000 {
        writeln!(statements, "let v{index} = v{} + 1;", index - 1).unwrap();
    }
    statements.push_str("v999\n}\n");
    assert!(source_diagnostics(&statements).is_empty());

    let mut record = String::from("module test.wide_record;\n@id(\"work.wide\") record Wide {\n");
    for index in 0..1_000 {
        writeln!(record, "@id(\"work.wide.f{index}\") f{index}: i64,").unwrap();
    }
    record.push_str("}\n@id(\"work.main\") fn main() -> i64 {\nlet value = Wide { ");
    for index in 0..1_000 {
        write!(record, "f{index}: {index}, ").unwrap();
    }
    record.push_str("};\nvalue.f0\n}\n");
    assert!(source_diagnostics(&record).is_empty());
}

#[test]
fn byte_capacity_reclaims_shallow_wide_sibling_scopes_at_last_continuation() {
    let mut program = crate::parse(
            "module capacity.scope_peak; @id(\"capacity.scope_peak.wide\") fn wide() -> i64 { 0 } @id(\"capacity.scope_peak.main\") fn main() -> i64 { 0 }",
            Path::new("capacity-scope-peak.spx"),
        )
        .unwrap();
    let span = Span::default();
    let wide = program
        .functions
        .iter_mut()
        .find(|function| function.name == "wide")
        .unwrap();
    wide.params.extend((0..256).map(|index| Param {
        name: format!("root_{index}"),
        mode: ParamMode::Value,
        ty: Type::I64,
        span,
    }));
    let statements = (0..256)
        .map(|_| Statement::Unsafe {
            audit: "scope-peak".to_owned(),
            audit_span: span,
            body: Box::new(Expr {
                kind: ExprKind::If {
                    condition: Box::new(Expr {
                        kind: ExprKind::Bool(true),
                        span,
                    }),
                    then_branch: Box::new(Expr {
                        kind: ExprKind::Int(1),
                        span,
                    }),
                    else_branch: Box::new(Expr {
                        kind: ExprKind::Int(2),
                        span,
                    }),
                },
                span,
            }),
            span,
        })
        .collect();
    wide.body = Expr {
        kind: ExprKind::Block {
            statements,
            tail: Box::new(Expr {
                kind: ExprKind::Int(0),
                span,
            }),
        },
        span,
    };

    reset_source_capacity_scope_peak();
    verify_byte_data_capacity(&program, &TypeTable::new(&program)).unwrap();
    assert_eq!(source_capacity_scope_peak(), 2);
    assert_eq!(source_capacity_scope_live(), 0);
}

#[test]
fn transcript_match_arms_share_one_many_root_snapshot() {
    use crate::byte_data_capacity::TranscriptSource;

    let span = Span::default();
    let roots = (0..256)
        .map(|index| (format!("root_{index}"), TranscriptSource::Fixed(1)))
        .collect::<BTreeMap<_, _>>();
    let expression = Expr {
        kind: ExprKind::Match {
            mode: crate::ast::MatchMode::Value,
            scrutinee: Box::new(Expr {
                kind: ExprKind::Int(0),
                span,
            }),
            arms: (0..256)
                .map(|_| crate::ast::MatchArm {
                    pattern: MatchPattern::Wildcard { span },
                    guard: None,
                    value: Expr {
                        kind: ExprKind::Var("root_0".to_owned()),
                        span,
                    },
                    span,
                })
                .collect(),
        },
        span,
    };

    reset_source_transcript_scope_peak();
    assert_eq!(
        source_transcript_source_from_roots(&expression, &roots),
        TranscriptSource::Fixed(1)
    );
    assert_eq!(source_transcript_scope_peak(), 1);
    assert_eq!(source_transcript_scope_live(), 0);
    assert_eq!(source_transcript_owned_map_allocations(), 0);
    assert_eq!(source_transcript_frame_scratch_peak(), (2, 2));

    // Preserve the recursive oracle's authored-order early mismatch: an
    // owned block in every later arm must remain unvisited once the first
    // two sources disagree.
    let mismatch = Expr {
        kind: ExprKind::Match {
            mode: crate::ast::MatchMode::Value,
            scrutinee: Box::new(Expr {
                kind: ExprKind::Int(0),
                span,
            }),
            arms: (0..256)
                .map(|index| crate::ast::MatchArm {
                    pattern: MatchPattern::Wildcard { span },
                    guard: None,
                    value: match index {
                        0 => Expr {
                            kind: ExprKind::Var("root_0".to_owned()),
                            span,
                        },
                        1 => Expr {
                            kind: ExprKind::String("xx".to_owned()),
                            span,
                        },
                        _ => Expr {
                            kind: ExprKind::Block {
                                statements: Vec::new(),
                                tail: Box::new(Expr {
                                    kind: ExprKind::Var("root_0".to_owned()),
                                    span,
                                }),
                            },
                            span,
                        },
                    },
                    span,
                })
                .collect(),
        },
        span,
    };
    reset_source_transcript_scope_peak();
    assert_eq!(
        source_transcript_source_from_roots(&mismatch, &roots),
        TranscriptSource::Unknown
    );
    assert_eq!(source_transcript_scope_peak(), 1);
    assert_eq!(source_transcript_scope_live(), 0);
    assert_eq!(source_transcript_owned_map_allocations(), 0);
    assert_eq!(source_transcript_frame_scratch_peak(), (2, 2));
}

#[test]
fn byte_capacity_serializes_wide_match_arm_scratch_with_a_deep_type() {
    let mut program = crate::parse(
            "module capacity.match_scratch; @id(\"capacity.match_scratch.wide\") fn wide(value: i64) -> i64 { value } @id(\"capacity.match_scratch.main\") fn main() -> i64 { 0 }",
            Path::new("capacity-match-scratch.spx"),
        )
        .unwrap();
    let span = Span::default();
    let mut deep_type = Type::I64;
    for index in 0..512 {
        deep_type = Type::Named {
            name: format!("Deep{index}"),
            arguments: vec![deep_type],
        };
    }
    let expected_type_scratch = ast_type_owned_capacity(&deep_type.clone());
    let wide = program
        .functions
        .iter_mut()
        .find(|function| function.name == "wide")
        .unwrap();
    wide.params.push(Param {
        name: "deep".to_owned(),
        mode: ParamMode::Value,
        ty: deep_type,
        span,
    });
    wide.body = Expr {
        kind: ExprKind::Match {
            mode: crate::ast::MatchMode::Value,
            scrutinee: Box::new(Expr {
                kind: ExprKind::Var("deep".to_owned()),
                span,
            }),
            arms: (0..256)
                .map(|index| crate::ast::MatchArm {
                    pattern: MatchPattern::Wildcard { span },
                    guard: None,
                    value: Expr {
                        kind: ExprKind::Int(index),
                        span,
                    },
                    span,
                })
                .collect(),
        },
        span,
    };

    reset_source_capacity_scope_peak();
    verify_byte_data_capacity(&program, &TypeTable::new(&program)).unwrap();
    assert_eq!(source_capacity_scope_peak(), 2);
    assert_eq!(source_capacity_scope_live(), 0);
    assert_eq!(
        source_capacity_match_next_scratch_peak(),
        (
            1,
            "capacity.match_scratch.wide.body".len(),
            expected_type_scratch,
        )
    );
}

#[test]
fn transcript_many_let_var_queries_borrow_the_growing_root_map() {
    let mut program = crate::parse(
            "module capacity.transcript_borrow; @id(\"capacity.transcript_borrow.wide\") fn wide() -> i64 { 0 } @id(\"capacity.transcript_borrow.main\") fn main() -> i64 { 0 }",
            Path::new("capacity-transcript-borrow.spx"),
        )
        .unwrap();
    let span = Span::default();
    let wide = program
        .functions
        .iter_mut()
        .find(|function| function.name == "wide")
        .unwrap();
    wide.params.extend((0..256).map(|index| Param {
        name: format!("root_{index}"),
        mode: ParamMode::Value,
        ty: Type::I64,
        span,
    }));
    wide.body = Expr {
        kind: ExprKind::Block {
            statements: (0..256)
                .map(|index| Statement::Let {
                    syntax: crate::ast::LetSyntax::Authored,
                    name: format!("alias_{index}"),
                    name_span: span,
                    mutable: false,
                    declared: None,
                    value: Expr {
                        kind: ExprKind::Var(format!("root_{index}")),
                        span,
                    },
                    span,
                })
                .collect(),
            tail: Box::new(Expr {
                kind: ExprKind::Var("alias_255".to_owned()),
                span,
            }),
        },
        span,
    };

    reset_source_transcript_scope_peak();
    verify_byte_data_capacity(&program, &TypeTable::new(&program)).unwrap();
    assert_eq!(source_transcript_scope_peak(), 1);
    assert_eq!(source_transcript_scope_live(), 0);
    assert_eq!(source_transcript_owned_map_allocations(), 0);
    assert_eq!(source_transcript_frame_scratch_peak(), (1, 1));
}

#[test]
fn source_type_inference_mutates_one_owned_scope_for_many_inferred_lets() {
    let mut program = crate::parse(
            "module capacity.type_scope; @id(\"capacity.type_scope.wide\") fn wide() -> i64 { 0 } @id(\"capacity.type_scope.main\") fn main() -> i64 { 0 }",
            Path::new("capacity-type-scope.spx"),
        )
        .unwrap();
    let span = Span::default();
    let wide = program
        .functions
        .iter_mut()
        .find(|function| function.name == "wide")
        .unwrap();
    wide.params.extend((0..256).map(|index| Param {
        name: format!("root_{index}"),
        mode: ParamMode::Value,
        ty: Type::I64,
        span,
    }));
    wide.body = Expr {
        kind: ExprKind::Block {
            statements: (0..256)
                .map(|index| Statement::Let {
                    syntax: crate::ast::LetSyntax::Authored,
                    name: format!("alias_{index}"),
                    name_span: span,
                    mutable: false,
                    declared: None,
                    value: Expr {
                        kind: ExprKind::Var(format!("root_{index}")),
                        span,
                    },
                    span,
                })
                .collect(),
            tail: Box::new(Expr {
                kind: ExprKind::Var("alias_255".to_owned()),
                span,
            }),
        },
        span,
    };

    let wide = program
        .functions
        .iter()
        .find(|function| function.name == "wide")
        .unwrap();
    let types = TypeTable::new(&program);
    let capacity_cells = source_capacity_functions(&program);
    let ordinary = capacity_cells
        .iter()
        .filter_map(|(owner, function)| owner.is_none().then_some((function.name(), function)))
        .collect();
    let context = SourceCapacityContext {
        program: &program,
        types: &types,
        ordinary: &ordinary,
        enclosing_class: None,
        hidden_unread: false,
        fused: None,
    };
    let bindings = wide
        .params
        .iter()
        .map(|parameter| (parameter.name.clone(), parameter.ty.clone()))
        .collect::<BTreeMap<_, _>>();
    reset_source_capacity_scope_peak();
    assert_eq!(
        source_capacity_expr_type(&wide.body, &bindings, &context),
        Some(Type::I64)
    );
    assert_eq!(source_type_scope_copy_totals(), (1, 256));
}

#[test]
fn function_count_bound_rejects_before_per_function_capacity_projection() {
    let mut source = String::from("module capacity.many;\n\n");
    for index in 0..=crate::byte_data_capacity::MAX_FUNCTIONS {
        source.push_str(&format!(
            "@id(\"capacity.f{index}\")\nfn f{index}() -> i64\n{{\n    {index}\n}}\n\n"
        ));
    }
    source.push_str("@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n");
    let program = crate::parse(&source, Path::new("many.spx")).unwrap();
    let diagnostics = super::declaration::verify(&program);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "SPX-T270");
    assert_eq!(
        diagnostics[0].message,
        "module declares more than the admitted 4096 functions"
    );
    assert_eq!(diagnostics[0].span, Some(program.functions[4096].name_span));
    assert!(diagnostics[0].help.is_some());
}

#[test]
fn owned_string_loop_admission_matches_recursive_oracle() {
    // Body literals are admitted; allocating conditions retain the same T252
    // diagnostic in both verifiers, ahead of the admission scan. Reserved Len
    // parity has its own corpus below; other String operations remain outside
    // this recursive oracle's call profile.
    let prefix = "module t; @id(\"t.label\") fn label(value: i64) -> string { \"x\" } ";
    for body in [
        "fn main()->i64{let i=0; while i<1 { let t=\"y\"; 0 } 0}",
        "fn main()->i64{while \"a\"==\"b\" { 0 } 0}",
        "fn main()->i64{let i=0; while label(i)==\"x\" { 0 } 0}",
        "fn main()->i64{let i=0; while i<1 { let t=label(i); 0 } 0}",
    ] {
        compare_scalar_body(&format!("{prefix}{body}"));
    }
}

#[test]
fn named_string_length_conditions_match_recursive_oracle() {
    // The recursive oracle predates statement mutation and still rejects
    // Assign unconditionally. Keep this corpus in its non-mutating profile;
    // physical repeated reads and assignment execute in owned_string_loops_v1.
    for body in [
        "let text=\"é\"; let i=0; while i<2 && string_len(text)==2 { 0 } i",
        "let text=\"a\"; while string_len(text)<1 { 0 } 0",
        "let text=\"a\"; while { while string_len(text)<1 { 0 } false } { 0 } 7",
        "let text=\"a\"; while { while false { string_len(text) } false } { 0 } 0",
        "let text=\"a\"; while { while false { while string_len(text)<1 { 0 } 0 } false } { 0 } 0",
        "let text=\"a\"; while string_len(\"literal\")<1 { 0 } 0",
        "let text=\"a\"; while string_len({ text })<1 { 0 } 0",
        "let text=0; while string_len(text)<1 { 0 } 0",
        "let text=\"a\"; while string_len(text, 0)<1 { 0 } 0",
        "let text=\"\"; while string_is_empty(text) { 0 } 0",
        "let text=\"abc\"; let prefix=\"a\"; let needle=\"b\"; while string_starts_with(text,prefix) && string_contains(text,needle) { 0 } 0",
        "let text=\"a\"; while string_is_empty(\"a\") { 0 } 0",
        "let text=\"a\"; let prefix=\"a\"; while string_starts_with(text,string_concat(prefix,\"b\")) { 0 } 0",
        "let text=\"a\"; while match 0 { n if string_len(\"guard\")>n => true, _ => false, } { 0 } 0",
    ] {
        compare_scalar_body(&format!("module t; @id(\"t.main\") fn main()->i64{{{body}}}"));
    }
}

#[test]
fn copy_variant_guards_match_recursive_oracle() {
    for arms in [
        "Option::Some { value: n } if n>0 => n, Option::Some { value: n } => 0, Option::None {} => 0,",
        "Option::Some { value: n } if n>0 => n, Option::None {} => 0,",
        "Option::Some { value: n } if n => n, Option::Some { value: n } => 0, Option::None {} => 0,",
        "Option::Some { value: n } if string_len(\"temp\")>0 => n, Option::Some { value: n } => 0, Option::None {} => 0,",
    ] {
        compare_scalar_body(&format!("module t; @id(\"t.main\") fn main()->i64 {{ let x=Option<i64>::Some {{ value: 7 }}; match x {{ {arms} }} }}"));
    }
}

#[test]
fn streaming_inspection_calls_match_recursive_oracle() {
    // The recursive oracle's assignment statement restriction remains unchanged;
    // runtime owner renewal is checked separately by stdin_stream_ops::tests.
    compare_scalar_body("module test.stream_oracle; @id(\"stream.inspect\") fn main(reader: borrow StdinReader) -> bool { stdin_stream_eof(reader) }");
    compare_scalar_body("module test.stream_oracle; @id(\"stream.inspect\") fn main(reader: borrow StdinReader) -> usize { byte_len(stdin_stream_chunk(reader)) }");
    compare_scalar_body("module test.stream_oracle; @id(\"stream.inspect\") fn main(reader: borrow StdinReader) -> usize { byte_len(1) }");
}

#[test]
fn byte_widening_matches_recursive_oracle() {
    for source in [
        "module t; fn main(byte:u8)->i64 { i64_from_u8(byte) }",
        "module t; fn main()->i64 { i64_from_u8(255u8) + i64_from_u8(0u8) }",
        "module t; fn main()->i64 { i64_from_u8(255) }",
        "module t; fn main()->i64 { i64_from_u8(1u8, 2u8) }",
        "module t; fn main()->i64 { i64_from_u8<u8>(1u8) }",
    ] {
        compare_scalar_body(source);
    }
}

#[test]
fn byte_conversions_match_recursive_oracle() {
    for source in [
        "module t; fn main(value:i64)->u8 { u8_from_i64(value) }",
        "module t; fn main(value:u8)->char { char_from_u8(value) }",
        "module t; fn main()->u8 { u8_from_i64(255) }",
        "module t; fn main()->u8 { u8_from_i64(255u8) }",
        "module t; fn main()->char { char_from_u8(1) }",
        "module t; fn main()->char { char_from_u8() }",
    ] {
        compare_scalar_body(source);
    }
}

#[test]
fn borrowed_text_byte_at_matches_recursive_oracle() {
    for source in [
        "module t; fn main(text:borrow str,index:usize)->Option<u8> { str_byte_at(text,index) }",
        "module t; fn main(text:borrow str)->Option<u8> { str_byte_at(text,18446744073709551615usize) }",
        "module t; fn main(text:borrow str)->Option<u8> { str_byte_at(text,1) }",
        "module t; fn main(text:borrow str)->Option<u8> { str_byte_at(text) }",
        "module t; fn main(text:borrow str)->Option<u8> { str_byte_at<u8>(text,0usize) }",
    ] {
        compare_scalar_body(source);
    }
}

#[test]
fn loop_copy_construction_matches_recursive_oracle() {
    for body in [
        "let x=Option<i64>::Some { value: 1 }; match x { Option::Some { value: n } => n, Option::None {} => 0, }",
        "match (Option<i64>::Some { value: 1 }) { Option::Some { value: n } if n>0 => n, Option::Some { value: n } => n, Option::None {} => 0, }",
        "let x=Option<string>::None {}; 0",
        "match (Option<i64>::Some { value: 1 }) { Option::Some { wrong: n } => n, Option::None {} => 0, }",
    ] {
        let source = format!("module t; @id(\"t.main\") fn main()->i64 {{ while false {{ {body} }} 0 }}");
        let pinned = crate::source_verify::recovery_tests::intentional_wrong_field::is_pinned(&source);
        compare_scalar_receivers(&source, pinned);
    }
}

#[test]
fn general_loop_match_guards_match_recursive_oracle() {
    let prefix="module t; @id(\"t.positive\") fn positive(n:i64)->bool { n>=0 } @id(\"t.choose\") fn choose(n:i64)->Option<i64> { Option<i64>::Some {value:n} } @id(\"t.read\") fn read(choice:Option<i64>)->i64 { match choice { Option::Some {value:n} => n, _ => 0, } } ";
    for arms in [
        "Option::Some {value:n} if positive(n) => n, _ => 0,",
        "Option::Some {value:n} if { let text=string_concat(\"a\",\"b\"); string_len(text)>0 } => n, _ => 0,",
        "_ if positive(1) => 1, Option::Some {value:n} => n, Option::None {} => 0,",
        "_ if positive(1) => 1,",
        "Option::Some {value:n} if positive(n) => n, Option::None {} => 0,",
        "Option::Some {value:n} if { 1 } => n, _ => 0,",
    ] {
        compare_scalar_body(&format!("{prefix}@id(\"t.main\") fn main()->i64 {{ while false {{ let selected=choose(1); let ignored=read(selected); match selected {{ {arms} }} }} 0 }}"));
    }
    compare_scalar_body("module t; @id(\"t.inspect\") fn inspect(text:own string)->bool {string_len(text)>0} @id(\"t.main\") fn main()->i64 { let held=\"x\"; let selected=Option<i64>::Some {value:1}; match selected { _ if inspect(held) => 1, _ => 0, } }");
}

#[test]
fn unicode_scalar_conversion_matches_recursive_oracle() {
    for source in [
        "module t; fn main(value:i64)->char { char_from_i64(value) }",
        "module t; fn main()->char { char_from_i64(1114111) }",
        "module t; fn main()->char { char_from_i64(-1) }",
        "module t; fn main()->char { char_from_i64(55296) }",
        "module t; fn main()->char { char_from_i64(65u8) }",
        "module t; fn main()->char { char_from_i64() }",
        "module t; fn main()->char { char_from_i64(1,2) }",
        "module t; fn main()->char { char_from_i64<i64>(1) }",
    ] {
        compare_scalar_body(source);
    }
}

#[test]
fn normalized_input_flat_aggregate_join_matches_recursive_oracle() {
    let source = include_str!("../../tests/fixtures/normalized-input-flat-outcome.spx")
        .replace("fn main()", "fn probe()")
        .replace("fn join(", "fn main(")
        .replace("join(Input::", "main(Input::");
    compare_scalar_body(&source);
    let copy = source
        .replace("label: string", "label: bool")
        .replace("label: \"ok\"", "label: true")
        .replace("label == \"ok\"", "label")
        .replace("match own first", "match first")
        .replace(
            "vec_clone_at<Row>(rows, 0usize)",
            "vec_get<Row>(rows, 0usize)",
        );
    compare_scalar_body(&copy);
    for source in [
        "module t; fn main(value: own Bytes)->Slice<u8> {bytes_as_slice<i64>(value)}",
        "module t; fn main()->Slice<u8> {bytes_as_slice(1)}",
        "module t; fn main(value: borrow Slice<u8>)->Slice<u8> {byte_range(value,0,1usize)}",
    ] {
        compare_scalar_body(source);
    }
}

#[test]
fn member_spelling_advice_matches_recursive_oracle() {
    let field = "did you mean the field `width`?\n    field width: i64";
    for (body, code) in [
        ("p.widht", "SPX-T214"),
        ("Dimensions { widht: 1, height: 2, weight: 3 }", "SPX-T212"),
        ("p with { widht: 4 }", "SPX-T212"),
    ] {
        compare_receivers(&format!(
            "module t; record Dimensions {{ width: i64, height: i64, weight: i64, }} fn main(p: Dimensions) -> i64 {{ {body} }}"
        ),false,Some((code,field)));
    }
    compare_scalar_body("module t; record Dimensions { width: i64, height: i64, weight: i64, } fn main(p: Dimensions) -> i64 { p.deight }");
    compare_receivers("module t; class Size { width: i64, fn distance(self: Size) -> i64 { self.width } } fn main(p: Size) -> i64 { p.distanec() }",false,Some(("SPX-T203","did you mean the method `distance`?\n    method distance(self: Size) -> i64")));
    compare_receivers(
        "module t; class Size { width: i64, fn height(self: Size) -> i64 { self.width } fn weight(self: Size, k: i64) -> i64 { self.width * k } } fn main(p: Size) -> i64 { p.deight() }",
        false,
        Some(("SPX-T203", "did you mean the method `height`?\n    method height(self: Size) -> i64")),
    );
    compare_receivers("module t; variant Choice { Box { width: i64, }, } fn main(c: Choice) -> i64 { match c { Choice::Box { widht: x } => x, } }",false,Some(("SPX-M104",field)));
}

#[test]
fn direct_call_ties_keep_the_span_and_match_the_recursive_oracle() {
    for (call, signature) in [
        ("deight()", "height() -> i64"),
        ("deight(2)", "weight(k: i64) -> i64"),
    ] {
        // A whole-module verification also reports automatic-ID warnings.
        // Pin each declaration so the oracle compares the complete output.
        let source = format!(
            r#"module demo; @id("demo.height") fn height() -> i64 {{ 7 }} @id("demo.weight") fn weight(k: i64) -> i64 {{ k }} @id("demo.main") fn main() -> i64 {{ {call} }}"#
        );
        let program = crate::parse(&source, Path::new("tie.spx")).unwrap();
        let current = program.functions.last().unwrap();
        let cells = crate::source_verify::capacity::source_capacity_functions(&program);
        let functions = cells
            .iter()
            .map(|(_, f)| (f.name(), f))
            .collect::<crate::source_verify::function_map::FunctionMap<'_>>();
        let mut oracle = Vec::new();
        let _ = check_expr(
            &program,
            current,
            &current.body,
            &mut HashMap::new(),
            &functions,
            &TypeTable::new(&program),
            None,
            true,
            &mut oracle,
        );
        let live = verify(&program);
        assert_eq!(live, oracle);
        let name = signature.split_once('(').unwrap().0;
        let start = source.find(call).unwrap();
        let expected = Diagnostic::error(
            "SPX-T203",
            "unknown function `deight`",
            Span {
                start,
                end: start + call.len(),
                line: 1,
                column: start + 1,
            },
        )
        .at_path("tie.spx")
        .with_help(format!("did you mean `{name}`?\n    function {signature}"));
        assert_eq!(live, [expected]);
        compare_scalar_body(&source.replace("deight", name));

        // A materialized import can present the same local spelling as
        // the declaration. Its signature has no authored name location.
        let mut imported = program.clone();
        let other = imported
            .functions
            .iter_mut()
            .find(|f| f.name == "weight")
            .unwrap();
        other.name_span = Span::default();
        other.span = Span::default();
        let refused = verify(&imported);
        let row = refused.iter().find(|d| d.code == "SPX-T203").unwrap();
        assert!(row.help.as_deref().unwrap().starts_with("declare `"));
    }
}
