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

fn result_round_trip(source: &str) -> String {
    let path = "result.spx";
    let printed = formatted(source, path).unwrap();
    assert!(!printed.contains("forall_"), "{printed}");
    assert!(!printed.contains("exists_"), "{printed}");
    assert_eq!(formatted(&printed, path).unwrap(), printed);
    let project = |text| graph::to_json(&check(text, path).unwrap()).unwrap();
    assert_eq!(project(source), project(&printed));
    printed
}

#[test]
fn quantified_result_is_an_ordinary_argument_until_the_call_passes_result() {
    let source = r#"module m;
@id("m.pick") fn pick(quantified_result: i64, quantified_result_1: i64) -> i64
    requires forall i in 0..1: quantified_result == 7
    ensures forall i in 0..1: result == quantified_result && result == quantified_result_1
{ quantified_result }
@id("m.main") fn main() -> i64 { pick(7, 7) }
"#;
    let printed = result_round_trip(source);
    assert!(
        printed.contains("requires forall i in 0..1: quantified_result == 7"),
        "{printed}"
    );
    let clause = "forall i in 0..1: result == quantified_result && result == quantified_result_1";
    assert!(printed.contains(clause), "{printed}");
    let program = check(&printed, "result.spx").unwrap();
    let each = program
        .functions
        .iter()
        .find(|f| f.name == "forall_2_at")
        .unwrap();
    let names = each
        .params
        .iter()
        .map(|p| p.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "i",
            "quantified_result_2",
            "quantified_result",
            "quantified_result_1"
        ]
    );
    super::default_prints(&printed, 7, "");
    let failed = printed.replace("pick(7, 7)", "pick(7, 8)");
    let label = format!("ensures {clause} in m.pick");
    super::default_fails(&failed, [&label, &label], "semaprax.contract.v1 2");
}

#[test]
fn quantified_results_do_not_capture_indices_or_fields() {
    for clause in [
        "forall quantified_result in 0..1: quantified_result + 7 == result",
        "forall i in 0..1: (exists quantified_result in 0..1: quantified_result + 7 == result)",
        "forall i in 0..1: forall quantified_result in 0..1: quantified_result + 7 == result",
    ] {
        let source = format!(
            "module m; @id(\"m.f\") fn f() -> i64 ensures {clause} {{ 7 }}\n\
             @id(\"m.main\") fn main() -> i64 {{ f() }}\n"
        );
        let printed = result_round_trip(&source);
        assert!(
            printed.contains("quantified_result + 7 == result"),
            "{printed}"
        );
        let program = check(&printed, "result.spx").unwrap();
        for each in program
            .functions
            .iter()
            .filter(|f| quantifiers::check(&f.stable_id).is_some_and(|check| check.each))
        {
            let label = quantifiers::clause(&program, each, |expr| semaprax::format::expr(expr, 0))
                .unwrap();
            assert!(label.contains("quantified_result + 7 == result"), "{label}");
        }
    }

    // The generated helper borrows its record capture. Give Row owned text
    // so the capture supports borrowing.
    let fields = r#"module m;
@id("m.row") record Row {
    @id("m.x") amount: i64,
    @id("m.y") quantified_result: i64,
    @id("m.tag") tag: string,
}
@id("m.get") fn get(row: borrow Row) -> i64
    ensures forall i in 0..1: result == row.amount && result == row.quantified_result
{ row.amount }
@id("m.main") fn main() -> i64 {
    let row = Row { amount: 7, quantified_result: 7, tag: "ok" };
    get(row)
}
"#;
    // The parser must distinguish a field named result from the return
    // value even though the checker reserves that field spelling.
    let reserved = fields.replace("amount", "result");
    let program = semaprax::parse(&reserved, "result.spx").unwrap();
    let each = program
        .functions
        .iter()
        .find(|f| quantifiers::check(&f.stable_id).is_some_and(|check| check.each))
        .unwrap();
    let label =
        quantifiers::clause(&program, each, |expr| semaprax::format::expr(expr, 0)).unwrap();
    let condition = "result == row.result && result == row.quantified_result";
    assert!(label.contains(condition), "{label}");
    let printed = formatted(&reserved, "result.spx").unwrap();
    assert!(printed.contains(condition), "{printed}");
    assert_eq!(formatted(&printed, "result.spx").unwrap(), printed);
    let errors = check(&printed, "result.spx").unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-S110"), "{errors:?}");

    let printed = result_round_trip(fields);
    let clause = "forall i in 0..1: result == row.amount && result == row.quantified_result";
    assert!(printed.contains(clause), "{printed}");
    super::default_prints(&printed, 7, "");
    let failed = fields.replace("quantified_result: 7", "quantified_result: 8");
    let label = format!("ensures {clause} in m.get");
    super::default_fails(&failed, [&label, &label], "semaprax.contract.v1 2");
}
