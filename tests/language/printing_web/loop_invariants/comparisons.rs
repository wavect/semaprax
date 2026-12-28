//! A comparison must observe a false quantifier before the contract can fail.
use super::{default_fails, default_prints, formats};
use semaprax::{graph, parse};

const SOURCE: &str = r#"module comparison;
@id("comparison.pick")
fn pick(n: i64) -> i64
    requires false == forall i in 0..n: i > 0
    ensures true != forall j in 0..n: j > 0
{
    7
}
@id("comparison.main")
fn main() { println(pick(1)); }
"#;

#[test]
fn equality_reads_the_same_boolean_with_or_without_parentheses() {
    let grouped = SOURCE
        .replace("forall i in 0..n: i > 0", "(forall i in 0..n: i > 0)")
        .replace("forall j in 0..n: j > 0", "(forall j in 0..n: j > 0)");
    let graph_of = |source: &str| {
        let program = parse(source, "main.spx").unwrap();
        graph::to_json(&program).unwrap()
    };
    let expected = graph_of(&grouped);
    for source in [SOURCE, grouped.as_str()] {
        default_prints(source, 0, "7\n");
        formats(
            source,
            &[
                "requires false == (forall i in 0..n: i > 0)",
                "ensures true != (forall j in 0..n: j > 0)",
            ],
        );
        let printed = semaprax::formatted(source, "main.spx").unwrap();
        assert_eq!(graph_of(source), expected);
        assert_eq!(graph_of(&printed), expected);
    }
}

#[test]
fn a_false_comparison_fails_the_clause_and_a_false_conjunct_names_its_index() {
    let compared = SOURCE.replace("true !=", "true ==");
    let owner = " in comparison.pick\n  arguments: n = 1";
    default_fails(&compared, [owner; 2], "semaprax.contract.v1 2");

    let conjunct = SOURCE.replace("false ==", "n == 1 &&");
    let index = " in comparison.pick\n  arguments: i = 0";
    default_fails(&conjunct, [index; 2], "semaprax.contract.v1 1");
}
