//! `m[key]`, `m[key] = value` and `for (key, value) in m`: parse-level
//! spellings of the `map_*` functions.

use std::path::Path;

use super::{map_collections_v2::native_balances_owners, wasm_map_collections_v2 as wasm};
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse, verify};

const MAPS: &str = r#"module test.maps;

@id("maps.build")
fn build(limit: i64) -> Map<i64, i64>
{
    let mut squares = map_new<i64, i64>(16usize);
    for i in 0..limit {
        squares[i] = i * i;
    }
    return squares;
}

@id("maps.sum")
fn sum(squares: borrow Map<i64, i64>) -> i64
{
    let mut total = 0;
    for (key, value) in squares {
        total += key + value;
    }
    total
}

@id("maps.transport")
fn transport() -> i64
{
    let squares = build(4);
    sum(squares) + squares[3]
}

@id("maps.count")
fn count() -> i64
{
    let words: Vec<string> = ["b", "a", "b"];
    let mut counts = map_new(4usize);
    for word in words {
        if map_contains(counts, word) {
            counts[word] = counts[word] + 1;
        } else {
            counts[word] = 1;
        }
    }
    counts["b"] * 10 + counts["a"]
}

@id("maps.group")
fn group() -> i64
{
    let names: Vec<string> = ["ann", "bob", "al"];
    let mut groups: Map<string, string> = map_new(4usize);
    for name in names {
        let key = string_slice(string_from_str(name), 0, 1);
        if map_has(groups, key) {
            groups[key] = groups[key] + "," + string_from_str(name);
        } else {
            groups[key] = name;
        }
    }
    string_len(groups["a"]) * 10 + string_len(groups["b"])
}

@id("maps.visit")
fn visit() -> i64
{
    let mut names: Map<i64, string> = map_new(4usize);
    names[2] = "two";
    names[-1] = "minus";
    names[7] = "";
    let mut codes = map_new<string, i64>(4usize);
    let mut order = 0;
    for (code, name) in names {
        if code == 7 {
            continue;
        }
        order = order * 10 + code;
        codes[name] = code;
        let kept = name + "!";
        order += string_len(kept);
    }
    let mut keys = 0;
    for key in codes {
        keys += string_len(key) * codes[key];
    }
    for (_, name) in names {
        if string_len(name) == 3 {
            break;
        }
        keys += 100;
    }
    order * 1000 + keys
}

@id("maps.nested")
fn nested() -> i64
{
    let mut next = map_new<i64, i64>(8usize);
    next[1] = 2;
    next[2] = 3;
    next[3] = 1;
    next[next[1]] = next[next[2]] + 40;
    let mut seen = map_new<i64, bool>(8usize);
    seen = map_insert(seen, 2, true);
    let mut pairs = 0;
    for a in next {
        for (b, to) in next {
            if a == b && !map_contains_key(seen, a) {
                pairs += to;
            }
        }
    }
    seen = map_remove(seen, 2);
    next[2] + pairs + i64_from_usize(map_len(seen))
}

@id("maps.missing")
fn missing() -> i64
{
    let mut names: Map<i64, string> = map_new(4usize);
    names[1] = "one";
    string_len(names[2])
}

@id("maps.missing-text")
fn missing_text() -> i64
{
    let counts: Map<string, i64> = map_new(4usize);
    counts["a" + "b"]
}

@id("maps.stop-reading")
fn stop_reading() -> i64
{
    let mut names: Map<string, string> = map_new(4usize);
    names["a"] = "b";
    names["b"] = "c";
    let mut total = 0;
    for (key, value) in names {
        let held = string_slice(key, 0, 1);
        let next = names[value];
        total += string_len(held) + string_len(next);
    }
    total
}

@id("maps.stop-writing")
fn stop_writing() -> i64
{
    let mut names: Map<i64, string> = map_new(3usize);
    names[1] = "one";
    names[2] = "two";
    let mut codes: Map<string, i64> = map_new(1usize);
    for (code, name) in names {
        codes[name] = code;
    }
    0
}

@id("maps.stop-computing")
fn stop_computing() -> i64
{
    let mut names: Map<i64, string> = map_new(3usize);
    names[0] = "zero";
    names[1] = "one";
    let mut total = 0;
    for (code, name) in names {
        let held = name + "!";
        total += string_len(held) / (1 - code);
    }
    total
}

@id("app.main")
fn main() -> i64
{
    transport()
}
"#;

/// Each function with its value, or the domain and code of its failure.
const CASES: &[(&str, &str)] = &[
    ("maps.transport", "ok|29"),
    ("maps.count", "ok|21"),
    ("maps.group", "ok|63"),
    // -1 + 6, then 5 * 10 + 2 + 4; keys "minus" * -1 and "two" * 2, then 100.
    ("maps.visit", "ok|56101"),
    ("maps.nested", "ok|44"),
    ("maps.missing", "semaprax.map.v2|2"),
    ("maps.missing-text", "semaprax.map.v1|2"),
    ("maps.stop-reading", "semaprax.map.v2|2"),
    ("maps.stop-writing", "semaprax.map.v1|1"),
    ("maps.stop-computing", "semaprax.arithmetic.v1|4"),
];

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("maps.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn body(statements: &str) -> String {
    format!("module test.m;\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn refusal(source: &str) -> Diagnostic {
    match parse(source, Path::new("maps.spx")) {
        Err(diagnostic) => diagnostic,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}")),
    }
}

/// `main` returns the result of `id`, so every engine can start there.
fn starting_at(id: &str) -> String {
    let name = id.trim_start_matches("maps.").replace('-', "_");
    let main = "{\n    transport()\n}";
    assert!(MAPS.contains(main));
    MAPS.replace(main, &format!("{{\n    {name}()\n}}"))
}

#[test]
fn map_syntax_is_the_explicit_form() {
    let written = program(MAPS);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&written);
    for form in [
        "squares = map_set<i64, i64>(squares, i, i * i);",
        "map_key_at<i64, i64>(squares, ",
        "map_value_at<i64, i64>(squares, ",
        "map_has<string, i64>(counts, \"b\")",
        "map_value_at<string, i64>(counts, map_len<string, i64>(counts))",
        "let mut groups: Map<string, string> = map_new<string, string>(4usize);",
        "map_has<string, string>(groups, key)",
        "seen = map_set<i64, bool>(seen, 2, true);",
        "map_has<i64, bool>(seen, a)",
        "seen = map_remove<i64, bool>(seen, 2);",
        "map_has(counts, string_from_str(word))",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    for short in ["counts[", " in squares", "map_insert", "map_contains"] {
        assert!(!canonical.contains(short), "{short}\n{canonical}");
    }
    let reparsed = program(&canonical);
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
}

#[test]
fn map_syntax_agrees_on_every_engine() {
    for (id, expected) in CASES {
        let source = starting_at(id);
        let outcome = crate::probes::interpret_main(&source, id)["payload"]["outcome"].clone();
        let observed = if outcome["kind"] == "returned" {
            format!("ok|{}", outcome["value"].as_str().unwrap())
        } else {
            let status = &outcome["status"];
            format!(
                "{}|{}",
                status["domain_id"].as_str().unwrap(),
                status["code"]
            )
        };
        assert_eq!(&observed, expected, "{id}");
    }
    native_balances_owners(MAPS, CASES);
}

/// One arena with the exact peak of the largest case serves every call, so
/// owners that a failed call kept would exhaust it.
#[test]
fn map_syntax_settles_on_core_wasm() {
    for (id, expected) in CASES {
        let (domain, value) = expected.split_once('|').unwrap();
        let probe = if domain == "ok" {
            format!("if(instance.exports.semaprax_main()!=={value}n)throw Error('{id} changed');")
        } else {
            format!("let failed=false;try{{instance.exports.semaprax_main();}}catch(error){{const status=semanticStatus(error);if(status===null||status.domain_id!=={domain:?}||status.code!=={value})throw error;failed=true;}}if(!failed)throw Error('{id} did not fail');")
        };
        wasm::run_with(&starting_at(id), &probe, 3, 12);
    }
}

/// `map_set`, `map_insert` and `map_remove` as statements assign their map.
#[test]
fn bare_map_updates_assign_the_map_on_interpreter_and_native() {
    let source = r#"module maps.bare;

@id("maps.bare")
fn bare() -> i64
{
    let mut m = map_new<string, i64>(4usize);
    let base = "c";
    let view = string_as_str(base);
    map_insert(m, "a", 1);
    map_set(m, "b", 2);
    map_remove(m, "a");
    map_set(m, view, 40);
    let mut i = 0;
    while i < 2 {
        map_insert(m, "d", i);
        i += 1;
    }
    map_get_or(m, "b", 0) * 1000 + i64_from_usize(map_len(m)) * 100 + map_get_or(m, "c", 0) + map_get_or(m, "d", 0)
}

@id("app.main")
fn main() -> i64
{
    bare()
}
"#;
    let written = program(source);
    let errors = verify::verify(&written);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&written);
    for form in [
        "m = map_set(m, \"a\", 1);",
        "m = map_set(m, \"b\", 2);",
        "m = map_remove(m, \"a\");",
        "m = map_set(m, \"d\", i);",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    let reparsed = program(&canonical);
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    let result = crate::probes::interpret_main(source, "bare-map-updates");
    assert_eq!(result["payload"]["outcome"]["value"], "2341", "{result}");
    native_balances_owners(source, &[("maps.bare", "ok|2341")]);

    // Maps other than `Map<string, i64>` keep their types in the printed calls.
    let typed = format::canonical(&program(&body(
        "let mut m: Map<i64, i64> = map_new(4usize); map_insert(m, 1, 2); let n = map_len(m); 0",
    )));
    for form in [
        "map_new<i64, i64>(4usize)",
        "m = map_set<i64, i64>(m, 1, 2);",
        "map_len<i64, i64>(m)",
    ] {
        assert!(typed.contains(form), "{form}\n{typed}");
    }
}

/// Operands run left to right, also when they read the map they change.
#[test]
fn map_assignment_keeps_operand_order() {
    for (statements, expected) in [
        ("let mut m = map_new<i64, i64>(4usize); m[1] = 5; let mut k = 1; m[k] = { k = 2; m[1] + 1 }; m[1] * 10 + k", "62"),
        ("let mut m = map_new<string, i64>(4usize); m[\"a\"] = 5; let mut k = \"a\"; m[k] = { k = string_concat(k, \"b\"); m[\"a\"] + 1 }; m[\"a\"] * 10 + string_len(k)", "62"),
        ("let mut m = map_new<i64, i64>(4usize); m[1] = 5; m[m[1]] = 7; m[5]", "7"),
    ] {
        let source = body(statements).replace("\"main\"", "\"app.main\"");
        let result = crate::probes::interpret_main(&source, statements);
        let outcome = &result["payload"]["outcome"];
        assert_eq!(outcome["value"], expected, "{statements}: {result}");
    }
}

#[test]
fn map_syntax_refusals_name_the_fix() {
    let map = "let mut m = map_new<i64, i64>(4usize); m[1] = 1;";
    for (statements, code, fix) in [
        ("m[1] += 1; 0", "SPX-P106", "`m = map_add(m, 1, 1);`"),
        ("m[1] -= 2; 0", "SPX-P106", "`m = map_add(m, 1, -2);`"),
        ("m[1] *= 2; 0", "SPX-P106", "fails when the key is missing"),
        (
            "let k = 1; m[k + 1] += k + 1; 0",
            "SPX-P106",
            "`m = map_add(m, key, n);`",
        ),
        ("for k in m { m[k] = 2; } 0", "SPX-T284", "a second map"),
        (
            "for (k, v) in m { if v == 1 { m = map_remove(m, k); } } 0",
            "SPX-T284",
            "a second map",
        ),
        ("let n = 3; for (k, v) in n { } 0", "SPX-T284", "Map<K, V>"),
        ("let n = 3; n[1]", "SPX-P106", "Map<K, V>"),
        (
            "m = map_put(m, 1, 2); 0",
            "SPX-T203",
            "`map_set(map, key, value)`",
        ),
    ] {
        let diagnostic = refusal(&body(&format!("{map} {statements}")));
        assert_eq!(diagnostic.code, code, "{statements}: {diagnostic}");
        let help = diagnostic.help.clone().unwrap_or_default();
        assert!(help.contains(fix), "{statements}: {diagnostic}");
    }
    for statements in ["map_set(m, 2, 3); 0", "map_remove(m, 1); 0"] {
        let fixed = map.replace("let mut m", "let m").replace(" m[1] = 1;", "");
        let diagnostic = refusal(&body(&format!("{fixed} {statements}")));
        assert_eq!(diagnostic.code, "SPX-U101", "{statements}: {diagnostic}");
        assert!(diagnostic.message.contains("`let mut`"), "{diagnostic}");
    }
    for (statements, code) in [
        ("for k in m { map_remove(m, k); } 0", "SPX-T284"),
        ("m[\"a\"]", "SPX-T205"),
        // Without a capacity the map holds as many keys as a map can.
        ("let n = map_new<i64, i64>(1usize, 2usize); 0", "SPX-T204"),
        ("m[1] = true; 0", "SPX-T205"),
        ("let other = m; m[1]", "SPX-O101"),
        ("for k in m { let other = m; } 0", "SPX-T252"),
    ] {
        let diagnostic = refusal(&body(&format!("{map} {statements}")));
        assert_eq!(diagnostic.code, code, "{statements}: {diagnostic}");
    }
    let open = program(&body(&format!(
        "{map} let n = map_new<i64, i64>(); m[1] * 10 + i64_from_usize(n.len())"
    )));
    assert!(verify::verify(&open).is_empty());
    assert!(format::canonical(&open).contains("let n = map_new<i64, i64>(65536usize);"));
    let contract = refusal(
        "module test.m;\n@id(\"f\")\nfn f(m: borrow Map<i64, i64>) -> i64\n    requires m[1] > 0\n{\n    0\n}\n",
    );
    assert_eq!(contract.code, "SPX-P106");
    assert!(contract
        .help
        .unwrap()
        .contains("map_get_or(m, key, default)"));
}

/// A function of the file keeps its name and its meaning.
#[test]
fn own_functions_keep_the_common_names() {
    let source = "module test.m;\n@id(\"insert\")\nfn map_insert(a: i64, b: i64) -> i64\n{\n    a + b\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    map_insert(2, 3)\n}\n";
    assert!(format::canonical(&program(source)).contains("map_insert(2, 3)"));
    let result = crate::probes::interpret_main(source, "own-insert");
    assert_eq!(result["payload"]["outcome"]["value"], "5");
}

/// The key type of a typed call decides what `+` means for its result.
#[test]
fn numeric_keys_are_not_text() {
    let source = body("    let mut m = map_new<i64, i64>(4usize);\n    m[4] = 5;\n    let k = map_key_at<i64, i64>(m, 0usize);\n    let v = map_value_at<i64, i64>(m, 0usize);\n    let mut total = 0;\n    total = total + k + v;\n    total")
        .replace("\"main\"", "\"app.main\"");
    let result = crate::probes::interpret_main(&source, "numeric-keys");
    assert_eq!(result["payload"]["outcome"]["value"], "9");
}

/// Counting the characters of a text: a `char` that stands where a map takes a
/// `string` is the text of that one character, in every form of a map call.
#[test]
fn a_char_is_a_text_key() {
    let short = r#"module app.letters;

@id("app.main")
fn main() -> i64
{
    let text = "banana \u{e9}";
    let mut counts = map_new(16usize);
    for c in text {
        counts[c] = counts.get_or(c, 0) + 1;
    }
    let mut firsts: Map<string, string> = map_new(16usize);
    for c in text {
        if !firsts.contains_key(c) {
            firsts.insert(c, c);
        }
    }
    firsts.remove('n');
    let mut order = "";
    for (letter, count) in counts {
        order = order + letter + string_from_i64(count);
    }
    if order == " 1a3b1n2\u{e9}1" && firsts['a'] == "a" && !map_has(firsts, 'n') { counts['a'] * 10 + (map_len(firsts) as i64) } else { 0 }
}
"#;
    let explicit = short
        .replace("counts[c]", "counts[string_from_char(c)]")
        .replace("get_or(c,", "get_or(string_from_char(c),")
        .replace("contains_key(c)", "contains_key(string_from_char(c))")
        .replace(
            "insert(c, c)",
            "insert(string_from_char(c), string_from_char(c))",
        )
        .replace("remove('n')", "remove(string_from_char('n'))")
        .replace("firsts['a']", "firsts[string_from_char('a')]")
        .replace("(firsts, 'n')", "(firsts, string_from_char('n'))")
        .replace("counts['a']", "counts[string_from_char('a')]");
    let printed = format::canonical(&program(short));
    assert_eq!(printed, format::canonical(&program(&explicit)));
    assert_eq!(printed, format::canonical(&program(&printed)));
    let result = crate::probes::interpret_main(short, "letters");
    assert_eq!(result["payload"]["outcome"]["value"], "34", "{result}");
    native_balances_owners(short, &[("app.main", "ok|34")]);
    // The key of a map from numbers stays what it is.
    let number = refusal(&body(
        "let mut m = map_new<i64, i64>(4usize); m['a'] = 1; 0",
    ));
    assert_eq!(number.code, "SPX-T205", "{number}");
    for (key, fix) in [
        ("char", "`m[c] = m.get_or(c, 0) + 1;`"),
        ("usize", "`m[n as i64]`"),
        ("f64", "K string/i64/bool"),
    ] {
        let source = body(&format!("let m: Map<{key}, i64> = map_new(4usize); 0"));
        let error = parse(&source, Path::new("maps.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-T274", "{key}: {error}");
        assert!(error.help.clone().unwrap().contains(fix), "{key}: {error}");
    }
}
