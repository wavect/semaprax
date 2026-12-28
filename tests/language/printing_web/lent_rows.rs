//! `out.push(row);` of a row that a loop lends pushes a copy (#3068).

use super::default_prints;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

const ROWS: &str = r#"record Sale { item: string, count: i64 }
record Point { x: i64, y: i64 }
record Team { scores: Vec<i64>, name: string }
record Book { n: i64, sales: Vec<Sale> }

fn large(sales: Vec<Sale>) -> Vec<Sale> {
    let mut found: Vec<Sale> = [];
    for sale in sales {
        if sale.count > 2 { found.push(sale); }
    }
    found
}

fn teams() {
    let all = [Team { scores: [1, 2], name: "a" }, Team { scores: [3], name: "b" }];
    let mut kept: Vec<Team> = [];
    for team in all {
        if team.scores.len() > 1 { kept.push(team); }
    }
    kept[0].scores.push(9);
    println("{kept.len()} {kept[0].name} {kept[0].scores.len()} {all[0].scores.len()}");
}

fn main() {
    let sales = [Sale { item: "pen", count: 5 }, Sale { item: "cap", count: 1 }, Sale { item: "bag", count: 3 }];
    let mut some = large(sales);
    println("{some.len()} {some[0].item} {some[1].item}");
    some[0].count = 7;
    println("{some[0].count} {sales[0].count}");
    let points = [Point { x: 1, y: 2 }, Point { x: 3, y: 4 }];
    let mut right = [];
    for point in points {
        if point.x > 1 { right.push(point); }
    }
    println("{right.len()} {right[0].y}");
    let mut open = [];
    for sale in sales { open.push(sale); }
    println(open[2].item);
    let mut book = Book { n: 0, sales: [] };
    for sale in sales {
        book.sales.push(sale);
        book.n += sale.count;
    }
    println("{book.n} {book.sales[1].item}");
    let mut last: Vec<Sale> = [Sale { item: "", count: 0 }];
    for sale in sales { last[0] = sale; }
    println(last[0].item);
    let mut pairs: Vec<Sale> = [];
    for a in sales {
        for b in sales {
            if a.count < b.count { pairs.push(a); pairs.push(b); }
        }
    }
    println("{pairs.len()} {pairs[0].item} {pairs[1].item} {pairs[5].item}");
    teams();
}
"#;

#[test]
fn a_lent_row_is_pushed_as_a_copy() {
    // Of 5, 1 and 3 the pairs that grow: (1, 5), (1, 3), (3, 5).
    default_prints(
        ROWS,
        0,
        "2 pen bag\n7 5\n1 4\nbag\n9 cap\nbag\n6 cap pen pen\n1 a 3 2\n",
    );
}

#[test]
fn fmt_prints_the_copy() {
    let path = Path::new("rows.spx");
    let program = parse(ROWS, path).unwrap();
    let text = format::canonical(&program);
    assert!(
        text.contains("vec_push<Sale>(found, vec_clone_at<Sale>(sales, "),
        "{text}"
    );
    assert!(
        text.contains("vec_push<Point>(right, vec_get<Point>(points, "),
        "{text}"
    );
    let again = parse(&text, path).unwrap();
    assert_eq!(text, format::canonical(&again));
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

/// A row under another name, and one that `borrow` lends, are no values.
#[test]
fn other_uses_of_a_whole_row_stay_refused() {
    for body in [
        "for sale in sales { let kept = sale; }",
        "for borrow sale in sales { out = vec_push<Sale>(out, sale); }",
    ] {
        let source = format!(
            "record Sale {{ item: string, count: i64 }}\nfn main() {{\n    \
             let sales = [Sale {{ item: \"pen\", count: 5 }}];\n    \
             let mut out: Vec<Sale> = [];\n    {body}\n    println(out.len());\n}}\n"
        );
        let program = parse(&source, Path::new("rows.spx")).unwrap();
        assert!(
            verify::verify(&program)
                .iter()
                .any(|item| item.code == "SPX-T284"),
            "{body}"
        );
    }
}
