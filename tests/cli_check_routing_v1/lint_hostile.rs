//! Programs that try to launder input past SPX-LINT013.
use super::*;

const EFFECTS: &str = "process.args.read, fs.read, fs.write";

fn module(body: &str, items: &str) -> String {
    format!(
        "module app.hostile;\npermit {{ {EFFECTS} }}\n\n@id(\"hostile.run\")\nfn run(show: bool) -> i64\n    uses {{ {EFFECTS} }} {{\n    let value = arg_utf8(0usize);\n{body}\n    0\n}}\n{items}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    )
}

/// The number of findings, and of flows the pass says it did not follow.
fn report(root: &Path, source: &str) -> (usize, u64) {
    let mut rows = lint_rows(root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{source}\n{summary}");
    let found = rows.iter().filter(|row| row["code"] == "SPX-LINT013");
    (
        found.count(),
        summary["lint"]["unfollowed"].as_u64().unwrap_or(0),
    )
}

/// Remove the file that `text`, a `string` binding, names.
fn remove(text: &str) -> String {
    format!("{{ let view = string_as_str({text}); let done = file_remove(str_as_bytes(view), 1usize); 0 }}")
}

#[test]
fn lint_input_catches_laundering_and_counts_what_it_cannot_follow() {
    let root = fixture();
    let owned = "    let owned = string_from_str(value);\n";
    let caught: [(&str, String, &str); 10] = [
        (
            "a text file read by path",
            "    let text = file_read_text(value);".to_owned(),
            "",
        ),
        (
            "the content of a text file",
            format!("    let content = file_read_text(str\"a.txt\");\n    {};", remove("content")),
            "",
        ),
        (
            "record field",
            format!("{owned}    let holder = Holder {{ text: owned, other: \"x\" }};\n    {};", remove("holder.text")),
            "@id(\"hostile.holder\") record Holder { @id(\"hostile.holder.text\") text: string, @id(\"hostile.holder.other\") other: string }",
        ),
        (
            "variant payload",
            format!("{owned}    let wrapped = Wrap::Full {{ text: owned }};\n    match own wrapped {{ Wrap::Full {{ text }} => {}, Wrap::Empty {{}} => 0, }};", remove("text")),
            "@id(\"hostile.wrap\") variant Wrap { @id(\"hostile.wrap.full\") Full { @id(\"hostile.wrap.full.text\") text: string }, @id(\"hostile.wrap.empty\") Empty {} }",
        ),
        (
            "helper that returns its argument",
            format!("    let same = echo(value);\n    {};", remove("same")),
            "@id(\"hostile.echo\") fn echo(text: borrow str) -> string { string_from_str(text) }",
        ),
        (
            "loop that copies bytes",
            "    let source = str_as_bytes(value); let mut out = bytes_zeroed(8usize); let mut i = 0usize;\n    while i < byte_len(source) {\n        let byte = match byte_get(source, i) { Option::Some { value: found } => found, Option::None {} => 0u8, };\n        out = bytes_set(out, i, byte); i = i + 1usize; 0\n    }\n    let done = file_remove(bytes_as_slice(out), 8usize);".to_owned(),
            "",
        ),
        (
            "`?`",
            format!("    let got = match own pass(value) {{ Result::Ok {{ value: text }} => {}, Result::Err {{ error }} => 0, }};", remove("text")),
            "@id(\"hostile.wrapped\") fn wrapped(text: borrow str) -> Result<string, string> { Result::Ok { value: string_from_str(text) } }\n@id(\"hostile.pass\") fn pass(text: borrow str) -> Result<string, string> { let inner = wrapped(text)?; Result::Ok { value: inner } }",
        ),
        (
            "concatenation with a literal",
            format!("    let name = \"data/\" + string_from_str(value) + \".txt\";\n    {};", remove("name")),
            "",
        ),
        (
            "a bool result that proves nothing",
            format!("    if looks_fine(value, show) {{ {REMOVE} 0 }} else {{ 0 }};"),
            "@id(\"hostile.fine\") fn looks_fine(name: borrow str, force: bool) -> bool { force || name == str\"a\" }",
        ),
        (
            "a check after the sink",
            format!("    {REMOVE}\n    if value == str\"a\" {{ 1 }} else {{ 0 }};"),
            "",
        ),
    ];
    for (name, body, items) in caught {
        assert_eq!(report(&root, &module(&body, items)), (1, 0), "{name}");
    }
    // Vectors and maps end a flow: nothing is reported, and the count says so.
    for (name, body) in [
        ("vector element", format!("{owned}    let mut items = vec_with_capacity<string>(1usize);\n    items = vec_push<string>(items, owned);\n    let first = vec_str_at(items, 0usize);\n    let done = file_remove(str_as_bytes(first), 1usize);")),
        ("map key", format!("{owned}    let mut counts = map_new<string, i64>(2usize);\n    counts = map_set(counts, owned, 1);\n    let key = map_key_at(counts, 0usize);\n    {};", remove("key"))),
    ] {
        assert_eq!(report(&root, &module(&body, "")), (0, 1), "{name}");
    }
    // A container filled by a function counts at the call that passes input.
    let helper = "@id(\"hostile.keep\") fn keep(text: borrow str) -> usize { let mut items = vec_with_capacity<string>(1usize); items = vec_push<string>(items, string_from_str(text)); vec_len<string>(items) }";
    assert_eq!(
        report(&root, &module("    let kept = keep(value);", helper)),
        (0, 1)
    );
    let source = module("    let kept = keep(value);", helper);
    fs::write(root.join("kept.spx"), source).unwrap();
    let text = String::from_utf8(cli(&root, &["kept.spx", "--lint"]).stdout).unwrap();
    assert!(
        text.ends_with("flows not followed into a vector, map, set, box or closure: 1\n"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

const REMOVE: &str = "let done = file_remove(str_as_bytes(value), 1usize);";

#[test]
fn lint_input_clears_derived_views_only_while_they_hold_the_same_text() {
    let root = fixture();
    let use_copy = remove("copy");
    let pair = "@id(\"hostile.pair\") record Pair { @id(\"hostile.pair.name\") name: string, @id(\"hostile.pair.other\") other: string }\n@id(\"hostile.outer\") record Outer { @id(\"hostile.outer.inner\") inner: Pair, @id(\"hostile.outer.tag\") tag: string }";
    let nested = "    let pair = Pair { name: string_from_str(value), other: string_from_str(arg_utf8(1usize)) };\n    let outer = Outer { inner: pair, tag: \"t\" };\n";
    let second = "    let value2 = arg_utf8(1usize);\n";
    for (name, expected, body, items) in [
        ("copy made before the check", 0, format!("    let copy = string_from_str(value);\n    if value == str\"a\" {use_copy} else {{ 0 }};"), ""),
        ("byte view made before the check", 0, "    let bytes = str_as_bytes(value);\n    if value == str\"a\" { let done = file_remove(bytes, 1usize); 0 } else { 0 };".to_owned(), ""),
        ("check on the copy", 0, format!("    let copy = string_from_str(value);\n    if copy == \"a\" {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
        ("copy of a written binding", 1, format!("    let mut owned = string_from_str(value);\n    let copy = string_from_str(string_as_str(owned));\n    owned = \"a\";\n    if owned == \"a\" {use_copy} else {{ 0 }};"), ""),
        ("written copy", 1, format!("    let mut copy = string_from_str(value);\n    copy += \"x\";\n    if value == str\"a\" {use_copy} else {{ 0 }};"), ""),
        ("other text", 1, format!("{second}    let copy = string_from_str(value2);\n    if value == str\"a\" {use_copy} else {{ 0 }};"), ""),
        ("a slice is not the same text", 1, format!("    let copy = string_slice(string_from_str(value), 0, 1);\n    if value == str\"a\" {use_copy} else {{ 0 }};"), ""),
        ("literal arm of a match over a copy", 0, format!("    match string_from_str(value) {{ \"a\" | \"b\" => {{ {REMOVE} 0 }}, _ => 0, }};"), ""),
        ("wildcard arm of a match over a copy", 1, format!("    match string_from_str(value) {{ \"a\" => 0, _ => {{ {REMOVE} 0 }}, }};"), ""),
        ("field two records deep", 0, format!("{nested}    if outer.inner.name == \"a\" {} else {{ 0 }};", remove("outer.inner.name")), pair),
        ("the other field two records deep", 1, format!("{nested}    if outer.inner.name == \"a\" {} else {{ 0 }};", remove("outer.inner.other")), pair),
        ("a key found in a map", 0, format!("    let mut known = map_new<string, i64>(2usize);\n    known = map_set(known, \"a\", 1);\n    if map_has(known, string_from_str(value)) {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
        ("a key missing from a map", 1, format!("    let mut known = map_new<string, i64>(2usize);\n    known = map_set(known, \"a\", 1);\n    if map_has(known, string_from_str(value)) {{ 0 }} else {{ {REMOVE} 0 }};"), ""),
    ] {
        let source = module(&body, items);
        assert_eq!(report(&root, &source).0, expected, "{name}");
    }
    fs::remove_dir_all(root).unwrap();
}
