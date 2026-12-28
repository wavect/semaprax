//! A rewrite that puts a new name beside an old one never lets a use read the
//! value of before a change (#3068): each program changes a value and reads it
//! at the end of a range, in a condition, a `match`, a template, a closure, a
//! field of the same name and an argument. A use that a rewrite does not see is
//! refused.

use super::default_prints;

/// Every place that reads `VALUE`, which is 5, with what it prints.
const READS: [(&str, &str); 14] = [
    ("for i in 0..VALUE { t += 1; } println(t);", "5\n"),
    ("for i in VALUE..8 { t += 1; } println(t);", "3\n"),
    ("for i in 0..=VALUE { t += 1; } println(t);", "6\n"),
    ("for i in 0..VALUE + 1 { t += 1; } println(t);", "6\n"),
    (
        "for i in (0..VALUE).rev() { t = t * 10 + i; } println(t);",
        "43210\n",
    ),
    ("while t < VALUE { t += 1; } println(t);", "5\n"),
    (
        "if 4 < VALUE { println(\"more\"); } else { println(\"less\"); }",
        "more\n",
    ),
    (
        "match VALUE { 2 => println(\"old\"), 5 => println(\"new\"), _ => println(\"other\"), }",
        "new\n",
    ),
    ("println(\"{VALUE} {VALUE + 1}\");", "5 6\n"),
    ("println(f\"{VALUE}\");", "5\n"),
    ("let p = Pair { n: VALUE, k: 1 }; println(p.n);", "5\n"),
    ("println(twice(VALUE) - VALUE);", "5\n"),
    (
        "let xs = [1, 4, 7].filter(|x| x < VALUE); println(xs.len());",
        "2\n",
    ),
    ("let xs = [VALUE, 0, VALUE]; println(xs[2]);", "5\n"),
];

const DECLARATIONS: &str = "record Shop { n: i64, items: Vec<i64>, name: string }
record Pair { n: i64, k: i64 }
fn made() -> Shop { Shop { n: 2, items: [1], name: \"a\" } }
fn twice(n: i64) -> i64 { n * 2 }
";

#[test]
fn a_record_that_changed_is_read_after_the_change() {
    for (read, printed) in READS {
        let read = read.replace("VALUE", "shop.n");
        let local = format!(
            "{DECLARATIONS}fn main() {{ let mut shop = made(); shop.n += 3; shop.items.push(4); let mut t = 0; {read} }}\n"
        );
        default_prints(&local, 0, printed);
        let parameter = format!(
            "{DECLARATIONS}fn show(shop: own Shop) {{ shop.n += 3; shop.items.push(4); let mut t = 0; {read} }}\nfn main() {{ show(made()); }}\n"
        );
        default_prints(&parameter, 0, printed);
    }
}

#[test]
fn a_parameter_that_changed_is_read_after_the_change() {
    for (read, printed) in READS {
        let read = read.replace("VALUE", "n");
        let source = format!(
            "{DECLARATIONS}fn show(n: i64) {{ n += 3; let mut t = 0; {read} }}\nfn main() {{ show(2); }}\n"
        );
        default_prints(&source, 0, printed);
    }
}

#[test]
fn a_list_that_grew_is_read_after_the_change() {
    default_prints(
        "fn main() {
    let mut xs = [1, 2];
    xs.push(3);
    let mut t = 0;
    for i in 0..xs.len() { t += xs[i]; }
    for i in 0..xs[2] { t += 10; }
    println(\"{t} {xs.len()}\");
}
",
        0,
        "36 3\n",
    );
}

/// A branch or an arm of one value changes a field, and the next value of the
/// same statement reads it. Nothing behind the statement uses the record.
#[test]
fn a_value_reads_what_a_branch_of_the_one_before_it_changed() {
    let branch = "if shop.n > 1 { shop.n += 3; 1 } else { 2 }";
    let arm = "match shop.items[0] { 1 => { shop.n += 3; 1 } _ => shop.n, }";
    let last = "match shop.items[0] { 7 => shop.n, _ => { shop.n += 3; 1 }, }";
    for first in [branch, arm, last] {
        for (statement, printed) in [
            (format!("println(\"{{}} {{}}\", {first}, shop.n);"), "1 5\n"),
            (format!("println(second({first}, shop.n));"), "5\n"),
            (
                format!("println(field(Pair {{ n: {first}, k: shop.n }}));"),
                "5\n",
            ),
            (
                format!("let t = ({first}) * 10 + shop.n; println(t);"),
                "15\n",
            ),
            (
                format!("let t = if true {{ ({first}) + shop.n }} else {{ shop.n }}; println(t);"),
                "6\n",
            ),
        ] {
            let source = format!(
                "{DECLARATIONS}fn second(a: i64, b: i64) -> i64 {{ b }}
fn field(p: Pair) -> i64 {{ p.k }}
fn show(shop: own Shop) {{ {statement} }}
fn main() {{ show(made()); let mut shop = made(); {statement} }}\n"
            );
            default_prints(&source, 0, &printed.repeat(2));
        }
    }
}

/// The binding of an arm hides an outer value of its name, in the arm only.
#[test]
fn an_arm_reads_its_own_binding() {
    for (value, printed) in [
        ("if 5 < n { 1 } else { 2 }", "72\n"),
        ("match n { 3 => 1, _ => 2, }", "71\n"),
        ("{ let mut a = 0; while a < n { a += 1; } a }", "73\n"),
        ("{ let mut a = 0; for i in 0..n { a += 1; } a }", "73\n"),
        ("{ let p = Pair { n: n, k: 1 }; p.n }", "73\n"),
        ("twice(n)", "76\n"),
    ] {
        let source = format!(
            "{DECLARATIONS}fn show(c: Option<i64>) -> i64 {{
    let n = 7;
    let v = match c {{ Some(n) => {value}, None => {{ return 0; }}, }};
    n * 10 + v
}}
fn main() {{ println(show(Some(3))); }}
"
        );
        default_prints(&source, 0, printed);
    }
}

/// A row of a map of records that changed.
#[test]
fn a_row_of_a_map_is_read_after_the_change() {
    default_prints(
        "record Pair { n: i64, k: i64 }
fn main() {
    let mut m: Map<string, Pair> = {};
    m[\"a\"] = Pair { n: 2, k: 1 };
    m[\"a\"].n += 3;
    let mut t = 0;
    for i in m[\"a\"].k..m[\"a\"].n { t += 1; }
    let n = m[\"a\"].n;
    println(\"{t} {n}\");
}
",
        0,
        "4 5\n",
    );
}

#[test]
fn an_arm_that_prints_binds_the_name_of_the_let() {
    let source = r#"fn show(c: Option<i64>) -> i64 {
    let n = match c { Some(n) => { println("{} {}", n, 1); n * 2 }, None => { return 9; }, };
    n + 1
}
fn main() { println(show(Some(4))); println(show(None)); }
"#;
    default_prints(source, 0, "4 1\n9\n9\n");
    let path = std::path::Path::new("arm.spx");
    let program = semaprax::check(source, path).unwrap();
    let canonical = semaprax::format::canonical(&program);
    let again = semaprax::check(&canonical, path).unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    assert_eq!(
        semaprax::graph::to_json(&program).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
}

#[test]
fn an_arm_that_prints_renames_captured_operands_but_keeps_outer_uses() {
    // The label is literal text. Only the field reads the shadowing payload.
    let source = r#"fn show(c: Option<i64>) -> i64 {
    let n = 7;
    let v = match c { Some(n) => { println("n = {n}"); n * 2 }, None => { return 9; }, };
    n * 10 + v
}
fn main() { println(show(Some(4))); }
"#;
    default_prints(source, 0, "n = 4\n78\n");
    let typo = source.replace("{n}", "{nmae}");
    let error = semaprax::parse(&typo, "unknown.spx").unwrap_err();
    assert_eq!(error.code, "SPX-T204");
    assert!(error.message.contains("nmae"));
}
