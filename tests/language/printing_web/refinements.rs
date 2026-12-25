//! Named refinements use ordinary preconditions and postconditions (#3076).
use super::{default_fails, default_prints};
use semaprax::{format, formatted, graph, parse, properties};
use std::path::Path;

const SOURCE: &str = "type Percent = i64 where self >= 0 && self <= 100;\n\
    fn add(a: Percent, b: Percent) -> Percent requires a <= b ensures result >= b { a + b }\n\
    fn main() { println(add(0, 100)); }\n";

#[test]
fn refined_parameters_and_result_keep_their_contracts() {
    default_prints(SOURCE, 0, "100\n");
    let path = Path::new("main.spx");
    let printed = formatted(SOURCE, path).unwrap();
    for line in [
        "type Percent = i64 where self >= 0 && self <= 100;",
        "fn add(a: Percent, b: Percent) -> Percent",
        "requires a <= b",
        "ensures result >= b",
    ] {
        assert!(printed.contains(line), "{printed}");
    }
    assert!(!printed.contains("fn Percent"), "{printed}");
    assert_eq!(formatted(&printed, path).unwrap(), printed);
    let program = parse(&printed, path).unwrap();
    let add = program.functions.iter().find(|f| f.name == "add").unwrap();
    assert_eq!((add.requires.len(), add.ensures.len()), (3, 2));
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("auto:main.Percent"), "{graph}");
    let canonical = format::canonical(&program);
    assert_eq!(
        graph,
        graph::to_json(&parse(&canonical, path).unwrap()).unwrap()
    );
}

#[test]
fn a_refinement_failure_names_the_type_and_phase() {
    for (arguments, phase, code) in [
        ("-1, 2", "requires", "semaprax.contract.v1 1"),
        ("0, 101", "requires", "semaprax.contract.v1 1"),
        ("50, 51", "ensures", "semaprax.contract.v1 2"),
    ] {
        let clause = format!("contract: {phase} Percent");
        default_fails(
            &SOURCE.replace("0, 100", arguments),
            [clause.as_str(); 2],
            code,
        );
    }
}

#[test]
fn a_refinement_needs_a_scalar_base_and_a_condition() {
    for declaration in [
        "type Percent = string where self != \"\";",
        "type Percent = i64 where ;",
        "type Percent = i64 where self >= 0; type Percent = i64 where self < 100;",
    ] {
        let error = parse(&format!("{declaration}\nfn main() {{ 0 }}"), "main.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P104", "{error:?}");
        assert!(error.message.contains("Percent"), "{error:?}");
    }
}

#[test]
fn properties_filter_and_check_refined_values() {
    let source = r#"module example;

@id("example.percent")
type Percent = i64 where self >= 0 && self <= 100;

@id("example.invalid")
fn invalid(x: Percent) -> Percent { x + 101 }

@id("example.main")
fn main() -> i64 { 0 }
"#;
    let directory =
        std::env::temp_dir().join(format!("semaprax-refinements-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("example.spx");
    std::fs::write(&path, source).unwrap();
    let report = properties::generate(&path, &properties::PropertyTestOptions::default());
    std::fs::remove_dir_all(&directory).unwrap();
    let report: serde_json::Value = serde_json::from_str(&report.unwrap()).unwrap();
    let function = report["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["stable_id"] == "example.invalid")
        .unwrap();
    assert_eq!(function["requires"][0]["text"], "Percent(x)");
    assert_eq!(function["counterexample"]["text"], "Percent(result)");
}
