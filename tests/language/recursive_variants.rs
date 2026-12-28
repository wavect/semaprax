//! Recursive Variants v1 (`docs/RECURSIVE-VARIANTS-V1.md`) on the interpreter,
//! native C11 and Web packages.

use super::web_command_input::{Program, RUN};
use crate::backend_tools::command_available;
use std::path::Path;
use std::process::Command;

const HEAD: &str = "module cli.probe;\n\npermit { process.args.read, process.stdout.write }\n\n";

const TREE: &str = "variant Tree {
    Leaf,
    Node { left: Tree, key: i64, right: Tree },
}

fn insert(tree: Tree, key: i64) -> Tree {
    match tree {
        Tree::Leaf => Tree::Node { left: Tree::Leaf, key: key, right: Tree::Leaf },
        Tree::Node { left, key: here, right } => if key < here {
            Tree::Node { left: insert(left, key), key: here, right: right }
        } else {
            if key > here { Tree::Node { left: left, key: here, right: insert(right, key) } } else { tree }
        },
    }
}
";

const ITEMS: &str = "variant Items {
    End,
    Item { value: i64, next: Items },
}

fn total(items: Items) -> i64 {
    let mut at = items;
    let mut total = 0;
    let mut open = true;
    while open {
        match at {
            Items::End => { open = false; },
            Items::Item { value, next } => { total += value; at = next; },
        }
    }
    total
}
";

fn prints(source: &str, stdout: &str) {
    Program::new(&format!("{HEAD}{source}")).gives(&[], b"", (0, "", stdout));
}

#[test]
fn a_search_tree_grows_in_a_loop_and_shares_its_branches() {
    let source = format!(
        "{TREE}
fn walk(tree: Tree) uses {{ process.stdout.write }} {{
    match tree {{
        Tree::Leaf => {{}},
        Tree::Node {{ left, key, right }} => {{
            walk(left);
            println(\"{{}}\", key);
            walk(right);
        }},
    }}
}}

fn size(tree: Tree) -> i64 {{
    match tree {{
        Tree::Leaf => 0,
        Tree::Node {{ left, key: _key, right }} => size(left) + 1 + size(right),
    }}
}}

record Index {{ root: Tree, changes: i64 }}

fn added(index: Index, key: i64) -> Index {{
    Index {{ root: insert(index.root, key), changes: index.changes + 1 }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut root = Tree::Leaf;
    for key in [5, 2, 8, 1, 9, 3, 5] {{
        root = insert(root, key);
    }}
    walk(root);
    let before = root;
    let mut index = Index {{ root: root, changes: 0 }};
    for key in [7, 4] {{
        index = added(index, key);
    }}
    println(\"{{}} {{}} {{}}\", size(before), size(index.root), index.changes);
    0
}}
"
    );
    prints(&source, "1\n2\n3\n5\n8\n9\n6 8 2\n");
}

#[test]
fn expressions_are_built_and_evaluated() {
    prints(
        "variant Expr {
    Num { value: i64 },
    Add { left: Expr, right: Expr },
    Mul { left: Expr, right: Expr },
    Less { left: Expr, right: Expr, yes: bool },
}

fn evaluate(expr: Expr) -> i64 {
    match expr {
        Expr::Num { value } => value,
        Expr::Add { left, right } => evaluate(left) + evaluate(right),
        Expr::Mul { left, right } => evaluate(left) * evaluate(right),
        Expr::Less { left, right, yes } => if (evaluate(left) < evaluate(right)) == yes { 1 } else { 0 },
    }
}

fn parse(text: borrow str, pos: usize) -> Expr {
    let left = Expr::Num { value: match str_byte_at(text, pos) { Some(b) => i64_from_u8(b) - 48, None => 0, } };
    if pos + 1usize >= byte_len(str_as_bytes(text)) { left } else { Expr::Add { left: left, right: parse(text, pos + 2usize) } }
}

fn main() -> i64 uses { process.stdout.write } {
    let product = Expr::Mul { left: Expr::Num { value: 3 }, right: Expr::Num { value: 4 } };
    let sum = Expr::Add { left: Expr::Num { value: 2 }, right: product };
    println(\"{}\", evaluate(sum));
    println(\"{}\", evaluate(Expr::Less { left: sum, right: product, yes: false }));
    println(\"{}\", evaluate(parse(\"1+2+3\", 0usize)));
    0
}
",
        "14\n1\n6\n",
    );
}

#[test]
fn a_list_reverses_and_two_variants_name_each_other() {
    let source = format!(
        "{ITEMS}
fn reverse(items: Items, done: Items) -> Items {{
    match items {{
        Items::End => done,
        Items::Item {{ value, next }} => reverse(next, Items::Item {{ value: value, next: done }}),
    }}
}}

variant Forest {{
    Bare,
    Tree {{ first: Plant, rest: Forest }},
}}

variant Plant {{
    Seed {{ grams: f64, kind: char }},
    Grown {{ branches: Forest, age: i32 }},
}}

variant Yard {{
    Empty,
    Planted {{ plant: Plant, count: usize }},
}}

fn seeds(forest: Forest) -> i64 {{
    match forest {{
        Forest::Bare => 0,
        Forest::Tree {{ first, rest }} => seeds_of(first) + seeds(rest),
    }}
}}

fn seeds_of(plant: Plant) -> i64 {{
    match plant {{
        Plant::Seed {{ grams: _grams, kind: _kind }} => 1,
        Plant::Grown {{ branches, age: _age }} => seeds(branches),
    }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut head = Items::End;
    for value in 1..6 {{
        head = Items::Item {{ value: value, next: head }};
    }}
    let first = match reverse(head, Items::End) {{ Items::Item {{ value, next: _next }} => value, Items::End => 0, }};
    println(\"{{}} {{}}\", total(head), first);
    let seed = Plant::Seed {{ grams: 0.5, kind: 'a' }};
    let pair = Forest::Tree {{ first: seed, rest: Forest::Tree {{ first: seed, rest: Forest::Bare }} }};
    let yard = Yard::Planted {{ plant: Plant::Grown {{ branches: Forest::Tree {{ first: Plant::Grown {{ branches: pair, age: 2i32 }}, rest: pair }}, age: 9i32 }}, count: 1usize }};
    match yard {{
        Yard::Empty => 1,
        Yard::Planted {{ plant, count }} => {{ println(\"{{}} {{}}\", seeds_of(plant), count); 0 }},
    }}
}}
"
    );
    prints(&source, "15 1\n4 1\n");
}

const TABLE: &str = "variant Table {
    End,
    Entry { before: Table, key: string, value: i64, after: Table },
}

fn put(table: Table, key: string, value: i64) -> Table {
    match table {
        Table::End => Table::Entry { before: Table::End, key: key, value: value, after: Table::End },
        Table::Entry { before, key: here, value: held, after } => {
            let order = string_compare(key, here);
            if order < 0 {
                Table::Entry { before: put(before, key, value), key: here, value: held, after: after }
            } else {
                if order > 0 {
                    Table::Entry { before: before, key: here, value: held, after: put(after, key, value) }
                } else {
                    Table::Entry { before: before, key: here, value: value, after: after }
                }
            }
        },
    }
}

fn find(table: Table, wanted: borrow str) -> i64 {
    match table {
        Table::End => 0,
        Table::Entry { before, key, value, after } => if key == wanted { value } else { find(before, wanted) + find(after, wanted) },
    }
}
";

/// A name table as a tree: the nodes of a changed path share their texts.
#[test]
fn a_name_table_grows_and_answers() {
    let source = format!(
        "{TABLE}
fn show(table: Table) -> string {{
    match table {{
        Table::End => \"\",
        Table::Entry {{ before, key, value, after }} => show(before) + key + \"=\" + string_from_i64(value) + \" \" + show(after),
    }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut table = Table::End;
    for word in \"plum fig pear fig kiwi é plum fig\".split(\" \") {{
        let count = find(table, word) + 1;
        table = put(table, word, count);
    }}
    let before = table;
    table = put(table, \"\", 7);
    println(\"{{}}\", show(table));
    println(\"{{}} {{}} {{}}\", find(table, \"fig\"), find(before, \"\"), find(table, \"\"));
    0
}}
"
    );
    prints(&source, "=7 fig=3 kiwi=1 pear=1 plum=2 é=1 \n3 0 7\n");
}

#[test]
fn expressions_with_names_are_evaluated() {
    let source = format!(
        "{TABLE}
variant Expr {{
    Num {{ value: i64 }},
    Name {{ text: string }},
    Let {{ name: string, value: Expr, body: Expr }},
    Add {{ left: Expr, right: Expr }},
}}

fn evaluate(expr: Expr, names: Table) -> i64 {{
    match expr {{
        Expr::Num {{ value }} => value,
        Expr::Name {{ text }} => find(names, text),
        Expr::Let {{ name, value, body }} => evaluate(body, put(names, name, evaluate(value, names))),
        Expr::Add {{ left, right }} => evaluate(left, names) + evaluate(right, names),
    }}
}}

fn show(expr: Expr) -> string {{
    match expr {{
        Expr::Num {{ value }} => string_from_i64(value),
        Expr::Name {{ text }} => text,
        Expr::Let {{ name, value, body }} => string_format(\"let {{}} = {{}} in {{}}\", name, show(value), show(body)),
        Expr::Add {{ left, right }} => \"(\" + show(left) + \" + \" + show(right) + \")\",
    }}
}}

fn renamed(expr: Expr, from: borrow str, to: borrow str) -> Expr {{
    match expr {{
        Expr::Num {{ value: _value }} => expr,
        Expr::Name {{ text }} => {{
            let name = if text == from {{ to }} else {{ text }};
            Expr::Name {{ text: name }}
        }},
        Expr::Let {{ name, value, body }} => Expr::Let {{ name: name, value: renamed(value, from, to), body: body }},
        Expr::Add {{ left, right }} => Expr::Add {{ left: renamed(left, from, to), right: renamed(right, from, to) }},
    }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let x = Expr::Name {{ text: \"x\" }};
    let sum = Expr::Add {{ left: x, right: Expr::Add {{ left: Expr::Name {{ text: \"rate\" }}, right: x }} }};
    let all = Expr::Let {{ name: \"x\", value: Expr::Num {{ value: 20 }}, body: sum }};
    let names = put(Table::End, \"rate\", 2);
    println(\"{{}} {{}}\", show(all), evaluate(all, names));
    println(\"{{}} {{}}\", show(renamed(sum, \"x\", \"y\")), evaluate(renamed(sum, \"x\", \"rate\"), names));
    0
}}
"
    );
    prints(
        &source,
        "let x = 20 in (x + (rate + x)) 42\n(y + (rate + y)) 6\n",
    );
}

/// Each run ends without a text left, and the next call of a Web module starts
/// without the nodes of this one.
#[test]
fn a_hundred_thousand_texts_are_released() {
    let source = |turns: usize| {
        format!(
            "{HEAD}variant Words {{
    End,
    Word {{ text: string, next: Words }},
}}

fn bytes(words: Words) -> i64 {{
    let mut at = words;
    let mut total = 0;
    let mut open = true;
    while open {{
        match at {{
            Words::End => {{ open = false; }},
            Words::Word {{ text, next }} => {{ total += str_len_bytes(text); at = next; }},
        }}
    }}
    total
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut words = Words::End;
    for number in 0..{turns} {{
        words = Words::Word {{ text: string_from_i64(number), next: words }};
    }}
    println(\"{{}}\", bytes(words));
    0
}}
"
        )
    };
    let program = Program::new(&source(100_000));
    std::fs::write(program.0.join("stdin"), "").unwrap();
    if command_available("clang") {
        let (code, stderr, stdout) = program.run(true, &[], b"");
        assert_eq!((code, stdout.as_str()), (0, "488890\n"), "{stderr}");
    }
    if command_available("node") {
        assert_eq!(program.node(RUN, &[]), "[0,\"\",\"488890\\n\"]");
    }
    // The interpreter has a limit of steps by default.
    Program::new(&source(10_000)).gives(&[], b"", (0, "", "38890\n"));
}

/// `fmt` and `doc` write the type that the source has.
#[test]
fn a_text_field_stays_a_string_in_the_source() {
    let source = format!("{HEAD}{TABLE}\nfn main() -> i64 {{ 0 }}\n");
    let program = semaprax::parse(&source, Path::new("recursive.spx")).unwrap();
    let text = semaprax::format::canonical(&program);
    assert!(text.contains("key: string,"), "{text}");
    assert!(!text.contains("key: str,"), "{text}");
    let again = semaprax::parse(&text, Path::new("recursive.spx")).unwrap();
    assert_eq!(semaprax::format::canonical(&again), text);
}

/// The nodes of a long chain are released without a stack of its length.
#[test]
fn a_long_chain_is_walked_and_released() {
    let source = format!(
        "{ITEMS}
fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut head = Items::End;
    for value in 0..10000 {{
        head = Items::Item {{ value: value, next: head }};
    }}
    println(\"{{}}\", total(head));
    0
}}
"
    );
    prints(&source, "49995000\n");
}

/// A turn that ends early leaves the data as it was, also inside another loop
/// and where a loop reads the data from a field of a record.
#[test]
fn a_loop_builds_nodes_beside_break_and_continue() {
    let source = format!(
        "{ITEMS}
{TREE}
record Index {{ root: Tree, changes: i64 }}

fn sum(tree: Tree) -> i64 {{
    match tree {{
        Tree::Leaf => 0,
        Tree::Node {{ left, key, right }} => sum(left) + key + sum(right),
    }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    let mut evens = Items::End;
    let mut all = Items::End;
    for value in 0..100 {{
        all = Items::Item {{ value: 1, next: all }};
        if value % 2 == 1 {{ continue; }}
        if value > 10 {{ break; }}
        evens = Items::Item {{ value: value, next: evens }};
        for inner in 0..3 {{
            if inner == 1 {{ continue; }}
            all = Items::Item {{ value: 100, next: all }};
        }}
    }}
    println(\"{{}} {{}}\", total(evens), total(all));
    let mut index = Index {{ root: Tree::Leaf, changes: 0 }};
    for key in [4, 2, 6] {{
        index = Index {{ root: insert(index.root, key), changes: index.changes + 1 }};
        index = Index {{ root: Tree::Node {{ left: index.root, key: 100, right: Tree::Leaf }}, changes: index.changes }};
        if index.changes == 2 {{ break; }}
    }}
    println(\"{{}} {{}}\", sum(index.root), index.changes);
    0
}}
"
    );
    prints(&source, "30 1213\n206 2\n");
}

/// Six nodes a turn: 174,762 turns make 1,048,572 nodes and one more turn is too many.
#[test]
fn the_node_limit_has_one_status() {
    let source = |turns: usize| {
        let mut chain = "head".to_owned();
        for _ in 0..6 {
            chain = format!("Items::Item {{ value: 1, next: {chain} }}");
        }
        format!("{HEAD}{ITEMS}\nfn main() -> i64 uses {{ process.stdout.write }} {{\n    let mut head = Items::End;\n    for turn in 0..{turns} {{\n        if turn < 0 {{ continue; }}\n        if turn > 900000 {{ break; }}\n        head = {chain};\n    }}\n    println(\"{{}}\", total(head));\n    0\n}}\n")
    };
    let full = Program::new(&source(174_762));
    let over = Program::new(&source(174_763));
    std::fs::write(over.0.join("stdin"), "").unwrap();
    std::fs::write(full.0.join("stdin"), "").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&over.0)
        .args(["run", "source.spx", "--max-steps", "100000000"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("at most 1048576 nodes"), "{stderr}");
    if command_available("clang") {
        let (code, stderr, stdout) = over.run(true, &[], b"");
        assert_eq!((code, stdout.as_str()), (1, ""), "{stderr}");
        assert!(stderr.contains("at most 1048576 nodes"), "{stderr}");
        let (code, stderr, stdout) = full.run(true, &[], b"");
        assert_eq!((code, stdout.as_str()), (0, "1048572\n"), "{stderr}");
    }
    if command_available("node") {
        let line = over.node(RUN, &[]);
        assert!(line.contains("semaprax.runtime.v1"), "{line}");
        assert!(line.contains("code\\\":4,"), "{line}");
        assert_eq!(full.node(RUN, &[]), "[0,\"\",\"1048572\\n\"]");
    }
}

/// Code and help of the first error that `declarations` and `body` give.
fn refusal(declarations: &str, body: &str) -> (String, String) {
    let source = format!("{HEAD}{declarations}\nfn main() -> i64 {{\n{body}\n}}\n");
    let program = semaprax::parse(&source, Path::new("recursive.spx"))
        .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let error = semaprax::verify::verify(&program)
        .into_iter()
        .find(|diagnostic| diagnostic.severity.is_error())
        .unwrap_or_else(|| panic!("accepted\n{source}"));
    (
        error.code.to_string(),
        error.help.map(|help| help.to_string()).unwrap_or_default(),
    )
}

#[test]
fn refused_uses_say_what_to_write() {
    let tree = |body: &str| refusal(TREE, body);
    for ((code, help), expected, text) in [
        (
            tree("    if Tree::Leaf == insert(Tree::Leaf, 1) { 1 } else { 0 }"),
            "SPX-T207",
            "a function of your own",
        ),
        // A vector stores `Tree`, of scalars and its own nodes (#3055); a
        // text keeps a recursive variant out of one.
        (
            refusal(TABLE, "    let tables: Vec<Table> = [];\n    0"),
            "SPX-T281",
            "variant TableList { End, Item { first: Table, rest: TableList } }",
        ),
        (
            refusal(
                &format!("{TREE}\nfn same<T>(value: T) -> T {{ value }}\n"),
                "    match same<Tree>(Tree::Leaf) { Tree::Leaf => 1, _ => 0, }",
            ),
            "SPX-T225",
            "write a function like `same` for `Tree`",
        ),
        (
            refusal(
                "record Row { name: string }\nvariant Named { None_, Name { row: Row, next: Named } }\n",
                "    0",
            ),
            "SPX-T215",
            "write the fields of a record directly in the case",
        ),
        (
            refusal(
                &format!("{TREE}\nvariant Yard {{ Empty, Planted {{ tree: Tree, name: string }} }}\n"),
                "    0",
            ),
            "SPX-T268",
            "put a text in a case of `Tree`",
        ),
        (
            refusal("variant Named { None_, Name { text: str } }\n", "    0"),
            "SPX-O116",
            "",
        ),
        (
            refusal(
                "variant Bush { Bare, Twigs { all: Vec<Bush>, age: i64 } }\n",
                "    0",
            ),
            "SPX-T223",
            "variant BushList { End, Item { first: Bush, rest: BushList } }",
        ),
        (
            tree("    let mut root = insert(Tree::Leaf, 1);\n    root.key = 2;\n    0"),
            "SPX-U112",
            "a node never changes",
        ),
        (
            refusal(
                &format!("{TREE}\nfn size(tree: borrow Tree) -> i64 {{ 0 }}\n"),
                "    0",
            ),
            "SPX-O002",
            "write `tree: Tree`",
        ),
        (
            tree("    let root = Tree::Node { left: None, key: 1, right: Tree::Leaf };\n    0"),
            "SPX-T202",
            "such as `Tree::Leaf`",
        ),
        (
            refusal("record Link { value: i64, next: Option<Link> }\n", "    0"),
            "SPX-T223",
            "variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }",
        ),
        (
            refusal("record Link { value: i64, next: Link }\n", "    0"),
            "SPX-T217",
            "variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }",
        ),
    ] {
        assert_eq!(code, expected, "{help}");
        assert!(help.contains(text), "{expected}: {help}");
    }
}

/// The errors that say what to write do not come with one that says something else.
#[test]
fn a_field_and_a_vector_of_itself_say_what_to_write() {
    for (declarations, body, texts) in [
        (
            "variant Bush { Bare, Fork { left: Self, right: Bush } }\n",
            "    0",
            vec!["write the name of the type itself", "write `Bush`"],
        ),
        (
            "record Row { value: i64, kids: Vec<Row> }\n",
            "    0",
            vec!["variant RowList { End, Item { first: Row, rest: RowList } }"],
        ),
        (
            TABLE,
            "    let mut tables: Vec<Table> = [];\n    tables.push(Table::End);\n    0",
            vec!["variant TableList {"],
        ),
    ] {
        let source = format!("{HEAD}{declarations}\nfn main() -> i64 {{\n{body}\n}}\n");
        let program = semaprax::parse(&source, Path::new("recursive.spx")).unwrap();
        let found: Vec<_> = semaprax::verify::verify(&program)
            .into_iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .collect();
        for text in texts {
            let named = found
                .iter()
                .any(|error| error.help.as_deref().unwrap_or_default().contains(text));
            assert!(named, "{text}: {found:?}");
        }
        for error in &found {
            assert!(!error.message.contains("room for its elements"), "{error}");
            let help = error.help.as_deref().unwrap_or_default();
            assert!(!help.contains("outside that shape"), "{error}");
        }
    }
}

#[test]
fn a_box_says_what_to_write() {
    for (body, text) in [
        (
            "    let root = Tree::Node { left: Box::new(Tree::Leaf), key: 1, right: Tree::Leaf };\n    0",
            "needs no box",
        ),
    ] {
        let source = format!("{HEAD}{TREE}\nfn main() -> i64 {{\n{body}\n}}\n");
        let found = semaprax::check(&source, "recursive.spx").unwrap_err();
        let help = found[0].help.as_deref().unwrap_or_default();
        assert!(help.contains(text), "{found:?}");
    }
}

#[test]
fn a_pattern_stands_inside_the_pattern_of_a_node() {
    prints(
        &format!(
            "{TREE}
fn first(tree: Tree) -> i64 {{
    match tree {{
        Tree::Node {{ left: Tree::Leaf, key, right: _ }} => key,
        Tree::Node {{ left, key: _, right: _ }} => first(left),
        Tree::Leaf => 0,
    }}
}}

fn main() -> i64 uses {{ process.stdout.write }} {{
    println(\"{{}}\", first(insert(insert(insert(Tree::Leaf, 7), 3), 9)));
    0
}}
"
        ),
        "3\n",
    );
}

/// Only a Web package has the memory for nodes.
#[test]
fn a_module_without_a_package_refuses_nodes() {
    let source = format!(
        "{HEAD}{TREE}\nfn main() -> i64 {{\n    match insert(Tree::Leaf, 1) {{ Tree::Leaf => 1, _ => 0, }}\n}}\n"
    );
    let program = semaprax::check(&source, "recursive.spx").unwrap();
    let error = semaprax::wasm::emit_module(&program).unwrap_err();
    assert_eq!(error.code, "SPX-W130");
    assert!(error.help.unwrap().contains("--target web"));
}
