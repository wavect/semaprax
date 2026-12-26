//! A record that owns texts, vectors or maps, changed where it stands
//! (`parser/field_changes.rs`), on the interpreter, native C11 and the default
//! web package.

use super::default_prints;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const SHOP: &str = r#"@id("i") record Item { @id("i.name") name: string, @id("i.qty") qty: i64 }
@id("s") record Shop {
    @id("s.name") name: string,
    @id("s.items") items: Vec<Item>,
    @id("s.names") names: Vec<string>,
    @id("s.n") n: i64,
}
@id("made") fn made() -> Shop
{
    Shop { name: "z", items: [Item { name: "k", qty: 2 }], names: ["q"], n: 1 }
}
@id("shown") fn shown(shop: borrow Shop) -> i64 { i64_from_usize(shop.items.len()) + shop.n }
@id("total") fn total(shop: borrow Shop) -> i64
{
    let mut sum = shop.n;
    for item in shop.items { sum += item.qty; }
    sum
}
@id("grown") fn grown(shop: own Shop, x: i64) -> Shop
{
    shop.items.push(Item { name: "g", qty: x });
    if x > 5 { return shop; }
    for i in 0..3 { shop.items.push(Item { name: "h", qty: i }); shop.n += 1; }
    shop
}
"#;

fn source(declarations: &str, body: &str) -> String {
    format!(
        "module m;\n\npermit {{ process.stdout.write }}\n\n{declarations}\n@id(\"m.main\")\n\
         fn main() -> i64\n    uses {{ process.stdout.write }}\n{{\n{body}\n    0\n}}\n"
    )
}

/// `body` and its explicit text print `stdout` and are one program.
fn prints(declarations: &str, body: &str, stdout: &str) -> String {
    let path = Path::new("changes.spx");
    let source = source(declarations, body);
    let program = parse(&source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let text = format::canonical(&program);
    let again = parse(&text, path).unwrap_or_else(|error| panic!("{error}\n{text}"));
    assert_eq!(format::canonical(&again), text);
    assert_eq!(
        graph::to_json(&again).unwrap(),
        graph::to_json(&program).unwrap()
    );
    default_prints(&source, 0, stdout);
    default_prints(&text, 0, stdout);
    text
}

fn refusals(declarations: &str, body: &str) -> Vec<Diagnostic> {
    match parse(&source(declarations, body), Path::new("changes.spx")) {
        Err(error) => vec![error],
        Ok(program) => verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect(),
    }
}

/// The refusal with `code` names `form`.
fn refused(declarations: &str, body: &str, code: &str, form: &str) {
    let found = refusals(declarations, body);
    let helps = |row: &Diagnostic| row.help.as_deref().is_some_and(|help| help.contains(form));
    assert!(
        found.iter().any(|row| row.code == code && helps(row)),
        "{body}: {found:?}"
    );
}

#[test]
fn a_list_in_a_record_changes_where_it_stands() {
    let text = prints(
        SHOP,
        r#"    let mut shop = made();
    shop.items.push(Item { name: "b", qty: 3 });
    shop.items[0].qty -= 1;
    for i in 0..3 {
        shop.items.push(Item { name: "c", qty: i });
        shop.n += 1;
        shop.name += "!";
    }
    shop.items[1] = Item { name: "a", qty: 7 };
    shop.items.sort_by("name");
    shop.items.pop();
    shop.names.push("x");
    shop.names[0] = "y";
    for item in shop.items { println("{item.name} {item.qty}"); }
    println("{} {}", shop.items[0].name, shop.items.len());
    println("{} {}", shown(shop), shop.name);
    shop.items.push(Item { name: "z", qty: 3 });
    println("{}", shown(shop));
    shop = grown(shop, 1);
    println("{}", shown(shop));"#,
        "a 7\nc 0\nc 1\nc 2\na 4\n8 z!!!\n9\n16\n",
    );
    // The list moves out of the record and back: nothing copies it.
    assert!(
        text.contains("let mut shop_items: Vec<Item> = shop_1.items;"),
        "{text}"
    );
    assert!(!text.contains("vec_clone_at<Item>(shop_items"), "{text}");
}

#[test]
fn the_value_of_a_change_reads_the_record_as_it_was() {
    prints(
        SHOP,
        r#"    let mut shop = made();
    shop.n = total(shop);
    if total(shop) > 3 { shop.items.push(Item { name: "new", qty: shop.n }); }
    println("{} {}", total(shop), shop.items[1].name);
    shop.items.push(Item { name: "sum", qty: total(shop) });
    println("{} {}", shop.items[2].qty, shop.n);"#,
        "8 new\n8 3\n",
    );
}

#[test]
fn a_branch_that_nothing_follows_ends_with_the_record() {
    let arms = r#"@id("arms") fn arms(shop: own Shop, w: i64) -> Shop
{
    if w > 2 { shop.items.push(Item { name: "g", qty: w }); shop.n = w; shop } else { shop }
}
"#;
    prints(
        &format!("{SHOP}{arms}"),
        r#"    let shop = grown(made(), 9);
    println("{}", shown(shop));
    let more = arms(arms(shop, 4), 0);
    println("{}", shown(more));"#,
        "3\n7\n",
    );
}

#[test]
fn a_map_in_a_record_is_read_changed_and_visited() {
    let bag = r#"@id("b") record Bag {
    @id("b.counts") counts: Map<string, i64>,
    @id("b.names") names: Map<i64, string>,
    @id("b.n") n: i64,
}
@id("at") fn at(bag: borrow Bag, k: string) -> i64 { bag.counts[k] }
"#;
    let made = r#"    let mut counts: Map<string, i64> = map_new<string, i64>(8usize);
    let mut names: Map<i64, string> = map_new<i64, string>(8usize);
"#;
    prints(
        bag,
        &format!(
            r#"{made}    let mut bag = Bag {{ counts: counts, names: names, n: 1 }};
    bag.counts["a"] = 1;
    bag.names[3] = "x";
    for i in 0..3 {{ bag.counts["a"] = bag.counts["a"] + i; bag.n += 1; }}
    for (k, v) in bag.counts {{ println("{{k}} {{v}}"); }}
    println("{{}} {{}} {{}}", at(bag, "a"), bag.names[3], bag.n);"#
        ),
        "a 4\n4 x 4\n",
    );
    // A loop over a map asks for no `let mut`.
    prints(
        bag,
        &format!(
            r#"{made}    counts["a"] = 1;
    let bag = Bag {{ counts: counts, names: names, n: 1 }};
    for (k, v) in bag.counts {{ println("{{k}} {{v}}"); }}
    println("{{}}", bag.n);"#
        ),
        "a 1\n1\n",
    );
}

/// The records have no identities: the file gives them to the record that holds
/// the one with a list too.
#[test]
fn a_list_two_levels_deep_changes() {
    prints(
        "record Inner { scores: Vec<i64>, k: i64 }\nrecord Outer { name: string, inner: Inner }\n",
        r#"    let mut outer = Outer { name: "a", inner: Inner { scores: [1], k: 2 } };
    for i in 0..2 { outer.inner.scores.push(i); outer.inner.k += 1; }
    println("{} {} {}", outer.inner.scores.len(), outer.name, outer.inner.k);"#,
        "3 a 4\n",
    );
    prints(
        "record Team { scores: Vec<i64>, k: i64 }\nrecord Org { teams: Vec<Team>, n: i64 }\n\
         @id(\"size\") fn size(org: borrow Org) -> usize { org.teams[0].scores.len() }\n",
        r#"    let mut org = Org { teams: [Team { scores: [1], k: 2 }], n: 1 };
    org.teams[0].scores.push(4);
    org.teams[0].scores[0] = 7;
    for i in 0..2 { org.teams[0].scores.push(i); }
    println("{} {}", org.teams[0].scores[0], size(org));"#,
        "7 4\n",
    );
}

/// `len` and an index of a vector of Copy records in a field were `SPX-W110` in
/// a web package.
#[test]
fn a_loop_reads_the_records_in_a_field() {
    prints(
        r#"@id("i") record Item { @id("i.name") name: string, @id("i.qty") qty: i64 }
@id("p") record Pt { @id("p.x") x: i64, @id("p.y") y: i64 }
@id("s") record Shop { @id("s.items") items: Vec<Item>, @id("s.pts") pts: Vec<Pt> }
@id("all") fn all(shop: borrow Shop) -> i64
    uses { process.stdout.write }
{
    let mut sum = 0;
    for item in shop.items { println("{} {}", item.name, item.qty); sum += item.qty; }
    for (i, p) in shop.pts.enumerate() { println("{} {} {}", i, p.x, p.y); sum += p.x; }
    sum + shop.pts[0].y
}
"#,
        r#"    let items = [Item { name: "a", qty: 2 }, Item { name: "b", qty: 3 }];
    let shop = Shop { items: items, pts: [Pt { x: 1, y: 2 }] };
    println("{} {}", all(shop), shop.pts.len());"#,
        "a 2\nb 3\n0 1 2\n8 1\n",
    );
}

#[test]
fn rows_that_hold_a_vector_grow_with_a_push() {
    let text = prints(
        "record Team { name: string, scores: Vec<i64>, k: i64 }\n",
        r#"    let mut grid = [[1]];
    for i in 0..20 { grid.push([i, i]); }
    println("{} {}", grid.len(), grid[20][1]);
    let mut teams: Vec<Team> = [Team { name: "a", scores: [1], k: 1 }];
    for i in 0..9 { teams.push(Team { name: "b", scores: [i], k: i }); }
    println("{} {} {}", teams.len(), teams[9].scores[0], teams[9].name);"#,
        "21 19\n10 8 b\n",
    );
    assert!(text.contains("vec_reserve_owned<Vec<i64>>(grid"), "{text}");
}

#[test]
fn what_has_no_form_is_refused_with_one() {
    let shop = |lines: &str| format!("    let mut shop = made();\n    {lines}");
    refused(
        SHOP,
        &shop("for i in 0..2 { shop.n += i; println(\"{}\", shown(shop)); }"),
        "SPX-P106",
        "f(shop.n)",
    );
    refused(
        SHOP,
        &shop("for i in 0..2 { shop.n += i; shop = grown(shop, i); } println(\"{}\", shop.n);"),
        "SPX-P106",
        "`shop",
    );
    // Without a change of a field the verifier refuses the assignment itself.
    let found = refusals(
        SHOP,
        &shop("for i in 0..2 { shop = grown(shop, i); } println(\"{}\", shop.n);"),
    );
    assert!(found.iter().any(|row| row.code == "SPX-U105"), "{found:?}");
    refused(
        SHOP,
        "    let shop = made();\n    shop.names.push(\"x\");",
        "SPX-T203",
        "`shop.names.push(x);` changes the vector where it stands",
    );
    refused(
        "record Item { parts: Vec<i64> }\nrecord Team { name: string, items: Vec<Item> }\n\
         record Org { teams: Vec<Team> }\n",
        "    let org = Org { teams: [] };\n    println(\"{}\", org.teams.len());",
        "SPX-T223",
        "`team: usize` in `record Item`",
    );
}

const STORE: &str = r#"@id("i") record Item { @id("i.name") name: string, @id("i.qty") qty: i64 }
@id("s") record Store {
    @id("s.items") items: Vec<Item>,
    @id("s.index") index: Map<string, i64>,
    @id("s.name") name: string,
}
@id("made") fn made() -> Store
{
    let mut index: Map<string, i64> = map_new<string, i64>(8usize);
    index["a"] = 7;
    Store { items: [Item { name: "k", qty: 2 }], index: index, name: "s" }
}
@id("size") fn size(index: borrow Map<string, i64>) -> i64 { i64_from_usize(index.len()) }
@id("total") fn total(store: borrow Store) -> i64
{
    let mut sum = 0;
    for item in store.items { sum += item.qty; }
    sum + store.index["a"] + size(store.index)
}
@id("grown") fn grown(store: own Store, x: i64) -> Store
{
    store.items.push(Item { name: "g", qty: x });
    if x > 5 { return store; }
    store.index["b"] = x;
    store
}
@id("ended") fn ended(store: own Store) -> i64
{
    match own store {
        Store { items, index, name } =>
            i64_from_usize(vec_len<Item>(items)) + size(index) + string_len(name),
    }
}
"#;

/// The state of a program: a list, an index of it and a text in one record.
#[test]
fn a_record_owns_a_list_beside_a_map() {
    prints(
        STORE,
        r#"    let mut store = made();
    println("{} {}", total(store), size(store.index));
    for i in 0..3 {
        store.items.push(Item { name: "x", qty: i });
        store.index["a"] = i;
        store.name += "!";
    }
    store.items[0].qty += 1;
    println("{} {} {}", total(store), store.items.len(), store.index.len());
    store = grown(store, 9);
    println("{}", total(store));
    store = grown(store, 1);
    for (k, v) in store.index { println("{k} {v}"); }
    println("{} {}", store.name, total(store));
    println("{}", ended(store));"#,
        "10 1\n9 4 1\n18\na 2\nb 1\ns!!! 20\n12\n",
    );
    // A set beside a list, in a record of a record, dropped whole.
    prints(
        r#"@id("a") record Inner { @id("a.seen") seen: Set<i64>, @id("a.list") list: Vec<string> }
@id("b") record Outer { @id("b.inner") inner: Inner, @id("b.n") n: i64 }
@id("count") fn count(outer: borrow Outer) -> i64
{
    i64_from_usize(outer.inner.seen.len()) + i64_from_usize(outer.inner.list.len()) + outer.n
}
"#,
        r#"    let mut seen: Set<i64> = set_new<i64>(4usize);
    seen.add(3);
    seen.add(3);
    let outer = Outer { inner: Inner { seen: seen, list: ["a", "b"] }, n: 4 };
    println("{}", count(outer));"#,
        "7\n",
    );
}

/// The members of each team are records of scalars; a vector of texts in a row
/// has no storage yet.
#[test]
fn a_list_of_records_changes_in_its_row() {
    let org = "record Member { rank: i64, paid: bool }\n\
               record Team { name: string, members: Vec<Member> }\n\
               record Org { teams: Vec<Team>, index: Map<string, i64> }\n";
    prints(
        org,
        r#"    let mut index: Map<string, i64> = map_new<string, i64>(8usize);
    index["a"] = 0;
    let mut org = Org { teams: [], index: index };
    for i in 0..3 { org.teams.push(Team { name: "t", members: [] }); }
    let at = 1;
    org.teams[at].members.push(Member { rank: 5, paid: false });
    for i in 0..4 { org.teams[at].members.push(Member { rank: i, paid: true }); }
    org.teams[at].members[0].rank -= 1;
    org.teams[0].members.push(Member { rank: 8, paid: false });
    org.teams[at].members.pop();
    let mut sum = 0;
    for team in org.teams { for m in team.members { if m.paid { sum += 10; } sum += m.rank; } }
    println("{} {} {}", sum, org.teams[at].members.len(), org.teams.len());
    println("{}", org.index["a"]);"#,
        "45 4 3\n0\n",
    );
    refused(
        "record Member { tags: Vec<Vec<i64>>, rank: i64 }\n",
        "    let team: Vec<Member> = [];\n    println(\"{}\", team.len());",
        "SPX-T281",
        "record MemberRow { member: usize, value: Vec<i64> }",
    );
}

/// One field of a record in a list of a row, with a value that reads the rows.
#[test]
fn a_field_two_lists_deep_is_assigned() {
    let team = "record Member { id: i64, rank: i64 }\n\
                record Team { name: string, members: Vec<Member> }\n\
                record Org { teams: Vec<Team> }\n";
    prints(
        team,
        r#"    let mut org = Org { teams: [] };
    org.teams.push(Team { name: "a", members: [] });
    org.teams.push(Team { name: "b", members: [Member { id: 1, rank: 5 }] });
    org.teams[0].members.push(Member { id: 2, rank: 3 });
    org.teams[1].members[0].rank -= 1;
    org.teams[0].members[0].id = org.teams[1].members[0].rank + 10;
    for i in 0..2 { org.teams[i].members[0].rank += i; }
    for t in org.teams { println("{t.name} {t.members[0].id} {t.members[0].rank}"); }"#,
        "a 14 3\nb 1 5\n",
    );
    prints(
        team,
        r#"    let mut teams = [Team { name: "a", members: [Member { id: 1, rank: 5 }] }];
    let at = 0;
    teams[at].members[at + 0].rank = 9;
    teams[0].members[0].rank *= teams[0].members[0].id + 1;
    println("{} {}", teams[0].members[0].rank, teams[0].members.len());"#,
        "18 1\n",
    );
}

/// Texts, and records with texts, in a list of a row: each change copies the row
/// with them once, and every read outside a loop too.
#[test]
fn a_list_of_owning_records_changes_in_its_row() {
    let team = "record Member { name: string, rank: i64 }\n\
                record Team { name: string, members: Vec<Member>, tags: Vec<string> }\n\
                record Org { teams: Vec<Team> }\n";
    prints(
        team,
        r#"    let mut org = Org { teams: [] };
    org.teams.push(Team { name: "a", members: [], tags: ["t"] });
    org.teams.push(Team { name: "b", members: [], tags: ["t"] });
    let at = 1;
    org.teams[at].members.push(Member { name: "ann", rank: 5 });
    org.teams[at].members.push(Member { name: "bob", rank: 2 });
    org.teams[0].members.push(Member { name: "cy", rank: 9 });
    org.teams[at].members[0].rank -= 1;
    org.teams[at].members[1] = Member { name: "dee", rank: 7 };
    org.teams[at].tags.push("z");
    org.teams[at].tags[0] = "x";
    org.teams[at].tags[1] += "y";
    org.teams[0].tags.clear();
    println("{} {}", org.teams[at].members[1].name, org.teams[at].tags.join("+"));
    println("{} {}", org.teams[at].tags[0], org.teams[0].tags.len());
    for team in org.teams {
        for m in team.members { println("{team.name} {m.name} {m.rank}"); }
        for t in team.tags { println(t); }
    }
    org.teams[at].tags.sort();
    org.teams[at].members.pop();
    println("{} {}", org.teams[at].members.len(), org.teams[at].tags[1]);"#,
        "dee x+zy\nx 0\na cy 9\nb ann 4\nb dee 7\nx\nzy\n1 zy\n",
    );
}

/// `{}` in a field, as an argument and as a result has the map type of its place.
#[test]
fn an_empty_map_takes_the_type_of_its_place() {
    let text = prints(
        "record Item { name: string, qty: i64 }\n\
         record Store { items: Vec<Item>, index: Map<string, i64>, seen: Map<i64, bool>, title: string }\n\
         @id(\"size\") fn size(m: borrow Map<string, i64>) -> i64 { map_len(m) }\n\
         @id(\"seen\") fn seen(n: i64, m: own Map<i64, bool>) -> i64 { n + map_len<i64, bool>(m) }\n\
         @id(\"none\") fn none() -> Map<i64, string> { {} }\n\
         @id(\"some\") fn some(n: i64) -> Map<i64, string>\n{\n    \
             if n == 0 { return {}; }\n    let m: Map<i64, string> = {};\n    \
             map_set<i64, string>(m, n, \"x\")\n}\n",
        r#"    let mut s = Store { items: [], index: {}, seen: {}, title: "s" };
    for n in ["pen", "ink", "map"] { s.index[n] = s.items.len(); s.items.push(Item { name: n, qty: 2 }); }
    s.seen[4] = true;
    s.items[1].qty += 5;
    let at = s.index["ink"];
    println("{} {} {} {}", s.items[at].qty, s.items.len(), s.index.len(), s.seen.len());
    println("{} {} {}", size({}), size({"a": 1}), seen(3, {}));
    let a = none();
    let b = some(0);
    let c = some(7);
    println("{} {} {}", a.len(), b.len(), c.len());"#,
        "7 3 3 1\n0 1 3\n0 0 1\n",
    );
    assert!(text.contains("map_new<i64, bool>("), "{text}");
}

/// `0..shop.n` reads the field that changed, not the one of before.
#[test]
fn a_range_ends_at_the_changed_field() {
    let text = prints(
        SHOP,
        "    let mut shop = made();
    shop.n += 4;
    shop.names.push(\"r\");
    let mut seen = 0;
    for i in 0..shop.n { seen += 1; }
    for i in shop.n..7 { seen += 10; }
    println(seen);",
        "25\n",
    );
    assert!(text.contains("shop_n"), "{text}");
}

#[test]
fn vector_record_renewal_preserves_the_graph_and_the_rebuilt_fields() {
    let source = include_str!("../../fixtures/vector-record-renewal.spx");
    let path = Path::new("app.spx");
    let program = semaprax::check(source, path).unwrap();
    let text = format::canonical(&program);
    let again = semaprax::check(&text, path).unwrap();
    assert_eq!(format::canonical(&again), text);
    let json = graph::to_json(&program).unwrap();
    assert_eq!(graph::to_json(&again).unwrap(), json);
    assert!(json.contains(r#""kind":"reserve-renewal""#));
    assert!(json.contains(r#""kind":"renew""#));
    default_prints(source, 42, "");
    default_prints(&text, 42, "");
}

#[test]
fn vector_record_renewal_refuses_a_second_vector_owner() {
    let found = refusals(
        r#"@id("pair") record Pair {
    @id("pair.a") a: Vec<i64>, @id("pair.b") b: Vec<i64>,
}
@id("step") fn step(p: own Pair, i: i64) -> Pair { p }"#,
        "    let mut p = Pair { a: [1], b: [2] };\n    for i in 0..2 { p = step(p, i); }",
    );
    assert!(found.iter().any(|row| row.code == "SPX-U105"), "{found:?}");
}
