//! Nested maps, `Map<string, Map<string, i64>>` (#3830): grouped counts with
//! equal results on every engine, one release for every owner, and a refusal
//! for each use without a form (`docs/MAP-SYNTAX-V1.md`, nested maps).

use super::super::map_collections_v2::native_balances_owners;
use super::default_prints;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const PATH: &str = "nested_maps.spx";

const SOURCE: &str = r#"module app.nested;
@id("app.made") fn made() -> Map<string, Map<string, i64>> {
    let mut g: Map<string, Map<string, i64>> = {};
    g["b"] = {};
    g["a"] = {};
    g["b"]["y"] = 1;
    g["b"]["x"] = 2;
    g["b"]["y"] = 5;
    g["a"]["x"] = 7;
    g["a"]["x"] = g["a"]["x"] + 1;
    g
}
@id("app.digits") fn digits(g: borrow Map<string, Map<string, i64>>) -> i64 {
    let mut n = 0;
    for group in g.keys() {
        for (word, count) in g[group] {
            if string_len(word) == 1 { n = n * 10 + count; } else { n = 0 - 1000; }
        }
    }
    n
}
@id("app.main") fn main() -> i64 {
    let mut g = made();
    let all = digits(g);
    g["b"].remove("y");
    g["b"].remove("absent");
    g["a"] = {};
    let empty = g["a"].is_empty();
    g["a"].insert("z", 3);
    let some = digits(g);
    g.remove("b");
    g.remove("absent");
    let last = digits(g);
    let known = g["a"].contains_key("z") && !g["a"].contains_key("x") && !g.contains_key("b");
    if empty && known && g.len() == 1usize && g["a"].len() == 1usize && g["a"].get_or("x", 9) == 9 {
        all * 1000 + some * 10 + last
    } else { 0 - 1 }
}
@id("app.edges") fn edges() -> i64 {
    let mut g: Map<i64, Map<string, i64>> = {};
    g[10] = {};
    g[-1] = {};
    g[10][""] = 1;
    g[10]["0"] = 2;
    g[-1]["\u{0}"] = 4;
    let mut n = 0;
    for k in g.keys() { for (w, v) in g[k] { n = n * 100 + v * 10 + string_len(w); } }
    n
}
@id("app.no-group") fn no_group() -> i64 { let g = made(); g["z"]["x"] }
@id("app.no-entry") fn no_entry() -> i64 { let g = made(); g["a"]["y"] }
@id("app.no-group-set") fn no_group_set() -> i64 {
    let mut g = made();
    g["z"]["x"] = 1;
    0
}
@id("app.full") fn full() -> i64 {
    let mut g: Map<string, Map<string, i64>> = map_new(2usize);
    g["a"] = {};
    g["b"] = {};
    g["a"]["x"] = 1;
    g["b"]["x"] = 2;
    g["a"]["x"] = 3;
    g["a"]["y"] = 4;
    0
}
@id("app.groups-full") fn groups_full() -> i64 {
    let mut g: Map<string, Map<string, i64>> = map_new(1usize);
    g["a"] = {};
    g["a"] = {};
    g["b"] = {};
    0
}
"#;

#[test]
fn a_nested_map_is_canonical_and_equal_on_every_engine() {
    let path = Path::new(PATH);
    let short = parse(SOURCE, path).unwrap_or_else(|error| panic!("{error}"));
    let errors: Vec<_> = verify::verify(&short)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, path).unwrap_or_else(|error| panic!("{error}\n{canonical}"));
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    assert!(
        canonical.contains("record MapOfStringToMapStringI64"),
        "{canonical}"
    );
    default_prints(SOURCE, 825_323, "");
}

/// Success, a missing group, a missing entry and a full map release every owner.
#[test]
fn a_nested_map_balances_its_owners_on_success_and_failure() {
    native_balances_owners(
        SOURCE,
        &[
            ("app.main", "ok|825323"),
            ("app.edges", "ok|411021"),
            ("app.no-group", "semaprax.map.v1|2"),
            ("app.no-entry", "semaprax.map.v1|2"),
            ("app.no-group-set", "semaprax.map.v1|2"),
            ("app.full", "semaprax.map.v1|1"),
            ("app.groups-full", "semaprax.map.v1|1"),
        ],
    );
}

#[test]
fn the_grouped_count_workload_prints_its_expected_rows() {
    default_prints(
        include_str!("../../../benchmarks/cross-language-v1/ailang/grouped-map/grouped.spx"),
        0,
        "16 976\n5092 33708\n-1\n",
    );
}

#[test]
fn a_nested_map_use_without_a_form_is_refused() {
    for (body, help) in [
        ("let inner = g[\"a\"]; 0", "m[k][w]"),
        (
            "for (k, inner) in g { let n = inner; } 0",
            "for (w, v) in m[k]",
        ),
        ("g[\"a\"] = {\"x\": 1}; 0", "m[k] = {};"),
        (
            "for (w, v) in g[\"a\"] { g[\"a\"].remove(w); } 0",
            "for a loop",
        ),
        ("g[\"a\"][\"x\"] = { g.remove(\"a\"); 1 }; 0", "let next = "),
        (
            "let bad: Map<string, Map<i64, i64>> = {}; 0",
            "Map<K, Map<string, V>>",
        ),
    ] {
        let source = format!(
            "module app.no;\nfn main() -> i64 {{ let mut g: Map<string, Map<string, i64>> = {{}}; \
             g[\"a\"] = {{}}; {body} }}\n"
        );
        let error = parse(&source, Path::new(PATH)).expect_err(body);
        assert_eq!(error.code, "SPX-T274", "{body}: {error}");
        let found = error.help.unwrap_or_default();
        assert!(found.contains(help), "{body}: {found}");
    }
}
