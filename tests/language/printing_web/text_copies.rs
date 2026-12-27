//! A `str` where the file declares a `string` (#3032): the parser spells the
//! copy, and the copy prints the same bytes on the interpreter, native C11 and
//! the default web package.

use super::basics::everywhere;
use super::{main_with, printing};
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, formatted, graph, parse, verify};
use std::path::Path;

const DECLARATIONS: &str = r#"@id("t.sale")
record Sale {
    @id("t.sale.item")
    item: string,
    @id("t.sale.amount")
    amount: i64,
}
@id("t.note")
variant Note {
    @id("t.note.text")
    Text {
        @id("t.note.text.body")
        body: string,
    },
    @id("t.note.none")
    Nothing,
}
@id("t.size")
fn size(text: string) -> i64
{
    string_len(text)
}
@id("t.owned")
fn owned(text: borrow str) -> string
{
    text
}
@id("t.long")
fn long(text: borrow str) -> Option<string>
{
    if str_len_bytes(text) > 2 { return Some(text); }
    None
}
@id("t.tag")
fn tag(text: borrow str) -> string
{
    string_format("<{}>", text)
}
"#;

const BODY: &str = r#"    let words: Vec<string> = ["tea", "of"];
    let mut sales: Vec<Sale> = [];
    let mut copies: Vec<string> = [];
    for word in words {
        println(string_format("{}|{:>4}|", word, word));
        sales.push(Sale { item: word, amount: size(word) });
        copies.push(word);
    }
    for borrow sale in sales {
        let item: string = sale.item;
        println(string_format("{:<4}{}", sale.item, sale.amount));
        println(item);
    }
    let first: string = words[0usize];
    let fixed: string = str"fixed";
    let mut last: string = "";
    last = words[1usize];
    let own_view = string_as_str(first);
    println(string_format("{} {} {}", own_view, fixed, str"static"));
    println(string_format("{} {} {}", string_as_str(tag(own_view)), owned(own_view), last));
    let chosen: string = if words.len() > 5usize { "many" } else { words[1usize] };
    println(chosen);
    let note = Note::Text { body: words[0usize] };
    println(string_format("{}", match own note { Note::Text { body } => size(body), Note::Nothing => 0, }));
    println(string_format("{}", match own long(own_view) { Some(text) => size(text), None => 0, }));
    let other = Sale { item: "x", amount: 1 };
    let changed = other with { item: words[1usize] };
    println(string_format("{} {}", string_as_str(changed.item), copies.len()));
    0"#;

const PRINTED: &str =
    "tea| tea|\nof|  of|\ntea 3\ntea\nof  2\nof\ntea fixed static\n<tea> tea of\nof\n3\n3\nof 2\n";

fn source() -> String {
    main_with("process.stdout.write", DECLARATIONS, BODY)
}

fn errors(source: &str) -> Vec<Diagnostic> {
    verify::verify(&parse(source, Path::new("copies.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

#[test]
fn a_view_is_copied_where_the_file_declares_a_string() {
    everywhere(&source(), PRINTED);
}

#[test]
fn the_printed_form_has_the_copies_and_no_other() {
    let path = Path::new("copies.spx");
    let written = parse(&source(), path).unwrap();
    let canonical = format::canonical(&written);
    for form in [
        "let item: string = string_from_str(sale.item);",
        "let first: string = string_from_str(vec_str_at(words, 0usize));",
        "let fixed: string = \"fixed\";",
        "last = string_from_str(vec_str_at(words, 1usize));",
        "body: string_from_str(vec_str_at(words, 0usize))",
        "item: string_from_str(word)",
        "size(string_from_str(word))",
        "string_format(\"<{}>\", string_from_str(text))",
        "Option<string>::Some { value: string_from_str(text) }",
        "with { item: string_from_str(vec_str_at(words, 1usize)) }",
        "string_from_str(string_as_str(changed.item))",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    // A `string` is never copied: its move keeps its diagnostic.
    for copied in [
        "string_from_str(string_from_str(",
        "string_from_str(fixed)",
        "string_from_str(chosen)",
    ] {
        assert!(!canonical.contains(copied), "{copied}\n{canonical}");
    }
    let explicit = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    let short = formatted(&source(), path).unwrap();
    assert_eq!(formatted(&short, path).unwrap(), short);
}

/// The copy takes nothing, so it hides no move and keeps no view alive.
#[test]
fn a_copy_hides_no_move() {
    let body = |statements: &str| {
        main_with(
            "process.stdout.write",
            "@id(\"t.size\")\nfn size(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"t.both\")\nfn both(words: own Vec<string>, text: string) -> i64\n{\n    string_len(text)\n}\n",
            &format!("    let words: Vec<string> = [\"a\"];\n    {statements}\n    println(\"\");\n    0"),
        )
    };
    for (statements, code) in [
        (
            // A text of a built-in call: a name spelled as `string` would be
            // copied at the first call (`docs/STRING-PLUS-V1.md`).
            "let s = string_from_i64(1); let n = size(s); let m = size(s);",
            "SPX-O101",
        ),
        ("let n = both(words, words[0usize]);", "SPX-O101"),
        (
            "let mut s: string = \"a\"; let view = string_as_str(s); s = view;",
            "SPX-T265",
        ),
    ] {
        let found = errors(&body(statements));
        assert!(
            found.iter().any(|item| item.code == code),
            "{statements}: {found:?}"
        );
    }
}

/// What the parser does not copy names the copy, and says it once.
#[test]
fn a_refused_view_or_value_names_the_fix() {
    let list = |value: &str| {
        printing(&format!(
            "    let words: Vec<string> = [\"a\"];\n    let c = 'c';\n    let made = {value};\n    println(\"\");\n    0"
        ))
    };
    let sale = "@id(\"t.sale\")\nrecord Sale {\n    @id(\"t.sale.item\")\n    item: string,\n}\n";
    // The file does not spell the type of a name inside its branch.
    for (value, code) in [
        (
            "if true { words[0usize] } else { let z = \"b\"; z }",
            "SPX-T211",
        ),
        (
            "match words.len() { 1usize => { let z = \"b\"; z }, _ => words[0usize], }",
            "SPX-T259",
        ),
    ] {
        let found = errors(&list(value));
        let refusal = found.iter().find(|item| item.code == code);
        let refusal = refusal.unwrap_or_else(|| panic!("{value}: {found:?}"));
        let help = refusal.help.as_deref().unwrap();
        assert!(help.contains("`let text: string = …;`"), "{help}");
        assert!(help.contains("`string_from_str(view)`"), "{help}");
    }
    // The type of the value is not known while the file is parsed.
    let found = errors(&list(
        "string_from_str(if true { string_from_i64(1) } else { \"b\" })",
    ));
    assert_eq!(found[0].code, "SPX-T205", "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("a `string` already"), "{help}");

    for (value, message, fix) in [
        (
            "string_format(\"{}\", { let d = c; d })",
            "this one is char",
            "string_from_char(c)",
        ),
        (
            "string_format(\"{}\", 3i32)",
            "this one is i32",
            "i64_from_i32(n)",
        ),
        (
            "string_format(\"{}\", { let d = 1.5; d })",
            "this one is f64",
            "let x: f64",
        ),
        (
            "string_format(\"{}\", string_to_f64(\"1.5\"))",
            "this one is Option<f64>",
            "match o",
        ),
    ] {
        let found = errors(&list(value));
        let refusal = found.iter().find(|item| item.code == "SPX-T205");
        let refusal = refusal.unwrap_or_else(|| panic!("{value}: {found:?}"));
        assert!(
            refusal.message.contains("bool, f64, or own string"),
            "{refusal}"
        );
        assert!(refusal.message.contains(message), "{refusal}");
        assert!(refusal.help.as_deref().unwrap().contains(fix), "{refusal}");
    }

    // Without an identity a record of a list has no field to read in place.
    let bare = main_with(
        "process.stdout.write",
        "@id(\"t.bare\")\nrecord Bare {\n    item: string,\n    marks: Vec<i64>,\n}\n",
        "    let row = Bare { item: \"a\", marks: vec_of<i64>(1) };\n    println(row.item);\n    0",
    );
    let found = errors(&bare);
    let refusal = found.iter().find(|item| item.code == "SPX-T266");
    let help = refusal.and_then(|item| item.help.as_deref()).unwrap();
    assert!(
        help.contains("`let row = …; string_as_str(row.item)`"),
        "{help}"
    );

    let borrowed = main_with(
        "process.stdout.write",
        &format!("{sale}@id(\"t.show\")\nfn show(row: borrow Sale) -> string\n{{\n    string_format(\"{{}}\", row.item)\n}}\n"),
        "    println(\"\");\n    0",
    );
    // Nothing can move out of a borrowed record, so its text is copied here
    // (`remainders.rs` runs it).
    let found = errors(&borrowed);
    assert!(found.is_empty(), "{found:?}");
}

const PLACES: &str = r#"@id("t.sale")
record Sale {
    @id("t.sale.item")
    item: string,
    @id("t.sale.amount")
    amount: i64,
}
@id("t.shop")
class Shop {
    @id("t.shop.open")
    open: i64,
    @id("t.shop.sign")
    fn sign(self: Shop, name: string) -> string { string_format("{}:{}", name, self.open) }
    @id("t.shop.wide")
    fn wide(self: Shop, name: borrow str, from: usize) -> bool { str_len_bytes(name) > i64_from_usize(from) }
}
@id("t.stall")
class Stall: Shop {}
@id("t.tag")
fn tag<T>(name: string, value: T) -> T
{
    value
}
@id("t.show")
fn show(sale: borrow Sale) -> i64
{
    println(sale.item);
    sale.amount
}
"#;

/// Inside a list literal, a branch of a template value, an argument of a
/// method and of a generic function, and the text of a lent row.
#[test]
fn a_view_is_copied_inside_lists_branches_methods_and_generic_calls() {
    let source = main_with(
        "process.stdout.write",
        PLACES,
        r#"    let words: Vec<string> = ["tea", "of"];
    let w = words[0usize];
    let n = 2;
    let sales: Vec<Sale> = [Sale { item: w, amount: 1 }, Sale { item: "x", amount: 2 }];
    let list: Vec<string> = [w, "x", words[1usize], if n > 1 { w } else { "n" }];
    println(list.join(","));
    println(string_format("{} {}", if n > 5 { w } else { "x" }, match n { 1 => "one", _ => w, }));
    println(string_format("{}", if n > 1 { let q = words[1usize]; q } else { w }));
    let shop = Shop { open: 1 };
    let stall = Stall { open: 2 };
    let named: string = "abc";
    println(shop.sign(w));
    println(stall.sign(words[1usize]));
    println(string_format("{} {}", shop.wide(named, 2), shop.wide("abc", 3)));
    println(string_format("{} {} {}", tag<i64>(w, 3), tag<string>(w, w), named));
    for sale in sales {
        println(sale.item);
        println("- " + sale.item + "!");
        let item = sale.item;
        println(string_format("{} {} {}", item == "tea", sale.item.contains("e"), string_len(sale.item)));
    }
    for (i, sale) in sales.enumerate() {
        println(sale.item);
    }
    let kept = Sale { item: "own", amount: 4 };
    println(kept.item);
    println(string_format("{} {}", show(kept), kept.item));
    0"#,
    );
    everywhere(
        &source,
        "tea,x,of,tea
x tea
of
tea:1
of:2
true false
3 tea abc
tea
- tea!
true true 3
x
- x!
false false 1
tea
x
own
own
4 own
",
    );
    let path = Path::new("places.spx");
    let written = parse(&source, path).unwrap();
    let canonical = format::canonical(&written);
    for form in [
        "vec_of<Sale>(Sale { item: string_from_str(w), amount: 1 }, Sale { item: \"x\", amount: 2 })",
        "vec_of<string>(string_from_str(w), \"x\", string_from_str(vec_str_at(words, 1usize)), if",
        "shop.sign(string_from_str(w))",
        "shop.wide(string_as_str(named), 2usize)",
        "shop.wide(str\"abc\", 3usize)",
        "tag<i64>(string_from_str(w), 3)",
        "tag<string>(string_from_str(w), string_from_str(w))",
        "string_as_str(kept.item)",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    let explicit = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    let short = formatted(&source, path).unwrap();
    assert_eq!(formatted(&short, path).unwrap(), short);
}

/// A `match` reads a `str`, `println` takes branches, and a `let` without a type
/// is a `string` where one of its branches is a view.
#[test]
fn branches_of_texts_need_no_declared_type() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"t.sale\")\nrecord Sale {\n    @id(\"t.sale.item\")\n    item: string,\n    @id(\"t.sale.amount\")\n    amount: i64,\n}\n@id(\"t.kind\")\nfn kind(name: borrow str) -> i64\n{\n    match name { \"tea\" => 1, \"of\" => 2, _ => 0, }\n}\n",
        r#"    let words: Vec<string> = ["tea", "of"];
    let kept: string = "own";
    let sale = Sale { item: "salt", amount: 2 };
    let n = words.len();
    for w in words {
        let label = match w { "tea" | "coffee" => "drink", _ => w, };
        let short = if n > 5 { "long" } else { w };
        println(string_format("{} {} {}", kind(w), label, short));
        println(if w == "of" { w } else { kept });
        println(match n { 2usize => sale.item, _ => "none", });
    }
    let first = match words[0] { "tea" => 1, _ => 2, };
    let w = words[1];
    let list = [w, "x", if n > 1 { w } else { "n" }];
    let plain = ["a", "b"];
    let both = if n > 1 { w } else { words[0] };
    print(if n > 5 { "many" } else { "few" });
    println(string_format(" {} {} {}", first, list.join(","), plain[1]));
    println(both + kept + sale.item);
    0"#,
    );
    everywhere(
        &source,
        "1 drink tea\nown\nsalt\n2 of of\nof\nsalt\nfew 1 of,x,of b\nofownsalt\n",
    );
    let path = Path::new("branches.spx");
    let written = parse(&source, path).unwrap();
    let canonical = format::canonical(&written);
    for form in [
        "name == str\"tea\"",
        "let label: string = if",
        "let both: string = if",
        "string_from_str(string_as_str(kept))",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    let explicit = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    // Branches of one owned text each were accepted and stay as written.
    let owned = main_with(
        "process.stdout.write",
        "",
        "    let c = if 1 == 1 { \"a\" } else { \"b\" };\n    println(c);\n    0",
    );
    let canonical = format::canonical(&parse(&owned, path).unwrap());
    assert!(canonical.contains("let c = if"), "{canonical}");
}

/// `string_from_str` of a `string` is a copy: the name keeps its text.
#[test]
fn string_from_str_of_a_string_is_its_copy() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"t.sale\")\nrecord Sale {\n    @id(\"t.sale.item\")\n    item: string,\n}\n",
        r#"    let mut names: Map<string, string> = map_new<string, string>(4usize);
    names.insert("k", "v");
    for (k, v) in names {
        println(string_from_str(k) + string_from_str(v) + k + v);
    }
    let s: string = "ab";
    let copy = string_from_str(s);
    println(string_from_str("lit") + s + copy + string_from_str(string_from_i64(4)));
    let sale = Sale { item: "tea" };
    for i in 0..2 {
        println(string_from_str(sale.item));
    }
    let last = string_from_str(sale.item);
    println(last + sale.item);
    0"#,
    );
    everywhere(&source, "kvkv\nlitabab4\ntea\ntea\nteatea\n");
    let path = Path::new("copy.spx");
    let canonical = format::canonical(&parse(&source, path).unwrap());
    for form in [
        "string_from_str(string_as_str(k))",
        "let copy = string_from_str(string_as_str(s));",
        "string_from_str(str\"lit\")",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    assert!(!canonical.contains("string_from_str(string_from_i64("));
    assert_eq!(
        format::canonical(&parse(&canonical, path).unwrap()),
        canonical
    );
}

/// The table "What a loop yields" of `docs/RANGE-FOR-V1.md`.
#[test]
fn each_loop_yields_the_documented_type() {
    for (header, item, ty) in [
        ("i in 0..3", "i", "i64"),
        ("i in 0..words.len()", "i", "usize"),
        ("n in counts", "n", "i64"),
        ("n in counts.rev()", "n", "i64"),
        ("w in words", "w", "str"),
        ("w in words.rev()", "w", "str"),
        ("(i, w) in words.enumerate()", "w", "str"),
        ("(i, w) in words.enumerate()", "i", "usize"),
        ("p in parts", "p", "str"),
        ("c in text", "c", "char"),
        ("c in text.chars()", "c", "char"),
        ("c in view", "c", "char"),
        ("k in names", "k", "string"),
        ("k in names.keys()", "k", "string"),
        ("v in names.values()", "v", "string"),
        ("(k, v) in names", "k", "string"),
        ("(k, v) in names", "v", "string"),
        ("row in rows", "row.item", "str"),
        ("row in rows", "row.amount", "i64"),
        ("borrow row in rows", "row.item", "str"),
        ("(i, row) in rows.enumerate()", "row.item", "str"),
        ("own row in given", "row.item", "string"),
    ] {
        let source = main_with(
            "process.stdout.write",
            PLACES,
            &format!("    let words: Vec<string> = [\"a\"];\n    let counts: Vec<i64> = [1];\n    let text: string = \"a,b\";\n    let view = words[0usize];\n    let parts = text.split(\",\");\n    let mut names: Map<string, string> = map_new<string, string>(4usize);\n    names.insert(\"a\", \"b\");\n    let rows: Vec<Sale> = [Sale {{ item: \"x\", amount: 1 }}];\n    let more: Vec<Sale> = [Sale {{ item: \"x\", amount: 1 }}];\n    let given = vec_into_iter<Sale>(more);\n    for {header} {{\n        let wrong: bool = {item};\n    }}\n    println(\"\");\n    0"),
        );
        let found = errors(&source);
        let message = format!("declared binding type `bool` does not accept value type `{ty}`");
        assert!(
            found.iter().any(|item| item.message == message),
            "{header} {item}: {found:?}"
        );
    }
}

/// A length read borrows only for that operation. The same field path in
/// another invocation must read the new owner, including bytes after NUL.
#[test]
fn direct_string_field_length_reads_the_current_owner_without_cloning() {
    let source = r#"module lengths;
@id("p") record Pair {
    @id("p.left") left: string,
    @id("p.right") right: string,
}
@id("measure") fn measure(value: own Pair) -> i64 {
    string_len(value.left) * 10 + string_len(value.right)
}
@id("main") fn main() -> i64 {
    let pair = Pair { left: "é\u{0}!", right: "x" };
    let before = string_len(pair.left);
    let first = measure(pair);
    let next = Pair { left: "x", right: "é\u{0}!" };
    before * 100 + first + measure(next)
}
"#;
    let path = Path::new("lengths.spx");
    let program = semaprax::check(source, path).unwrap();
    let canonical = format::canonical(&program);
    assert!(canonical.contains("string_len(pair.left)"), "{canonical}");
    let again = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let document = graph::to_json(&program).unwrap();
    assert_eq!(graph::to_json(&again).unwrap(), document);
    for field in ["p.left", "p.right"] {
        let projection = format!(r#""projections":[{{"kind":"field","field":"{field}"}}]"#);
        assert!(document.contains(&projection), "{document}");
    }
    let native = semaprax::codegen::emit_c(&program).unwrap();
    assert!(!native.contains(" = spx_string_clone("));
    super::default_prints(&canonical, 455, "");

    // Giving the field to a local before consuming the whole pair still
    // needs an independent owner, alive after the call to measure.
    let copied = source
        .replace(
            "let before = string_len(pair.left);",
            "let kept: string = pair.left;",
        )
        .replace("before * 100", "string_len(kept) * 100");
    let explicit = format::canonical(&semaprax::check(&copied, path).unwrap());
    assert!(explicit.contains("string_as_str(pair.left)"), "{explicit}");
    assert!(explicit.contains("string_from_str("), "{explicit}");
    super::default_prints(&copied, 455, "");

    let moved = source.replace("before * 100", "string_len(pair.left) * 100");
    let found = errors(&moved);
    assert!(
        found
            .iter()
            .any(|d| d.code == "SPX-O101" && d.message.contains("pair")),
        "{found:?}"
    );
}

/// Contracts copy nothing.
#[test]
fn a_contract_keeps_its_refusal() {
    let source = "module t;\n@id(\"t.size\")\nfn size(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"t.f\")\nfn f(text: borrow str) -> i64\n    requires size(text) > 0\n{\n    1\n}\n@id(\"t.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let found = errors(source);
    assert_eq!(found[0].code, "SPX-T205", "{found:?}");
}

/// `x.pow(y)` of two `f64` values is `x.powf(y)`; an `i64` exponent is `powi`.
#[test]
fn pow_of_an_f64_is_powf() {
    everywhere(
        &printing("    let x: f64 = 2.0;\n    let y: f64 = 0.5;\n    let n = 3;\n    println(string_format(\"{} {:.3} {}\", x.pow(y) == x.powf(y), x.pow(0.5), n.pow(2)));\n    0"),
        "true 1.414 9\n",
    );
    let found = errors(&printing(
        "    let x: f64 = 2.0;\n    let y = x.pow(3);\n    println(\"\");\n    0",
    ));
    assert_eq!(found[0].code, "SPX-T203", "{found:?}");
    assert!(found[0]
        .help
        .as_deref()
        .unwrap()
        .contains("f64_powi(x, exponent)"));
}

/// A text field is read in place without a written identity of its record or
/// of the field (#3036): on the interpreter, in native C11 and in the web
/// package, and as before with the identities.
#[test]
fn a_text_field_without_an_identity_is_read_in_place() {
    let named = main_with(
        "process.stdout.write",
        "@id(\"t.inner\")\nrecord Inner {\n    @id(\"t.inner.text\")\n    text: string,\n}\n\
         @id(\"t.sale\")\nrecord Sale {\n    @id(\"t.sale.item\")\n    item: string,\n    \
         @id(\"t.sale.inner\")\n    inner: Inner,\n    @id(\"t.sale.count\")\n    count: i64,\n}\n\
         @id(\"t.show\")\nfn show(sale: borrow Sale) -> i64\n    uses { process.stdout.write }\n{\n    \
         println(sale.item);\n    str_len_bytes(string_as_str(sale.inner.text)) + sale.count\n}\n",
        "    let sale = Sale { item: \"tea\", inner: Inner { text: \"é\" }, count: 2 };\n    \
         let mut n = 0;\n    for i in 0..3 {\n        println(sale.item);\n        \
         n += str_len_bytes(string_as_str(sale.inner.text));\n    }\n    n += show(sale);\n    \
         let gone: string = sale.item;\n    println(gone);\n    n",
    );
    let mut bare = named.clone();
    for id in [
        "inner",
        "inner.text",
        "sale",
        "sale.item",
        "sale.inner",
        "sale.count",
    ] {
        let line = format!("@id(\"t.{id}\")\n");
        assert_eq!(bare.matches(&line).count(), 1, "{bare}");
        bare = bare.replace(&line, "");
    }
    for source in [&named, &bare] {
        assert!(errors(source).is_empty(), "{:?}\n{source}", errors(source));
        super::default_prints(source, 10, "tea\ntea\ntea\ntea\ntea\n");
    }
    // A field that is read again after it was given away gives a copy away.
    let kept = bare.replace("println(gone);", "println(gone);\n    println(sale.item);");
    assert!(errors(&kept).is_empty(), "{:?}\n{kept}", errors(&kept));
    super::default_prints(&kept, 10, "tea\ntea\ntea\ntea\ntea\ntea\n");
}
