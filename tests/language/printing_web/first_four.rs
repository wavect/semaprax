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
         fn main() { let value = 4; let w = Wrap::One { value }; let z = Wrap::Zero; let same = match z { Wrap::Zero => 1, Wrap::One { value } => value, }; let n = match w { Wrap::One { value } => value, Wrap::Zero => 0, }; println(\"{n} {same}\"); }\n",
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
