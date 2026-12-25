use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify, wasm};

const CONTROL_FLOW: &str = r#"
module examples.control_flow;

@id("flow.choose")
fn choose(flag: bool, base: i64) -> i64 {
    let first = base + 1;
    if flag {
        let second = first + 1;
        second
    } else {
        0
    }
}

@id("app.main")
fn main() -> i64 {
    let answer = choose(true, 40);
    answer
}
"#;

fn diagnostics(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let program = parse(source, Path::new("control-flow.spx")).unwrap();
    verify::verify(&program)
}

#[test]
fn let_and_if_are_canonical_and_graph_visible() {
    let program = parse(CONTROL_FLOW, Path::new("control-flow.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert!(verify::verify(&reparsed).is_empty());
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    assert!(canonical.contains("let answer = choose(true, 40);"));
    assert!(canonical.contains("if flag"));
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("\"schema\":\"semaprax.graph.v10\""));
    assert!(graph.contains("\"kind\":\"let\""));
    assert!(graph.contains("\"kind\":\"if\""));
    assert!(graph.contains("\"expressions\":\"revision-scoped-structural\""));
    assert_eq!(
        format!("{graph}\n"),
        include_str!("../snapshots/control_flow.graph.json")
    );
}

#[test]
fn malformed_let_and_if_have_stable_parser_diagnostics() {
    let missing_equals = r#"
module test.malformed;
@id("app.main")
fn main() -> i64 { let answer 42; answer }
"#;
    assert_eq!(
        parse(missing_equals, Path::new("missing-equals.spx"))
            .unwrap_err()
            .code,
        "SPX-P106"
    );

    let missing_else = r#"
module test.malformed;
@id("app.main")
fn main() -> i64 { if true { 42 } }
"#;
    assert_eq!(
        parse(missing_else, Path::new("missing-else.spx"))
            .unwrap_err()
            .code,
        "SPX-P104"
    );

    let empty_block = r#"
module test.malformed;
@id("app.main")
fn main() -> i64 { if true {} else { 42 } }
"#;
    assert_eq!(
        parse(empty_block, Path::new("empty-block.spx"))
            .unwrap_err()
            .code,
        "SPX-P203"
    );
}

#[test]
fn excessive_source_nesting_fails_with_a_located_parser_diagnostic() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let shapes = [
                format!("{}1{}", "(".repeat(129), ")".repeat(129)),
                format!("{}1", "-".repeat(129)),
                format!("1{}", " + 1".repeat(129)),
                format!("{}1{}", "{".repeat(129), "}".repeat(129)),
                "{".repeat(129),
            ];
            for body in shapes {
                let source = format!(
                    "module test.deep;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n"
                );
                let diagnostic = parse(&source, Path::new("deep.spx")).unwrap_err();
                assert_eq!(diagnostic.code, "SPX-P207", "{diagnostic}");
                assert!(diagnostic.message.contains("128"));
                assert!(diagnostic.span.is_some());
                assert!(diagnostic.help.is_some());
            }

            let admitted = format!(
                "module test.deep_limit;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{}1{}\n}}\n",
                "(".repeat(127),
                ")".repeat(127)
            );
            parse(&admitted, Path::new("deep-limit.spx"))
                .expect("the exact delimiter limit is admitted");
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn native_and_wasm_execute_control_flow() {
    let program = parse(CONTROL_FLOW, Path::new("control-flow.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());

    if command_available("clang") {
        let result = crate::probes::run_native(&program);
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    }

    let first = wasm::emit_module(&program).unwrap();
    let second = wasm::emit_module(&program).unwrap();
    assert_eq!(first, second);

    if command_available("node") {
        let result = crate::probes::verify_web(&program, &[]);
        assert!(
            result.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    }
}

#[test]
fn native_backend_evaluates_call_arguments_left_to_right() {
    let source = r#"
module test.order;
@id("order.first")
fn first() -> i64 { 1 / 0 }
@id("order.second")
fn second() -> i64 { 9223372036854775807 + 1 }
@id("order.pick")
fn pick(left: i64, right: i64) -> i64 { left }
@id("app.main")
fn main() -> i64 { pick(first(), second()) }
"#;
    let program = parse(source, Path::new("order.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    if command_available("clang") {
        let result = crate::probes::run_native(&program);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("invalid division"));
    }
    if command_available("node") {
        let result = crate::probes::verify_web(&program, &["error:invalid division"]);
        assert!(
            result.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).trim(),
            "error:invalid division"
        );
    }
}

#[test]
fn short_circuit_skips_trapping_branch() {
    let source = r#"
module test.short_circuit;
@id("app.main")
fn main() -> i64 {
    if false && 1 / 0 == 0 { 0 } else { 42 }
}
"#;
    let program = parse(source, Path::new("short-circuit.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    if command_available("clang") {
        let result = crate::probes::run_native(&program);
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    }
    if command_available("node") {
        let result = crate::probes::verify_web(&program, &["42"]);
        assert!(
            result.status.success(),
            "node failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
    }
}

#[test]
fn lexical_ownership_tracks_moves_and_branch_joins() {
    let header = r#"
module test.lexical_ownership;
@id("buffer.type")
resource Buffer {
    @id("buffer.type.drop")
    drop trivial;
}
@id("buffer.inspect")
fn inspect(buffer: borrow Buffer) -> i64 { 1 }
@id("buffer.consume")
fn consume(buffer: own Buffer) -> i64 { 1 }
"#;
    let moved = format!(
        "{header}\n@id(\"buffer.bad\")\nfn bad(buffer: own Buffer) -> i64 {{ let alias = buffer; inspect(buffer) + consume(alias) }}\n@id(\"app.main\")\nfn main() -> i64 {{ 42 }}"
    );
    assert!(diagnostics(&moved)
        .iter()
        .any(|item| item.code == "SPX-O101"));

    let maybe_moved = format!(
        "{header}\n@id(\"buffer.maybe\")\nfn maybe(flag: bool, buffer: own Buffer) -> i64 {{ let value = if flag {{ consume(buffer) }} else {{ 0 }}; inspect(buffer) + value }}\n@id(\"app.main\")\nfn main() -> i64 {{ 42 }}"
    );
    assert!(diagnostics(&maybe_moved)
        .iter()
        .any(|item| item.code == "SPX-O107"));

    let selected = format!(
        "{header}\n@id(\"buffer.select\")\nfn select(flag: bool, left: own Buffer, right: own Buffer) -> Buffer {{ let chosen = if flag {{ left }} else {{ right }}; let observed = inspect(left) + inspect(right); chosen }}\n@id(\"app.main\")\nfn main() -> i64 {{ 42 }}"
    );
    let selected_diagnostics = diagnostics(&selected);
    assert_eq!(
        selected_diagnostics
            .iter()
            .filter(|item| item.code == "SPX-O107")
            .count(),
        2
    );
    assert!(!selected_diagnostics
        .iter()
        .any(|item| item.code == "SPX-O101"));

    let borrowed = format!(
        "{header}\n@id(\"buffer.good\")\nfn good(buffer: borrow Buffer) -> i64 {{ let alias = buffer; inspect(alias) + inspect(buffer) }}\n@id(\"app.main\")\nfn main() -> i64 {{ 42 }}"
    );
    assert!(diagnostics(&borrowed).is_empty());
}

#[test]
fn preconditions_use_entry_state_and_extra_arguments_are_checked() {
    let source = r#"
module test.contract_state;
@id("buffer.type")
resource Buffer {
    @id("buffer.type.drop")
    drop trivial;
}
@id("buffer.inspect")
fn inspect(buffer: borrow Buffer) -> i64 { 1 }
@id("buffer.consume")
fn consume(buffer: own Buffer) -> i64 { 1 }
@id("buffer.guarded")
fn guarded(buffer: own Buffer) -> i64
    requires inspect(buffer) == 1
{
    consume(buffer)
}
@id("arity.zero")
fn zero() -> i64 { 0 }
@id("arity.bad")
fn bad(buffer: own Buffer) -> i64 { zero(consume(buffer)) + inspect(buffer) }
@id("app.main")
fn main() -> i64 { 42 }
"#;
    let found = diagnostics(source);
    assert!(!found
        .iter()
        .any(|item| { item.code == "SPX-O101" && item.message.contains("guarded") }));
    assert!(found.iter().any(|item| item.code == "SPX-T204"));
    assert!(found.iter().any(|item| item.code == "SPX-O101"));
}

#[test]
fn invalid_control_flow_and_reserved_locals_are_rejected() {
    let source = r#"
module test.invalid_flow;
@id("flow.bad_condition")
fn bad_condition() -> i64 { if 1 { 1 } else { 2 } }
@id("flow.bad_branch")
fn bad_branch() -> i64 { if true { 1 } else { false } }
@id("flow.bad_local")
fn bad_local() -> i64 ensures result > 0 { let result = 1; result }
@id("app.main")
fn main() -> i64 { 42 }
"#;
    let found = diagnostics(source);
    assert!(found.iter().any(|item| item.code == "SPX-T210"));
    assert!(found.iter().any(|item| item.code == "SPX-T211"));
    assert!(found.iter().any(|item| item.code == "SPX-S109"));
}

#[test]
fn nesting_width_and_generic_qualifiers_are_independent() {
    // All unpaired '<' tokens share a comma list and a single enclosing call.
    for width in [128, 129, 160] {
        let params = (0..width)
            .map(|i| format!("v{i}: bool"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = vec!["a < b"; width].join(", ");
        let source = format!(
            r#"module wide;
@id("wide.pick") fn pick({params}) -> bool {{ v0 }}
@id("wide.test") fn test(a: i64, b: i64) -> bool {{ pick({args}) }}
@id("app.main") fn main() -> i64 {{ if test(1,2) {{ 1 }} else {{ 0 }} }}
"#
        );
        let path = "wide.spx";
        let checked = semaprax::check(&source, path).unwrap();
        let (_, canonical) = semaprax::parse_canonical(&source, path).unwrap();
        assert_eq!(canonical.matches("a < b").count(), width);
        let round_trip = semaprax::check(&canonical, path).unwrap();
        assert_eq!(format::canonical(&round_trip), canonical);
        assert_eq!(
            graph::to_json(&checked).unwrap(),
            graph::to_json(&round_trip).unwrap()
        );
    }
    let body = r#"module mixed;
@id("mixed.id") fn id<T>(v: T) -> T { v }
@id("app.main") fn main() -> i64 {
    let a = 1;
    let b = 2;
    if a < b && id<bool>(a < b) { 1 } else { 0 }
}
"#;
    let program = semaprax::check(body, "mixed.spx").unwrap();
    assert!(format::canonical(&program).contains("id<bool>(a < b)"));
    for malformed in ["id<bool,>", "id<>"] {
        let diagnostic = parse(&body.replace("id<bool>", malformed), "mixed.spx").unwrap_err();
        assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
        assert!(diagnostic.message.contains("generic"), "{diagnostic}");
    }
}

#[test]
fn nesting_type_depth_includes_function_results_and_mixed_types() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let source = |ty: String| {
                format!("module nested;\n@id(\"app.main\") fn main() -> {ty} {{ 0 }}\n")
            };
            for prefix in ["T<", "T<A,", "fn() -> "] {
                let suffix = if prefix == "fn() -> " { "" } else { ">" };
                let at_limit = source(format!("{}i64{}", prefix.repeat(128), suffix.repeat(128)));
                parse(&at_limit, "nested.spx").unwrap();
                let too_deep = source(format!("{}i64{}", prefix.repeat(129), suffix.repeat(129)));
                let error = parse(&too_deep, "nested.spx").unwrap_err();
                assert_eq!(error.code, "SPX-P207");
                assert!(error.span.is_some() && error.help.is_some());
                let retained = semaprax::parse_with_comments(&too_deep, "nested.spx").unwrap_err();
                assert_eq!((retained.code, retained.span), (error.code, error.span));
            }
            let mixed = source(format!(
                "{}{}i64{}",
                "T<".repeat(65),
                "fn() -> ".repeat(64),
                ">".repeat(65)
            ));
            assert_eq!(parse(&mixed, "nested.spx").unwrap_err().code, "SPX-P207");
            let unfinished = source(format!("{}i64", "T<A,".repeat(130)));
            assert_eq!(
                parse(&unfinished, "nested.spx").unwrap_err().code,
                "SPX-P207"
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

fn lazy_chain(op: &str, leaves: &[&str]) -> String {
    leaves.join(&format!(" {op} "))
}

fn lazy_module(condition: &str) -> String {
    format!(
        "module lazy; @id(\"app.main\") fn main() -> i64 {{ if {condition} {{ 42 }} else {{ 42 }} }}"
    )
}

#[test]
fn long_flat_lazy_chains_round_trip_and_keep_the_depth_bound() {
    for op in ["&&", "||"] {
        for count in [128, 129, 160, 1024] {
            let source = lazy_module(&lazy_chain(op, &vec!["true"; count]));
            let program = semaprax::check(&source, "lazy.spx").unwrap();
            let canonical = format::canonical(&program);
            let round = semaprax::check(&canonical, "lazy.spx").unwrap();
            assert_eq!(format::canonical(&round), canonical);
            assert_eq!(
                graph::to_json(&program).unwrap(),
                graph::to_json(&round).unwrap()
            );
        }
        let source = lazy_module(&lazy_chain(op, &vec!["true"; 1025]));
        let error = parse(&source, "lazy.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P207");
        assert!(error.span.is_some());
    }
}

#[test]
fn admitted_lazy_trees_keep_their_association_and_mixed_grouping() {
    // A contract root can contain 128 terms without exceeding the old limit.
    let chain = lazy_chain("&&", &vec!["true"; 128]);
    let source =
        format!("module lazy; @id(\"app.main\") fn main() -> i64 requires {chain} {{ 42 }}");
    let program = parse(&source, "lazy.spx").unwrap();
    assert!(format::canonical(&program).contains(&chain));
    let mixed = lazy_module("true || false && (false || true)");
    let program = semaprax::check(&mixed, "lazy.spx").unwrap();
    let canonical = format::canonical(&program);
    assert!(canonical.contains("true || false && (false || true)"));
    let round = semaprax::check(&canonical, "lazy.spx").unwrap();
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&round).unwrap()
    );
}

#[test]
fn long_lazy_chains_preserve_short_circuit_failure_across_backends() {
    for (op, neutral, decisive) in [("&&", "true", "false"), ("||", "false", "true")] {
        for skip in [true, false] {
            let mut leaves = vec![neutral; 160];
            if skip {
                leaves[79] = decisive;
            }
            leaves[80] = "1 / 0 == 0";
            let source = lazy_module(&lazy_chain(op, &leaves));
            let program = semaprax::check(&source, "lazy.spx").unwrap();
            let dir = crate::temp_dir::TempDir::new("long-lazy");
            let path = dir.join("lazy.spx");
            std::fs::write(&path, &source).unwrap();
            let interpreted = semaprax::interpreter::interpret(
                &path,
                "app.main",
                &[],
                &semaprax::interpreter::InterpreterOptions::default(),
            )
            .unwrap();
            let envelope: serde_json::Value = serde_json::from_str(&interpreted.envelope).unwrap();
            let outcome = &envelope["payload"]["outcome"];
            if skip {
                assert_eq!(outcome["kind"], "returned");
                assert_eq!(outcome["value"], "42");
            } else {
                assert_eq!(outcome["status"]["domain_id"], "semaprax.arithmetic.v1");
                assert_eq!(outcome["status"]["code"], 4);
            }
            if command_available("clang") {
                let result = crate::probes::run_native(&program);
                assert_eq!(result.status.success(), skip);
                if skip {
                    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
                } else {
                    assert!(String::from_utf8_lossy(&result.stderr).contains("invalid division"));
                }
            }
            if command_available("node") {
                let expected = if skip { "42" } else { "error:invalid division" };
                let result = crate::probes::verify_web(&program, &[expected]);
                assert!(
                    result.status.success(),
                    "{}",
                    String::from_utf8_lossy(&result.stderr)
                );
                assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
            }
        }
    }
}
