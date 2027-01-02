//! A JSON value in one file (#3075, `docs/JSON-VALUE-V1.md`): the same text on the
//! interpreter, native C11 and the web package.

use super::{default_fails as fails, default_prints as prints};
use semaprax::{format, formatted, graph, parse, verify};
use std::path::Path;

const READS: &str = r#"module app.json;

fn read(text: string) -> Result<i64, string> {
    let v = json_parse(text)?;
    println(v["user"]["name"].as_string().unwrap_or("?"));
    println(v["items"][1].as_i64().unwrap_or(-1));
    println(v["items"][2].as_f64().unwrap());
    println(f64(v["items"][0]) + 0.5);
    println(v["items"].len());
    println(v.has("nope"));
    println(v["items"].kind());
    println(v["user"]);
    let mut sum = 0;
    for item in v["items"] {
        if let Some(n) = item.as_i64() { sum += n; }
    }
    println(sum);
    for (key, value) in v["user"] { println(f"{key}: {value}"); }
    for key in v.keys() { println(key); }
    match v.get("user") {
        Some(user) => println(i64(user["age"])),
        None => println("nobody"),
    }
    let user = v["user"];
    println(user);
    Ok(user.len())
}

fn main() {
    match read("{\"user\": {\"name\": \"J\\u00f6\", \"age\": 30}, \"items\": [1, 22, 3.50]}") {
        Ok(n) => println(n),
        Err(e) => println(e),
    }
    match read("[1, 2") { Ok(n) => println(n), Err(e) => println(e), }
}
"#;

#[test]
fn a_text_is_read_by_key_and_index() {
    prints(
        READS,
        0,
        "Jö\n22\n3.5\n1.5\n3\nfalse\narray\n{\"name\":\"Jö\",\"age\":30}\n23\n\
         name: \"Jö\"\nage: 30\nuser\nitems\n30\n{\"name\":\"Jö\",\"age\":30}\n2\n\
         expected `,` or `]` at byte 5 (line 1, column 6)\n",
    );
}

const BUILDS: &str = r#"module app.json;

fn tagged(names: Vec<string>) -> Json {
    let mut out: Json = {"tags": [], "n": 0};
    let mut i = 0;
    for name in names {
        i += 1;
        out["tags"].push(name);
        out[f"k{i}"] = i * 2;
    }
    out["n"] = names.len();
    out
}

fn main() {
    let mut v = json_object();
    v["low"] = -9223372036854775807 - 1;
    v["x"] = 0.1;
    v.set("ok", i64(v["low"]) < 0);
    v["text"] = "a \"b\"\n\u{1}é";
    v["none"] = null;
    v["in"] = {"list": [1, 2.0, "c", [true, {}]]};
    println(v);
    v["x"] = 1e21;
    v["in"]["list"] = [];
    let names = ["p", "q"];
    v["in"]["list"].push(tagged(names));
    println(v["in"]);
    let again = json_parse(v.to_string()).unwrap();
    println(again.to_string() == v.to_string());
}
"#;

#[test]
fn a_value_is_built_and_written() {
    prints(
        BUILDS,
        0,
        "{\"low\":-9223372036854775808,\"x\":0.1,\"ok\":true,\"text\":\"a \\\"b\\\"\\n\\u0001é\",\
         \"none\":null,\"in\":{\"list\":[1,2.0,\"c\",[true,{}]]}}\n\
         {\"list\":[{\"tags\":[\"p\",\"q\"],\"n\":2,\"k1\":2,\"k2\":4}]}\ntrue\n",
    );
}

/// One text on each line, and what the program prints for it.
#[test]
fn every_text_has_one_answer() {
    let cases = [
        (r#" { "b" : 1 , "a" : [ ] } "#, r#"{"b":1,"a":[]}"#),
        (
            r#"[-0, 1E5, 2.50, 1e-7, 12345678901234567890]"#,
            "[-0,100000.0,2.5,1e-07,12345678901234567890]",
        ),
        (r#""\ud83d\ude00\/\u000a\u007f""#, "\"😀/\\n\u{7f}\""),
        (
            r#"{"a": 1, "\u0061": 2}"#,
            "the key \"a\" stands twice in one object at byte 9 (line 1, column 10)",
        ),
        (
            r#""\ud800x""#,
            "half of a UTF-16 pair at byte 1 (line 1, column 2)",
        ),
        (r#""\q""#, "an unknown escape at byte 1 (line 1, column 2)"),
        (
            r#""abc"#,
            "expected `\"`, as the text that starts at byte 0 is open at byte 4 (line 1, column 5)",
        ),
        ("", "expected a value at byte 0 (line 1, column 1)"),
        (
            "01",
            "a digit after a leading zero at byte 1 (line 1, column 2)",
        ),
        ("1.", "expected a digit at byte 2 (line 1, column 3)"),
        ("1e999", "a number outside f64 at byte 0 (line 1, column 1)"),
        ("[1,]", "expected a value at byte 3 (line 1, column 4)"),
        ("{\"a\" 1}", "expected `:` at byte 5 (line 1, column 6)"),
        (
            "[1]\n 2",
            "expected the end of the text at byte 5 (line 2, column 2)",
        ),
    ];
    let mut source = "module app.json;\n\nfn show(text: string) {\n    match json_parse(text) { \
                      Ok(v) => println(v), Err(e) => println(e), }\n}\n\nfn main() {\n"
        .to_owned();
    let mut expected = String::new();
    for (text, answer) in cases {
        let text = text
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n");
        source.push_str(&format!("    show(\"{text}\");\n"));
        expected.push_str(answer);
        expected.push('\n');
    }
    let deep = "    show(string_repeat(\"[\", 128) + string_repeat(\"]\", 128));\n    \
                show(string_repeat(\"[\", 129));\n}\n";
    source.push_str(deep);
    expected.push_str(&format!("{}{}\n", "[".repeat(128), "]".repeat(128)));
    expected.push_str("more than 128 values inside each other at byte 128 (line 1, column 129)\n");
    prints(&source, 0, &expected);
}

#[test]
fn a_missing_key_and_a_wrong_kind_fail_with_a_contract() {
    for read in [
        "v[\"b\"]",
        "v[\"a\"][1]",
        "i64(v[\"a\"])",
        "v[\"a\"][0][\"c\"]",
    ] {
        let source = format!(
            "module app.json;\n\nfn main() {{\n    \
             let v = json_parse(\"{{\\\"a\\\":[1]}}\").unwrap();\n    println({read});\n}}\n"
        );
        fails(
            &source,
            ["`requires` precondition was false", "requires"],
            "semaprax.contract.v1 1",
        );
    }
}

/// `fmt` prints the calls and neither the functions nor the type, and that text is
/// the same program.
#[test]
fn fmt_leaves_out_the_type_and_the_functions() {
    let path = Path::new("json.spx");
    let literal = r#"module app.json;
fn main() { let v = json_parse("[1]").unwrap(); println(v); }
"#;
    for source in [literal, READS, BUILDS] {
        let mut program = parse(source, path).unwrap();
        // Single-file fmt supplies the main identity before shortening.
        semaprax::write_main_identity(&mut program);
        let errors: Vec<_> = verify::verify(&program)
            .into_iter()
            .filter(|item| item.severity.is_error())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        let full = format::canonical(&program);
        assert_eq!(format::canonical(&parse(&full, path).unwrap()), full);
        let short = formatted(source, path).unwrap();
        assert!(!short.contains("record Json"), "{short}");
        assert!(!short.contains("fn json_"), "{short}");
        assert_eq!(formatted(&short, path).unwrap(), short);
        let again = parse(&short, path).unwrap();
        assert_eq!(format::canonical(&again), full);
        assert_eq!(
            graph::to_json(&again).unwrap(),
            graph::to_json(&program).unwrap()
        );
    }
}

#[test]
fn a_file_with_its_own_type_keeps_it() {
    let source = "module app.json;\n\nrecord Json { n: i64 }\n\nfn json_parse(n: i64) -> Json { \
                  Json { n: n } }\n\nfn main() {\n    let v = json_parse(3);\n    \
                  println(v.n);\n}\n";
    prints(source, 0, "3\n");
    let case = "module app.json;\n\nvariant Kind { Json, Csv }\n\nfn main() {\n    \
                let kind = Kind::Json {};\n    \
                println(match kind { Kind::Json {} => 1, Kind::Csv {} => 2, });\n}\n";
    prints(case, 0, "1\n");
}

#[test]
fn a_form_without_a_meaning_names_what_to_write() {
    // The shared call span of the supplied JSON functions must not relax
    // adjacency for a borrowed literal in the file itself.
    let gap = r#"fn main() { println(string_from_str(str "x")); }"#;
    assert_eq!(
        parse(gap, Path::new("json.spx")).unwrap_err().code,
        "SPX-P106"
    );
    for (line, wanted) in [
        ("v[0] = 1;", "is not replaced by its number"),
        ("v[\"n\"] += 1;", "has no `+=`"),
        (
            "for x in v { v.push(1); }",
            "does not change while a loop visits its parts",
        ),
        ("println(v.size());", "has no method `size`"),
    ] {
        let source = format!(
            "module app.json;\n\nfn main() {{\n    let mut v = json_array();\n    {line}\n}}\n"
        );
        let error = parse(&source, Path::new("json.spx")).unwrap_err();
        assert!(error.to_string().contains(wanted), "{line}: {error}");
    }
}

#[path = "json_values/unwrap.rs"]
mod unwrap;

/// Inputs are written independently of the Json printer. Its own output
/// would never exercise all these escape spellings or decoded duplicates.
#[test]
fn borrowed_json_tokens_keep_alternate_spellings_and_slice_boundaries() {
    use std::fmt::Write;
    let mut source = String::from(
        "module app.json;\n\nfn show(text: string) {\n    match json_parse(text) { \
         Ok(v) => println(v), Err(e) => println(e), }\n}\n\nfn main() {\n",
    );
    let mut expected = String::new();
    for text in [
        r#""\/\u002f\u002F\u005C\u0022\u0000""#,
        r#""\u0008\u000C\u000a\u000D\u0009""#,
        r#""\uD7FF\ue000\uD800\uDC00\uDbFf\udFfF""#,
        r#""é\u00e9🐈\uD83D\uDC08""#,
    ] {
        let value: String = serde_json::from_str(text).unwrap();
        writeln!(source, "    show({text:?});").unwrap();
        writeln!(expected, "{}", serde_json::to_string(&value).unwrap()).unwrap();
    }
    for prefix in [
        r#"{"🐈":0,"#,
        r#"{"🐈":0,"a":1,"b":2,"c":3,"d":4,"e":5,"f":6,"g":7,"#,
    ] {
        let text = format!(r#"{prefix}"\uD83D\udc08":8}}"#);
        writeln!(source, "    show({text:?});").unwrap();
        writeln!(
            expected,
            "the key \"🐈\" stands twice in one object at byte {} (line 1, column {})",
            prefix.len(),
            prefix.chars().count() + 1
        )
        .unwrap();
    }
    // Complete the first token, then refuse at the following byte.
    // Neither side of the Slice<u8> limit may fail during extraction.
    source.push_str("    let mut padding = \"x\";\n");
    source.push_str("    for i in 0..16 { padding = string_repeat(padding, 2); }\n");
    source.push_str("    show(\"0\" + padding + string_slice(padding, 1, 65536));\n");
    source.push_str("    show(\"0\" + padding + padding);\n}\n");
    expected.push_str(&"expected the end of the text at byte 1 (line 1, column 2)\n".repeat(2));
    prints(&source, 0, &expected);
}

#[test]
fn parsing_alone_does_not_reserve_the_projection_helper() {
    let source = r#"module app.json;
@id("app.own_cut") fn json_cut() -> i64 { 7 }
@id("app.main") fn main() -> i64 {
    match json_parse("0") { Ok(value) => json_cut(), Err(error) => 0, }
}
"#;
    let path = Path::new("own.spx");
    let program = parse(source, path).unwrap();
    let short = formatted(source, path).unwrap();
    assert!(short.contains("fn json_cut("));
    assert!(!short.contains("fn json_parse("));
    assert_eq!(formatted(&short, path).unwrap(), short);
    let full = format::canonical(&program);
    assert_eq!(full.matches("fn json_cut(").count(), 1);
    assert!(!full.contains("byte_range("));
    let graph = graph::to_json(&program).unwrap();
    assert!(graph.contains("app.own_cut"));
    assert_eq!(
        graph,
        graph::to_json(&parse(&short, path).unwrap()).unwrap()
    );
    prints(&short, 7, "");
    let uses_helper = source.replace(
        "=> json_cut()",
        "=> { let held: Json = value; held.as_i64().unwrap_or(0) }",
    );
    let error = parse(&uses_helper, path).unwrap_err();
    assert_eq!(error.code, "SPX-S113");
    assert!(error.message.contains("json_cut"));
}

#[test]
fn compact_json_edits_on_both_sides_of_the_slice_limit() {
    // Use the provided scalar constructor for a known-valid quoted value.
    // The test spends its steps on field lookup, projection and mutation.
    let shell = r#"{"pad":"é","n":7}"#.len();
    let source = r#"module app.json;

fn probe(size: i64) {
    let mut pad = "x";
    for i in 0..17 { pad = string_repeat(pad, 2); }
    let body = string_slice(pad, 0, size - SHELL);
    let quoted = "\"" + body + "é\"";
    let mut v: Json = json_with(json_object(), "pad", json_plain(quoted));
    v["n"] = 7;
    println(string_len(v.to_string()));
    println(v["n"].as_i64().unwrap_or(-1));
    let part = v["pad"];
    println(string_len(part.to_string()));
    v["n"] = "🐈";
    println(v["n"].as_string().unwrap_or("bad"));
    println(v["n"].as_i64().unwrap_or(-1));
    v["pad"] = "é";
    println(v);
}

fn main() {
    probe(131072);
    probe(131073);
}
"#
    .replace("SHELL", &shell.to_string());
    let mut expected = String::new();
    for size in [131072, 131073] {
        let quoted = size - shell + "\"é\"".len();
        expected.push_str(&format!(
            "{size}\n7\n{quoted}\n🐈\n-1\n{{\"pad\":\"é\",\"n\":\"🐈\"}}\n"
        ));
    }
    prints(&source, 0, &expected);
}

/// Both spellings move a selected Json into the result. A missing field and
/// a parser error are different outcomes, even if the default is empty.
const FIELD_RESULT: &str = r#"module p.fallback;

@id("read")
fn read(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    match own v.get("fields") { Some(fields) => Ok(fields), None => Ok(json_object()), }
}

@id("early")
fn early(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    if let Some(fields) = v.get("fields") { return Ok(fields); }
    Ok(json_object())
}

@id("strict")
fn strict(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    match own v.get("fields") { Some(fields) => Ok(fields), None => Err("missing"), }
}

@id("emit")
fn emit(doc: own Json) { println(doc); }

@id("explain")
fn explain(problem: string) { println(problem); }

@id("example")
fn example(input: string) {
    match own read(input) { Ok(a) => emit(a), Err(problem) => explain(problem), }
    match own early(input) { Ok(b) => emit(b), Err(problem) => explain(problem), }
    match own strict(input) { Ok(c) => emit(c), Err(problem) => explain(problem), }
}

@id("main")
fn main() {
    example("{}");
    example("{\"fields\":{}}");
    example("{\"fields\":{\"é\":[1,true]}}");
    example("");
}
"#;

#[test]
fn owned_json_field_results_round_trip_and_settle_on_every_engine() {
    let path = Path::new("fields.spx");
    let program = parse(FIELD_RESULT, path).unwrap();
    let graph = graph::to_json(&program).unwrap();
    let short = formatted(FIELD_RESULT, path).unwrap();
    assert_eq!(formatted(&short, path).unwrap(), short);
    let restored = parse(&short, path).unwrap();
    assert_eq!(graph::to_json(&restored).unwrap(), graph);
    let graph: serde_json::Value = serde_json::from_str(&graph).unwrap();
    for id in ["read", "early", "strict"] {
        let function = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .unwrap();
        assert_eq!(function["result"]["ownership_mode"], "own");
        assert!(function["calls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|callee| callee == "p.fallback.json_get"));
        let exits = function["cleanup"]["exits"].as_array().unwrap();
        let commits = exits
            .iter()
            .filter(|exit| exit["continuation"]["kind"] == "commit_result")
            .collect::<Vec<_>>();
        assert!(!commits.is_empty());
        for exit in commits {
            assert_eq!(exit["continuation"]["source"]["kind"], "owned");
            let plan = exit["finalize_in_order"].as_array().unwrap();
            assert!(
                plan.iter()
                    .any(|action| action["lifecycle_id"] == "core.vec.drop"),
                "{plan:?}"
            );
            assert!(
                plan.iter()
                    .any(|action| action["lifecycle_id"] == "core.string.drop"),
                "{plan:?}"
            );
        }
    }
    let missing = "{}\n{}\nmissing\n";
    let present = "{\"é\":[1,true]}\n".repeat(3);
    let invalid = "expected a value at byte 0 (line 1, column 1)\n".repeat(3);
    prints(
        &short,
        0,
        &format!("{missing}{}{}{}", "{}\n".repeat(3), present, invalid),
    );
}

#[test]
fn owned_json_field_results_keep_move_and_borrow_refusals() {
    for (mode, body, code) in [
        ("own", "consume(fields) + consume(fields)", "SPX-O101"),
        (
            "own",
            "let first: Json = fields; consume(first) + consume(fields)",
            "SPX-O101",
        ),
        ("borrow", "consume(fields)", "SPX-M103"),
    ] {
        let source = format!(
            r#"module p.fallback;
@id("read") fn read(text: string) -> i64 {{
    let v = json_parse(text).unwrap();
    let selected = v.get("fields");
    match {mode} selected {{ Some(fields) => {{ {body} }}, None => 0, }}
}}
@id("consume") fn consume(x: own Json) -> i64 {{ x.len() }}
@id("main") fn main() -> i64 {{ 0 }}
"#
        );
        let program = parse(&source, Path::new("fields.spx")).unwrap();
        let errors = verify::verify(&program);
        assert!(
            errors
                .iter()
                .any(|error| error.code == code && error.severity.is_error()),
            "{errors:?}"
        );
    }
}
