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
        text.contains("let mut shop_items: Vec<Item> = shop.items;"),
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
        "record Mix { v: Vec<i64>, m: Map<string, i64> }\n",
        "    let m: Map<string, i64> = map_new<string, i64>(8usize);\n    \
         let mix = Mix { v: [1], m: m };\n    println(\"{}\", mix.v.len());",
        "SPX-T281",
        "a record holds vectors or maps, not both",
    );
    refused(
        "record Item { name: string }\nrecord Team { name: string, items: Vec<Item> }\n\
         record Org { teams: Vec<Team> }\n",
        "    let org = Org { teams: [] };\n    println(\"{}\", org.teams.len());",
        "SPX-T223",
        "`team: usize` in `record Item`",
    );
}
