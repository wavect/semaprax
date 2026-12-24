//! An owned text that a pass uses without a name is released when `continue`,
//! `break` or `return` leaves the pass.

use std::path::Path;

use super::{map_collections_v2::native_balances_owners, wasm_map_collections_v2 as wasm};
use semaprax::{format, graph, parse, verify};

/// Name, statements of the pass, condition of the exit, and the result with
/// `continue` and with `break`. A pass over " a ", "b" or "bb" adds 1 if it
/// does not leave early.
const SHAPES: &[(&str, &str, &str, i64, i64)] = &[
    ("argument", "let n = string_len(string_trim(word));", "n == 1", 1, 0),
    ("compared", "let hit = string_slice(word, 0, 1) == \"b\";", "hit", 1, 1),
    ("reversed", "let hit = \"b\" == string_trim(word);", "hit", 2, 1),
    ("nested", "let n = string_len(string_trim(word) + string_slice(word, 0, 1));", "n == 2", 1, 0),
    ("function", "let n = string_len(marked(word));", "n > 3", 2, 0),
    ("chain", "let hit = word.to_string().contains(\"b\");", "hit", 1, 1),
    ("trimmed", "let hit = string_trim(word).starts_with(\"a\");", "hit", 2, 0),
    ("block", "let n = string_len({ let copy = string_from_str(word); string_trim(copy) });", "n == 1", 1, 0),
    ("choice", "let n = string_len(if string_len(word) > 1 { string_trim(word) } else { word + \"x\" });", "n == 1", 2, 0),
    ("mapped", "let mut seen: Map<string, bool> = map_new(4usize); seen[\"b\"] = true; let hit = map_has(seen, word);", "hit", 2, 1),
    ("condition", "", "string_len(string_trim(word)) == 1 && string_slice(word, 0, 1) == \"b\"", 2, 1),
    ("waiting", "let mut n = 0; while string_len(string_trim(word)) + n < 2 { n += 1; }", "n == 1", 1, 0),
];

/// Every shape followed by `exit`, and a `main` that adds the results.
fn source(exit: &str) -> String {
    let mut text = String::from(
        "module test.exits;\n@id(\"exits.marked\")\nfn marked(word: borrow str) -> string\n{\n    word + \"!\"\n}\n",
    );
    for (name, pass, condition, ..) in SHAPES {
        text.push_str(&format!(
            "@id(\"exits.{name}\")\nfn {name}() -> i64\n{{\n    let words: Vec<string> = [\" a \", \"b\", \"bb\"];\n    let mut total = 0;\n    for word in words {{\n        {pass}\n        if {condition} {{\n            {exit};\n        }}\n        total += 1;\n    }}\n    total\n}}\n"
        ));
    }
    let calls: Vec<_> = SHAPES
        .iter()
        .map(|shape| format!("{}()", shape.0))
        .collect();
    text.push_str(&format!(
        "@id(\"app.main\")\nfn main() -> i64\n{{\n    {}\n}}\n",
        calls.join(" + ")
    ));
    text
}

fn exits() -> [(String, Vec<i64>); 3] {
    [
        (source("continue"), SHAPES.iter().map(|s| s.3).collect()),
        (source("break"), SHAPES.iter().map(|s| s.4).collect()),
        (source("return 7"), SHAPES.iter().map(|_| 7).collect()),
    ]
}

#[test]
fn unnamed_texts_leave_a_pass_on_the_interpreter_and_core_wasm() {
    for (source, results) in exits() {
        let sum: i64 = results.iter().sum();
        let output = crate::probes::run_cli(&source, "text-exits", false);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            sum.to_string(),
            "{source}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        wasm::run_with(
            &source,
            &format!("if(instance.exports.semaprax_main()!=={sum}n)throw Error('sum changed');"),
            3,
            16,
        );
    }
}

#[test]
fn unnamed_texts_leave_no_native_allocation() {
    for (source, results) in exits() {
        let ids: Vec<_> = SHAPES.iter().map(|s| format!("exits.{}", s.0)).collect();
        let values: Vec<_> = results.iter().map(|value| format!("ok|{value}")).collect();
        let cases: Vec<_> = ids
            .iter()
            .zip(&values)
            .map(|(id, value)| (id.as_str(), value.as_str()))
            .collect();
        native_balances_owners(&source, &cases);
    }
}

/// A failure in a later pass also releases what the pass holds.
#[test]
fn a_failing_pass_after_an_early_exit_releases_its_texts() {
    let source = r#"module test.exits;
@id("exits.fails")
fn fails() -> i64
{
    let words: Vec<string> = ["ab", "c"];
    let mut total = 0;
    for word in words {
        if string_len(string_trim(word)) == 2 {
            continue;
        }
        total += string_len(string_trim(word)) + string_len(string_slice(word, 0, 9));
        if string_trim(word) == "x" {
            break;
        }
    }
    total
}
@id("app.main")
fn main() -> i64
{
    fails()
}
"#;
    native_balances_owners(source, &[("exits.fails", "semaprax.text.v1|1")]);
    let output = crate::probes::run_cli(source, "text-exits", false);
    assert!(String::from_utf8_lossy(&output.stderr).contains("semaprax.text.v1/1"));
    wasm::run_with(
        source,
        "let failed=false;try{instance.exports.semaprax_main();}catch(error){const status=semanticStatus(error);if(status===null||status.domain_id!=='semaprax.text.v1'||status.code!==1)throw error;failed=true;}if(!failed)throw Error('no failure');",
        1,
        8,
    );
}

#[test]
fn unnamed_texts_keep_their_canonical_form() {
    for (source, _) in exits() {
        let read = |text: &str| parse(text, Path::new("exits.spx")).unwrap();
        let written = read(&source);
        let errors = verify::verify(&written);
        assert!(errors.is_empty(), "{errors:?}");
        let canonical = format::canonical(&written);
        assert!(canonical.contains("string_len(string_trim(string_from_str(word)))"));
        let explicit = read(&canonical);
        assert_eq!(format::canonical(&explicit), canonical);
        assert_eq!(
            graph::to_json(&written).unwrap(),
            graph::to_json(&explicit).unwrap()
        );
    }
}
