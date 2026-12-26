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
        (
            r#"let t = teams.get_or("a" + "b", teams["a"]); 0usize"#,
            "let key = ",
        ),
        (
            r#"let n = teams.get("a").unwrap_or(teams["b"]).points; 0usize"#,
            "give it a name first",
        ),
        (
            r#"let mut m = teams; let t = m.get_or("a", { m.remove("a"); m["b"] }); 0usize"#,
            "evaluate the fallback before",
        ),
        (
            r#"let mut o = Org { teams: teams }; let t = o.teams.get("a").unwrap_or({
                o = Org { teams: {} }; teams["b"]
            }); 0usize"#,
            "evaluate the fallback before",
        ),
        ("let o = Org { teams: made() }; 0usize", "stock: stock"),
    ] {
        let found = refused(body);
        assert!(found.contains(help), "{body}: {found}");
    }
}

/// Grow through multiple reserves, replace a case, then move the last row
/// into a hole. Both the moved row and the replacement keep their payloads.
#[test]
fn a_map_of_cases_grows_and_matches_on_every_engine() {
    let source = r#"module app.shapes;
permit { process.stdout.write }
variant Shape { Circle { r: f64 }, Rect { w: f64, h: f64 } }
fn build(n: i64) -> Map<i64, Shape> {
    let mut shapes: Map<i64, Shape> = Map::new();
    for i in 0..n { shapes[i] = Shape::Circle { r: 1.25 }; }
    shapes.insert(1, Shape::Rect { w: 2.0, h: 3.5 });
    shapes.remove(2);
    shapes
}
fn total(shapes: Map<i64, Shape>) -> f64 {
    let mut sum = 0.0;
    for (key, shape) in shapes {
        sum += match shape {
            Shape::Circle { r } => r,
            Shape::Rect { w, h } => w * h,
        };
    }
    sum
}
fn main() -> i64 {
    let shapes = build(40);
    let last: f64 = match shapes[39] {
        Shape::Circle { r } => r,
        Shape::Rect { w, h } => w + h,
    };
    let count = shapes.len();
    let measured: f64 = total(shapes);
    println("{} {} {}", count, last, measured);
    0
}
"#;
    let text = canonical(source);
    for part in ["_rows: Vec<Shape>", "record MapOfI64ToShape"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    default_prints(source, 0, "39 1.25 54.5\n");
}

/// A recursive payload occupies one word in a vector and in a map row.
#[test]
fn a_record_holds_a_map_of_trees_on_every_engine() {
    let source = r#"module app.trees;
variant Tree { Leaf { value: i64 }, Node { left: Tree, right: Tree } }
@id("app.forest") record Forest { @id("app.forest.trees") trees: Map<string, Tree> }
fn sum(t: Tree) -> i64 {
    match t {
        Tree::Leaf { value } => value,
        Tree::Node { left, right } => sum(left) + sum(right),
    }
}
fn main() -> i64 {
    let mut trees: Map<string, Tree> = {};
    trees["a"] = Tree::Leaf { value: 5 };
    let first = trees["a"];
    trees["b"] = Tree::Node { left: first, right: first };
    let forest = Forest { trees: trees };
    sum(forest.trees["b"])
}
"#;
    let text = canonical(source);
    assert!(text.contains("app.forest.trees.rows"), "{text}");
    assert!(text.contains("_rows: Vec<Tree>"), "{text}");
    default_prints(source, 10, "");
}

/// Module paths have no receiver, even when the last words spell fields
/// with different map types. Real field accesses still expand normally.
#[test]
fn a_module_path_is_not_a_map_field_access() {
    let source = r#"module app.stock.rows;
record Row { n: i64 }
record Store { stock: Map<string, Row>, rows: Map<i64, Vec<i64>> }
fn main() -> i64 {
    let mut stock: Map<string, Row> = {};
    stock["a"] = Row { n: 9 };
    let rows: Map<i64, Vec<i64>> = {};
    let store = Store { stock: stock, rows: rows };
    store.stock["a"].n
}
"#;
    let text = canonical(source);
    assert!(text.contains("module app.stock.rows;"), "{text}");
    assert!(text.contains("stock_rows: Vec<Row>"), "{text}");

    let imported = source.replace(
        "module app.stock.rows;",
        "module app.stock.rows; use function @id(\"lib.read\") from lib.stock.rows as read;",
    );
    let parsed = parse(&imported, Path::new("paths.spx")).unwrap();
    let text = format::canonical(&parsed);
    assert!(text.contains("from lib.stock.rows as read"), "{text}");
}

/// A missing key must name the same row at lookup and insertion, even when
/// the value changes the key to one that already owns a different row.
#[test]
fn row_insertion_captures_the_key_before_evaluating_the_value() {
    let source = r#"module app.demo;
permit { process.stdout.write }
@id("app.row") record Row { @id("app.n") n: i64, }
@id("app.main") fn main() -> i64 {
    let mut m: Map<i64, Row> = {};
    let mut k = 1;
    m[k] = { k = 2; Row { n: 7 } };
    let answer = if m.contains_key(1) { 10 + k } else { k };
    m[(k)] = { k = 3; Row { n: 8 } };
    m.insert(k, { k = 2; Row { n: 9 } });
    println("{} {} {} {}", m.len(), m[1].n, m[2].n, m[3].n);
    m.set(k, { k = 1; Row { n: 10 } });
    println("{} {} {} {}", m.len(), m[1].n, m[2].n, m[3].n);
    let mut flags: Map<bool, Row> = {};
    let mut flag = false;
    flags.put(flag, { flag = true; Row { n: 11 } });
    println("{} {} {}", flag, flags.contains_key(true), flags[false].n);
    answer
}
"#;
    let text = canonical(source);
    assert_eq!(text, canonical(&source.replace("m[k] =", "m[(k)] =")));
    default_prints(source, 12, "3 7 8 9\n3 7 10 9\ntrue false 11\n");
}

/// A map fallback is an argument even on a hit. Keep the key and evaluate
/// the nested read once. A surrounding lazy boolean skips the entire call.
#[test]
fn row_fallback_runs_once_after_the_key() {
    let source = r#"module eager;
permit { process.stdout.write }
record Row { n: i64 }
fn main() -> i64 {
    let mut m: Map<i64, Row> = {};
    m[1] = Row { n: 7 };
    m[2] = Row { n: 3 };
    let mut seen = 0;
    let r: Row = m.get_or(1, { seen += m[2].n; Row { n: 0 } });
    println(r.n * 10 + seen);
    let mut k = 1;
    let s: Row = m.get(k).unwrap_or({ k = 2; seen += 4; Row { n: 0 } });
    println("{} {} {}", s.n, k, seen);
    let t: Row = m.get_or(9, { seen += 1; m[k] });
    println("{} {}", t.n, seen);
    let skipped = false && {
        let u: Row = m.get_or(1, { seen += 100; Row { n: 0 } });
        u.n == 7
    };
    println(skipped);
    seen
}
"#;
    canonical(source);
    default_prints(source, 8, "73\n7 2 7\n3 8\nfalse\n");
}

#[test]
fn row_fallback_releases_the_unselected_owner() {
    let source = r#"module app.fallback;
@id("app.row") record Row { @id("app.text") text: string }
@id("app.main") fn main() -> i64 {
    let mut m: Map<string, Row> = {};
    let mut other: Map<string, Row> = {};
    m["a"] = Row { text: "hit" };
    let a: Row = m.get("a").unwrap_or({
        other["a"] = Row { text: "saved" };
        Row { text: "unused" }
    });
    let b: Row = m.get_or("b", other.get_or("a", m["a"]));
    string_len(a.text) * 10 + string_len(b.text)
}
"#;
    canonical(source);
    default_prints(source, 35, "");
    native_balances_owners(source, &[("app.main", "ok|35")]);
}

/// Removing the first key moves the second row to slot zero. A new third
/// key then occupies its old slot. Each write must still target key two.
#[test]
fn row_writeback_follows_the_key_after_relocation() {
    let source = r#"module slot;
permit { process.stdout.write }
record Row { n: i64 }
record Table { rows: Map<i64, Row> }
fn field() -> i64 {
    let mut table = Table { rows: {} };
    table.rows[1] = Row { n: 1 };
    table.rows[2] = Row { n: 2 };
    let mut k = 2;
    table.rows[k].n += {
        table.rows.remove(1);
        k = 3;
        table.rows[k] = Row { n: 3 };
        7
    };
    table.rows[2].n * 10 + table.rows[3].n
}
fn wrapped() -> i64 {
    let mut groups: Map<i64, Vec<Row>> = {};
    groups[1] = [Row { n: 1 }];
    groups[2] = [Row { n: 2 }];
    groups[2].push(Row { n: {
        groups.remove(1);
        groups[3] = [Row { n: 3 }];
        9
    } });
    groups[2][1].n * 10 + groups[3][0].n
}
fn main() -> i64 {
    let mut m: Map<i64, Row> = {};
    m[1] = Row { n: 1 };
    m[2] = Row { n: 2 };
    m[2] = Row { n: {
        m.remove(1);
        m[3] = Row { n: 3 };
        9
    } };
    println("{} {}", field(), wrapped());
    m[4] = Row { n: { m[4] = Row { n: 1 }; 4 } };
    m[4] = Row { n: { m.remove(4); m[5] = Row { n: 5 }; 6 } };
    println("{} {} {}", m.len(), m[4].n, m[5].n);
    m[2].n * 10 + m[3].n
}
"#;
    canonical(source);
    default_prints(source, 93, "93 93\n4 6 5\n");
}

/// A field change requires its key at both ends. The value cannot create
/// an initially missing row or redirect the write to a replacement key.
#[test]
fn row_writeback_requires_the_key_before_and_after_the_change() {
    for body in [
        r#"m["b"].n = { m["b"] = Row { n: 2 }; 9 };"#,
        r#"m["a"].n = { m.remove("a"); m["c"] = Row { n: 3 }; 9 };"#,
    ] {
        let source = format!(
            r#"module slot;
record Row {{ n: i64 }}
fn main() -> i64 {{
    let mut m: Map<string, Row> = {{}};
    m["a"] = Row {{ n: 1 }};
    {body}
    0
}}
"#
        );
        canonical(&source);
        super::default_fails(&source, ["the map has no such key"; 2], "semaprax.map.v1 2");
    }
}
