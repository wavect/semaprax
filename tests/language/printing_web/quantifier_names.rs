//! An authored function can have the spelling of a quantifier helper (#3118).

use semaprax::query::{self, QueryFilters};
use semaprax::{ast::quantifiers, check, formatted, graph, lexer::Comments};

const NAMES: &str = r#"module m;

@id("m.keep")
fn forall_1(x: i64) -> i64 { x }

@id("m.add")
fn exists_1_at(x: i64) -> i64 { x + 1 }

@id("m.main")
"#;

fn round_trip(source: &str, helpers: usize) -> String {
    let path = "names.spx";
    let printed = formatted(source, path).unwrap();
    assert_eq!(printed.matches("fn ").count(), 3, "{printed}");
    assert!(printed.contains("exists_1_at(forall_1(7))"), "{printed}");
    assert_eq!(formatted(&printed, path).unwrap(), printed);

    let project = |text: &str| {
        let program = check(text, path).unwrap();
        let generated = program
            .functions
            .iter()
            .filter(|f| quantifiers::is_check(f))
            .count();
        assert_eq!(generated, helpers, "{text}");
        let filters = QueryFilters::default();
        let result = query::run(&program, &Comments::default(), &filters).unwrap();
        let entries: Vec<_> = result
            .matches
            .iter()
            .map(|found| {
                assert!(found.entry.persistent);
                (found.entry.id.as_str(), found.entry.name.as_str())
            })
            .collect();
        assert_eq!(
            entries,
            [
                ("m.keep", "forall_1"),
                ("m.add", "exists_1_at"),
                ("m.main", "main")
            ]
        );
        let graph = graph::to_json(&program).unwrap();
        for edge in [r#""callee":"m.keep""#, r#""callee":"m.add""#] {
            assert!(graph.contains(edge), "{edge}\n{graph}");
        }
        graph
    };
    assert_eq!(project(source), project(&printed));
    printed
}

#[test]
fn ordinary_quantifier_names_keep_their_ids_and_calls() {
    let source = format!("{NAMES}fn main() -> i64 {{ exists_1_at(forall_1(7)) }}\n");
    round_trip(&source, 0);
}

#[test]
fn real_quantifiers_avoid_both_authored_helper_names() {
    // Each quantifier is first in its own file so that either the loop name
    // or the per-index name would collide if the compiler used ordinal 1.
    for clause in ["forall i in 0..3: i < 3", "exists i in 0..3: i == 2"] {
        let source = format!(
            "{NAMES}fn main() -> i64 {{ let ok = {clause}; if ok {{ exists_1_at(forall_1(7)) }} else {{ 0 }} }}\n"
        );
        let printed = round_trip(&source, 2);
        assert!(printed.contains(clause), "{printed}");
        super::default_prints(&printed, 8, "");
    }
}
