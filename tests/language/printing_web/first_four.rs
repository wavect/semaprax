//! Programs on recursive data and lists in records, written once without the
//! reference (#3058): the forms that stopped them, on the interpreter, native
//! C11 and the default web package, as written and as `fmt` prints them.

use super::default_prints;

/// `source` prints `stdout`, and so does the text that `fmt` prints for it,
/// which `fmt` leaves as it is.
fn runs(source: &str, stdout: &str) -> String {
    let printed = semaprax::formatted(source, "first.spx")
        .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    assert_eq!(
        semaprax::formatted(&printed, "first.spx").unwrap(),
        printed,
        "{source}"
    );
    default_prints(source, 0, stdout);
    default_prints(&printed, 0, stdout);
    printed
}

/// `Tree::Node { left: insert(left, k), key, right }`: a name alone is the
/// field and its value, as in a record.
#[test]
fn a_variant_value_takes_the_field_shorthand() {
    runs(
        "variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }\n\
         fn insert(t: Tree, k: i64) -> Tree { match t { Tree::Leaf => Tree::Node { left: Tree::Leaf, key: k, right: Tree::Leaf }, Tree::Node { left, key, right } => if k < key { Tree::Node { left: insert(left, k), key, right } } else { Tree::Node { left, key, right: insert(right, k) } } } }\n\
         fn show(t: Tree) { match t { Tree::Leaf => {} Tree::Node { left, key, right } => { show(left); print(\"{key} \"); show(right); } } }\n\
         fn depth(t: Tree) -> i64 { match t { Tree::Leaf => 0, Tree::Node { left, key, right } => 1 + max(depth(left), depth(right)) } }\n\
         fn main() { let mut t = Tree::Leaf; for k in [5, 2, 9, 1, 3] { t = insert(t, k); } show(t); println(depth(t)); let mut s = Tree::Leaf; for i in 0..200 { s = insert(s, i); } println(depth(s)); }\n",
        "1 2 3 5 9 3\n200\n",
    );
    // One field alone, and a block after a case without a payload.
    runs(
        "variant Wrap { One { value: i64 }, Zero }\n\
         fn main() { let value = 4; let w = Wrap::One { value }; let z = Wrap::Zero; let same = match z { Wrap::Zero => 1, Wrap::One { value: held } => held, }; let n = match w { Wrap::One { value: held } => held, Wrap::Zero => 0, }; println(\"{n} {same}\"); }\n",
        "4 1\n",
    );
}

/// `[3, 1].contains(3)`, `row.scores.sum()` and `v.iter().max()`: a method of
/// a list written in place, of a list in a field and of a list behind
/// `iter()`, where the largest element is an `Option`.
#[test]
fn methods_read_a_list_that_has_no_name() {
    runs(
        "fn main() { let c = 'a'; println(c.to_uppercase()); println('Q'.to_lowercase()); println([1.5]); let s = \"a b\"; println(s.split(\" \")); println([3, 1].contains(3)); println([3, 1].iter().max().unwrap_or(0)); }\n",
        "A\nq\n[1.5]\n[\"a\", \"b\"]\ntrue\n3\n",
    );
    runs(
        "record Team { name: string, scores: Vec<i64> }\n\
         fn main() {\n    let t = Team { name: \"a\", scores: [4, 9, 2] };\n    let v = [2.5, 1.5];\n    let e: Vec<i64> = [];\n    \
         println(t.scores.contains(9));\n    println(t.scores.sum());\n    println(t.scores.max());\n    println(t.scores.iter().min().unwrap_or(0));\n    \
         println(v.iter().count());\n    println(e.iter().max().unwrap_or(-1));\n    println(e.iter().max().is_none());\n    \
         println([\"a\", \"b\"].contains(\"b\"));\n    println([4, 5].len());\n    println([4, 5].iter().sum());\n    \
         let m = v.iter().max();\n    let top: f64 = m.unwrap_or(0.0);\n    println(top);\n    println(t.name);\n}\n",
        "true\n15\n9\n2\n2\n-1\ntrue\ntrue\n2\n9\n2.5\na\n",
    );
}

/// `v.iter().sum() as f64`: a conversion after a method whose result the
/// source shows. The program also prints a list that is a field and one
/// taken out of a field.
#[test]
fn a_conversion_follows_a_method_of_a_list() {
    runs(
        "record Student { name: string, scores: Vec<i64> }\n\
         fn average(v: Vec<i64>) -> f64 { if v.is_empty() { return 0.0; } v.iter().sum() as f64 / v.len() as f64 }\n\
         fn main() {\n    let mut class: Vec<Student> = [];\n    \
         class.push(Student { name: \"ann\", scores: [90, 80] }); class.push(Student { name: \"bob\", scores: [] });\n    \
         class[1].scores.push(70); class[0].scores[1] = 85; class[1].scores.sort();\n    \
         for s in class { println(\"{s.name}: {average(s.scores):.1}\"); }\n    \
         let mut one = Student { name: \"z\", scores: [3, 1, 2] }; one.scores.sort(); println(one.scores); one.scores = [7]; println(one.scores.len()); let two = Student { name: one.name, scores: [1, 2] }; println(two.scores);\n    \
         let taken = two.scores; println(taken.len());\n}\n",
        "ann: 87.5\nbob: 70.0\n[1, 2, 3]\n1\n[1, 2]\n2\n",
    );
    runs(
        "fn main() {\n    let v = [4, 2];\n    let f = [1.5, 2.5];\n    \
         println(v.iter().count() as f64);\n    println(v.iter().max().unwrap_or(0) as f64);\n    println([1, 2].sum() as f64);\n    \
         println(v.index_of(2) as f64);\n    println(f.iter().sum() as i64);\n    println(v.max() as f64 / v.len() as f64);\n}\n",
        "2.0\n4.0\n3.0\n1.0\n4\n2.0\n",
    );
}

/// `while let Chain::Cons { head, tail } = at { …; at = tail; }` walks a chain
/// of nodes; the value that reverses it uses the field shorthand. The name
/// `List` is the list of the prelude (`SPX-S113`), so the chain has another.
#[test]
fn a_while_let_walks_a_chain_of_nodes() {
    runs(
        "variant Chain { Nil, Cons { head: i64, tail: Chain } }\n\
         fn sum(l: Chain) -> i64 { let mut at = l; let mut t = 0; while let Chain::Cons { head, tail } = at { t += head; at = tail; } t }\n\
         fn rev(l: Chain) -> Chain { let mut out = Chain::Nil; let mut at = l; while let Chain::Cons { head, tail } = at { out = Chain::Cons { head, tail: out }; at = tail; } out }\n\
         fn main() { let mut l = Chain::Nil; for i in 1..=5 { l = Chain::Cons { head: i, tail: l }; } println(sum(l)); if let Chain::Cons { head, .. } = rev(l) { println(head); } }\n",
        "15\n1\n",
    );
    let refused = semaprax::check(
        "variant List { Nil, Cons { head: i64, tail: List } }\nfn main() -> i64 { 0 }\n",
        "list.spx",
    )
    .err()
    .unwrap();
    let renamed = refused
        .iter()
        .find(|item| item.code == "SPX-S113")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert!(
        renamed
            .help
            .as_deref()
            .is_some_and(|help| help.contains("rename this declaration")),
        "{renamed:?}"
    );
}

/// An arm of a match on a tree with a text ends in `if c { Ok(a) } else {
/// Err(b) }`, and the function gives a `Result<f64, string>`: the arms select
/// a number, with the condition as a guard, and a plain `if` builds the value.
/// `Ok(v) => println(v)` prints the `f64` that the result of a call holds.
#[test]
fn arms_build_a_result_of_a_float_from_a_tree_with_a_text() {
    let printed = runs(
        "variant Expr { Num { value: f64 }, Add { left: Expr, right: Expr }, Mul { left: Expr, right: Expr }, Var { name: string } }\n\
         fn eval(e: Expr, x: f64) -> Result<f64, string> { match e { Expr::Num { value } => Ok(value), Expr::Add { left, right } => { let a = eval(left, x)?; let b = eval(right, x)?; Ok(a + b) } Expr::Mul { left, right } => { let a = eval(left, x)?; let b = eval(right, x)?; Ok(a * b) } Expr::Var { name } => if name == \"x\" { Ok(x) } else { Err(\"unknown \" + name) } } }\n\
         fn show(e: Expr) -> string { match e { Expr::Num { value } => value.to_string(), Expr::Add { left, right } => \"(\" + show(left) + \" + \" + show(right) + \")\", Expr::Mul { left, right } => show(left) + \" * \" + show(right), Expr::Var { name } => name } }\n\
         fn main() { let e = Expr::Add { left: Expr::Num { value: 1.5 }, right: Expr::Mul { left: Expr::Var { name: \"x\" }, right: Expr::Num { value: 2.0 } } }; println(show(e)); match eval(e, 3.0) { Ok(v) => println(v), Err(m) => println(m) } match eval(Expr::Var { name: \"y\" }, 1.0) { Ok(v) => println(v), Err(m) => println(m) } }\n",
        "(1.5 + x * 2.0)\n7.5\nunknown y\n",
    );
    assert!(
        printed.contains("Expr::Var { name } if name == \"x\" =>"),
        "{printed}"
    );
}

/// The help of a refusal shows a form, and that form runs: a list of the
/// variant itself as a payload is a chain of a second variant, and a map of
/// records or of lists is a vector with the places in a map.
#[test]
fn the_forms_that_two_refusals_show_run() {
    let help = |source: &str, code: &str| {
        let found = match semaprax::check(source, "refused.spx") {
            Ok(_) => panic!("accepted\n{source}"),
            Err(found) => found,
        };
        let refusal = found
            .iter()
            .find(|item| item.code == code)
            .unwrap_or_else(|| panic!("{found:?}"));
        refusal.help.clone().unwrap_or_default()
    };
    let chained = help(
        "variant Json { Null, Num { n: f64 }, Text { s: string }, List { items: Vec<Json> } }\nfn main() -> i64 { 0 }\n",
        "SPX-T268",
    );
    assert!(
        chained.contains("`variant JsonList { End, Item { first: Json, rest: JsonList } }`"),
        "{chained}"
    );
    runs(
        "variant Json { Null, Num { n: f64 }, Text { s: string }, List { items: JsonList } }\n\
         variant JsonList { End, Item { first: Json, rest: JsonList } }\n\
         fn show(j: Json) -> string { match j { Json::Null => \"null\", Json::Num { n } => n.to_string(), Json::Text { s } => \"\\\"\" + s + \"\\\"\", Json::List { items } => \"[\" + show_items(items, true) + \"]\" } }\n\
         fn show_items(l: JsonList, first: bool) -> string { match l { JsonList::End => \"\", JsonList::Item { first: head, rest } => { let lead = if first { \"\" } else { \",\" }; lead + show(head) + show_items(rest, false) } } }\n\
         fn main() { println(show(Json::List { items: JsonList::Item { first: Json::Num { n: 1.0 }, rest: JsonList::Item { first: Json::Text { s: \"a\" }, rest: JsonList::Item { first: Json::Null, rest: JsonList::End } } } })); }\n",
        "[1.0,\"a\",null]\n",
    );
    // Records and lists of scalars are values (#3043); these are not.
    let records = help(
        "class Team { points: i64, }\nfn main() -> i64 { let mut m: Map<string, Team> = {}; 0 }\n",
        "SPX-T274",
    );
    assert!(
        records.contains("`m[key] = v.len() as i64; v.push(value);`"),
        "{records}"
    );
    let lists = help(
        "fn main() -> i64 { let mut g: Map<string, Vec<Vec<i64>>> = {}; 0 }\n",
        "SPX-T274",
    );
    assert!(
        lists.contains("`rows[m[key]].push(2);` and `rows[m[key]].len()`"),
        "{lists}"
    );
    runs(
        "record Team { name: string, points: i64 }\n\
         fn main() { let mut m: Map<string, i64> = {}; let mut v: Vec<Team> = []; m[\"a\"] = v.len() as i64; v.push(Team { name: \"ann\", points: 3 }); v[m[\"a\"]].points += 2; println(v[m[\"a\"]].points); let mut g: Map<string, i64> = {}; let mut rows: Vec<Vec<i64>> = []; g[\"x\"] = rows.len() as i64; rows.push([1]); rows[g[\"x\"]].push(2); println(rows[g[\"x\"]].len()); }\n",
        "5\n2\n",
    );
}
