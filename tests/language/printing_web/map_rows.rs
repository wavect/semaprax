//! Maps of records and of lists, `Map<string, Team>` and `Map<string, Vec<i64>>`
//! (`docs/MAP-SYNTAX-V1.md`): set, changed in a row, read, visited and removed
//! with equal bytes on every engine, and every use without a form is refused.

use super::super::map_collections_v2::native_balances_owners;
use super::default_prints;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

/// The canonical text of `source`, a fixed point with an equal graph.
fn canonical(source: &str) -> String {
    let path = Path::new("map_rows.spx");
    let short = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&short)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, path).unwrap_or_else(|error| panic!("{error}\n{canonical}"));
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap(),
        "{canonical}"
    );
    canonical
}

const TEAMS: &str = r#"module app.t1;
permit { process.stdout.write }
record Team { name: string, points: i64, scores: Vec<i64> }
fn build(n: i64) -> Map<string, Team> {
    let mut teams: Map<string, Team> = {};
    for i in 0..n { teams[string_from_i64(i)] = Team { name: "t", points: i, scores: [i] }; }
    if n > 100 { return teams; }
    teams
}
fn total(teams: Map<string, Team>) -> i64 {
    let mut sum = 0;
    for (name, team) in teams { sum += team.points + team.scores.len() as i64; }
    sum
}
fn best(teams: Map<string, Team>, name: string) -> i64 {
    match teams.get(name) { Some(t) => t.points, None => 0 - 1, }
}
fn add(teams: own Map<string, Team>, name: string) -> Map<string, Team> {
    let mut m = teams;
    m[name] = Team { name: name, points: 50, scores: [] };
    m
}
fn main() -> i64 {
    let mut m: Map<string, Team> = {"b": Team { name: "bee", points: 1, scores: [] }, "a": Team { name: "ay", points: 2, scores: [7] }};
    m["a"].points += 2;
    m["a"].scores.push(3);
    m["a"].name += "!";
    m["b"] = Team { name: "bee2", points: m["a"].points + 1, scores: [1, 2, 3] };
    for i in 0..3 {
        m["b"].scores[0] += i;
        m["b"].points += total(m);
        println("{} {}", total(m), best(m, "b"));
    }
    println("{} {} {}", m.len(), m.contains_key("z"), m["a"].name);
    if let Some(t) = m.get("a") { println("{} {}", t.name, t.scores.len()); } else { println("none"); }
    match m.get("q") { Some(t) => println(t.name), None => println("no q"), }
    m.insert("c", Team { name: "sea", points: 9, scores: [] });
    m.remove("b");
    m.remove("zz");
    for (k, t) in m { println("{} {} {}", k, t.name, t.points); }
    for k in m.keys() { println(k); }
    for t in m.values() { println(t.name); }
    let more = add(m, "d");
    println("{} {}", total(more), more["d"].points);
    let built = build(5);
    println("{} {}", built.len(), total(built));
    let t: Team = built.get("9").unwrap_or(Team { name: "dflt", points: 0, scores: [] });
    println(t.name);
    println(built["3"].scores[0]);
    0
}
"#;

#[test]
fn a_map_of_records_is_changed_read_visited_and_returned() {
    let text = canonical(TEAMS);
    for part in [
        "_at: Map<string, i64>",
        "_rows: Vec<Team>",
        "record MapOfStringToTeam",
        "@id(\"app.t1.MapOfStringToTeam.rows\")",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    default_prints(
        TEAMS,
        0,
        r#"28 19
56 47
112 103
2 false ay!
ay! 2
no q
a ay! 4
c sea 9
a
c
ay!
sea
65 50
5 15
dflt
3
"#,
    );
}

const GROUPS: &str = r#"module app.t2;
permit { process.stdout.write }
record Item { name: string, qty: i64 }
record P { x: i64, y: i64 }
record Shop { title: string, groups: Map<string, Vec<string>>, stock: Map<i64, Item>, n: i64 }
fn words(names: Vec<string>) -> Map<string, Vec<string>> {
    let mut g: Map<string, Vec<string>> = {};
    for name in names {
        let chars = name.chars(); let first = string_from_char(chars[0]);
        if !g.contains_key(first) { g[first] = []; }
        g[first].push(name);
    }
    g
}
fn show(shop: Shop) -> i64 {
    println("{} {}", shop.title, shop.groups.len());
    println(shop.groups["a"].join(","));
    if shop.stock.contains_key(3) { println(shop.stock[3].name); }
    shop.stock[1].qty
}
fn main() -> i64 {
    let mut g: Map<string, Vec<i64>> = {};
    for i in 0..6 { let k = string_from_i64(i % 2); if !g.contains_key(k) { g[k] = []; } g[k].push(i); g[k][0] += 1; }
    for (k, v) in g { println("{} {} {}", k, v.len(), v); }
    let mut s = 0; for v in g.values() { for x in v { s += x; } } println(s);
    for x in g["1"] { println(x); }
    let w = words(["ant", "bee", "ape", "cow"]);
    for (k, v) in w { println("{} {}", k, v.join("+")); }
    for (k, v) in w { for x in v { println(x); } }
    println(w["a"][1]);
    println(w["a"].len());
    let mut items: Map<string, Vec<Item>> = {};
    items["x"] = [Item { name: "p", qty: 1 }];
    items["x"].push(Item { name: "q", qty: 2 });
    items["x"][0].qty += 5;
    println(items["x"][0].qty);
    println(items["x"][1].name);
    let mut pts: Map<i64, P> = {};
    pts[5] = P { x: 1, y: 2 }; pts[-3] = P { x: 3, y: 4 }; pts[5].x += 10; pts.remove(-3); pts[9] = P { x: 0, y: 0 };
    for (k, p) in pts { println("{} {} {}", k, p.x, p.y); }
    let mut shop = Shop { title: "t", groups: w, stock: {}, n: 0 };
    shop.stock[1] = Item { name: "pear", qty: 3 };
    shop.stock[3] = Item { name: "fig", qty: 4 };
    for i in 0..2 { shop.stock[1].qty += i + 1; shop.n += 1; shop.groups["a"].push("axe"); }
    println(show(shop));
    shop.stock.remove(3);
    println(shop.stock.len());
    println(shop.n);
    0
}
"#;

/// Lists of scalars, of texts and of records as values, `i64` keys, a record of
/// Copy scalars, and two such maps in the fields of a record that changes.
#[test]
fn a_map_of_lists_grows_in_place_and_in_a_field() {
    let text = canonical(GROUPS);
    assert!(text.contains("record ItemsOfString"), "{text}");
    default_prints(
        GROUPS,
        0,
        r#"0 3 [3, 2, 4]
1 3 [4, 3, 5]
21
4
3
5
a ant+ape
b bee
c cow
ant
ape
bee
cow
ape
2
6
q
5 11 2
9 0 0
t 3
ant,ape,axe,axe
fig
6
1
2
"#,
    );
}

const ORG: &str = r#"module app.org;
@id("app.team") record Team { @id("app.team.name") name: string, @id("app.team.tags") tags: Vec<string> }
@id("app.org") record Org { @id("app.org.teams") teams: Map<string, Team>, @id("app.org.by") by: Map<bool, Vec<i64>>, @id("app.org.n") n: i64 }
@id("app.made") fn made(n: i64) -> Org {
    let mut teams: Map<string, Team> = {};
    let mut by: Map<bool, Vec<i64>> = Map::new();
    let mut i = 0;
    while i < n {
        teams.insert(string_from_i64(i * 7 % 10), Team { name: "n", tags: ["x"] });
        let even = i % 2 == 0;
        if by.contains_key(even) { by[even].push(i); } else { by[even] = [i]; }
        i += 1;
    }
    Org { teams, by: by, n: n }
}
@id("app.closed") fn closed(org: own Org) -> i64 {
    let mut teams = org.teams;
    teams.remove("0");
    teams.len() as i64
}
@id("app.missing") fn missing() -> i64 {
    let org = made(12);
    org.teams["zz"].tags.len() as i64
}
@id("app.late") fn late() -> i64 {
    let mut org = made(12);
    org.teams["1"].tags.push("y");
    org.teams["1"].tags[5] = "z";
    org.teams.len() as i64
}
@id("app.sum") fn sum(org: borrow Org) -> i64 {
    let mut s = 0;
    if let Some(v) = org.by.get(true) { for x in v { s += x; } } else { s = 0 - 5; }
    s + org.teams["7"].tags.len() as i64
}
@id("app.main") fn main() -> i64 {
    let mut org = made(12);
    org.teams["7"].tags.push("q");
    org.teams["7"].name = "seven";
    org.teams.remove("4");
    let a = sum(org);
    let b = org.teams.len() as i64;
    let mut c = 0;
    for (k, t) in org.teams { if k == "7" { c += t.tags.len() as i64 * 100 + string_len(t.name) * 1000; } }
    a * 10000 + b + c + closed(org)
}
"#;

/// Identities that the file writes name the three parts; the removal of a row
/// that is not the last, a missing key and an index behind a change release
/// every owner once.
#[test]
fn a_map_of_rows_with_identities_balances_its_owners() {
    let text = canonical(ORG);
    for part in [
        "app.org.teams.at",
        "app.org.teams.keys",
        "app.org.teams.rows",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    default_prints(ORG, 325217, "");
    native_balances_owners(
        ORG,
        &[
            ("app.main", "ok|325217"),
            ("app.missing", "semaprax.map.v1|2"),
            ("app.late", "semaprax.vec.v1|2"),
        ],
    );
}

/// The map keeps its order when rows go and come back: the keys ascend.
#[test]
fn removed_rows_leave_the_order_of_the_keys() {
    default_prints(ORDER, 0, "a 1\nb 5\nd 4\n3\nfalse\n");
}

const ORDER: &str = r#"module app.order;
permit { process.stdout.write }
record Row { n: i64, name: string }
fn main() -> i64 {
    let mut m: Map<string, Row> = {"c": Row { n: 3, name: "c" }, "a": Row { n: 1, name: "a" }};
    m["d"] = Row { n: 4, name: "d" };
    m["b"] = Row { n: 2, name: "b" };
    m.remove("c");
    m.remove("zz");
    m.remove("b");
    m["b"] = Row { n: 5, name: "b" };
    for (key, row) in m { println("{} {}", key, row.n); }
    println(m.len());
    println(m.contains_key("c"));
    0
}
"#;

#[test]
fn a_use_without_a_form_names_one() {
    let refused = |body: &str| {
        let source = format!(
            "module app.no;\nrecord Team {{ points: i64, tags: Vec<string> }}\nrecord Org {{ teams: \
             Map<string, Team> }}\nfn made() -> Map<string, Team> {{ let m: Map<string, Team> = {{}}; m }}\n\
             fn show(teams: Map<string, Team>) -> usize {{ {body} }}\nfn main() -> i64 {{ 0 }}\n"
        );
        let error = parse(&source, Path::new("map_rows.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-T274", "{body}: {error}");
        error.help.unwrap_or_default()
    };
    for (body, help) in [
        ("teams.remove(\"a\"); 0usize", "let mut changed = m;"),
        ("made().len()", "let found = made("),
        ("let mut m = teams; m = made(); 0usize", "let next = "),
        ("let mut m = teams; m.clear(); 0usize", "m.contains_key(k)"),
        ("let t = teams.get(\"a\"); 0usize", "match m.get(k)"),
        (
            "let list: Vec<Map<string, Team>> = []; 0usize",
            "a field of a record",
        ),
        (
            "let m: Map<string, Team> = if true { made() } else { teams }; 0usize",
            "fill it there",
        ),
        (
            "match teams.get(\"a\" + \"b\") { Some(t) => 1usize, None => 0usize }",
            "let key = ",
        ),
        ("let o = Org { teams: made() }; 0usize", "stock: stock"),
    ] {
        let found = refused(body);
        assert!(found.contains(help), "{body}: {found}");
    }
}
