//! A decoded JSON schema that is compiled once and applied to decoded values
//! (#3848, `scripts/json_schema/COMPILED.md`): the same answers on the
//! interpreter, native C11 and the web package.

use super::default_prints as prints;
use semaprax::{format, graph, parse, verify};
use serde_json::Value;
use std::path::Path;

const LIBRARY: &str = include_str!("../../../scripts/json_schema/compiled.spx");
const CASES: &str =
    include_str!("../../../benchmarks/cross-language-v1/ailang/compiled-schema/cases.json");
const AILANG: &str = include_str!(
    "../../../benchmarks/cross-language-v1/ailang/compiled-schema/compiled_schema.ail"
);

/// What a caller writes: it branches on the variants and prints one line.
const CALLER: &str = r#"
@id("caller.rule")
fn rule_name(rule: SchemaRule) -> string
{
    match rule {
        SchemaRule::NoRule {} => "none",
        SchemaRule::TypeRule {} => "type",
        SchemaRule::EnumRule {} => "enum",
        SchemaRule::ConstRule {} => "const",
        SchemaRule::MinLength {} => "minLength",
        SchemaRule::MaxLength {} => "maxLength",
        SchemaRule::Minimum {} => "minimum",
        SchemaRule::Maximum {} => "maximum",
        SchemaRule::ExclusiveMinimum {} => "exclusiveMinimum",
        SchemaRule::ExclusiveMaximum {} => "exclusiveMaximum",
        SchemaRule::MinItems {} => "minItems",
        SchemaRule::MaxItems {} => "maxItems",
        SchemaRule::Required {} => "required",
        SchemaRule::AdditionalProperties {} => "additionalProperties",
        SchemaRule::FalseSchema {} => "false",
    }
}

@id("caller.state")
fn state_name(state: SchemaState) -> string
{
    match state {
        SchemaState::Ready {} => "ready",
        SchemaState::Malformed {} => "malformed",
        SchemaState::Unsupported {} => "unsupported",
        SchemaState::TooLarge {} => "too large",
    }
}

@id("caller.outcome")
fn outcome_name(outcome: SchemaOutcome) -> string
{
    match outcome {
        SchemaOutcome::Valid {} => "valid",
        SchemaOutcome::Invalid {} => "invalid",
        SchemaOutcome::ValueTooLarge {} => "value too large",
        SchemaOutcome::NotReady {} => "not ready",
    }
}

@id("caller.compiled")
fn compiled(text: string) -> CompiledSchema
{
    let source: Json = json_parse(text).unwrap();
    schema_compile(source)
}

@id("caller.state_line")
fn state_line(text: string)
{
    let schema = compiled(text);
    let name = state_name(schema_state(schema));
    let path = string_from_str(string_as_str(schema.path));
    println(name + " " + path);
}

@id("caller.verdict_line")
fn verdict_line(schema: borrow CompiledSchema, value: borrow Json)
{
    let verdict = schema_validate(schema, value);
    let mut line = outcome_name(schema_outcome(verdict));
    if verdict.status == 1 {
        let rule = rule_name(schema_rule(verdict));
        let path = string_from_str(string_as_str(verdict.path));
        line += " " + rule + " " + path;
        if verdict.code == 12 {
            let name = string_from_str(string_as_str(verdict.name));
            line += " " + name;
        }
    }
    println(line);
}

@id("caller.check")
fn check(schema: borrow CompiledSchema, text: string)
{
    let value: Json = json_parse(text).unwrap();
    verdict_line(schema, value);
}
"#;

fn program(main: &str) -> String {
    format!("{LIBRARY}{CALLER}\n@id(\"app.main\")\nfn main()\n{{\n{main}}}\n")
}

/// `check` of each document with one compiled schema, `passes` times.
fn checks(schema: &str, rows: &[(&str, &str)], passes: usize) -> (String, String) {
    let mut main = format!("    let schema = compiled({schema:?});\n");
    let mut expected = String::new();
    for _ in 0..passes {
        for (document, answer) in rows {
            main.push_str(&format!("    check(schema, {document:?});\n"));
            expected.push_str(&format!("{answer}\n"));
        }
    }
    (program(&main), expected)
}

fn agrees(schema: &str, rows: &[(&str, &str)]) {
    let (source, expected) = checks(schema, rows, 1);
    prints(&source, 0, &expected);
}

#[test]
fn one_compiled_schema_serves_the_shared_cases_twice() {
    let shared: Value = serde_json::from_str(CASES).unwrap();
    let schema = shared["schema"].as_str().unwrap();
    let rows: Vec<_> = (shared["cases"].as_array().unwrap().iter())
        .map(|case| {
            (
                case["document"].as_str().unwrap(),
                case["expected"].as_str().unwrap(),
            )
        })
        .collect();
    let (source, expected) = checks(schema, &rows, 2);
    // The unused state_line helper also calls compiled. Check the entry
    // body that actually drives these two passes.
    let (_, entry) = source.split_once("fn main()").unwrap();
    assert_eq!(entry.matches("compiled(").count(), 1);
    assert_eq!(entry.matches("check(schema, ").count(), rows.len() * 2);
    assert!(!LIBRARY.contains("json_parse("));
    prints(&source, 0, &expected);

    // The AILANG file holds the same schema and documents in the same order.
    let mut rest = AILANG;
    for text in std::iter::once(schema).chain(rows.iter().map(|(document, _)| *document)) {
        let literal = format!("({}", serde_json::to_string(text).unwrap());
        let call = format!("check(s, {}", serde_json::to_string(text).unwrap());
        let wanted = if text == schema { literal } else { call };
        let at = rest
            .find(&wanted)
            .unwrap_or_else(|| panic!("the AILANG file lacks {wanted}"));
        rest = &rest[at + wanted.len()..];
    }
    assert_eq!(AILANG.matches("check(s, ").count(), rows.len());
}

/// A schema is refused before any value, with the place in the schema.
#[test]
fn malformed_and_unsupported_schemas_are_not_invalid_values() {
    let names: Vec<_> = (0..65).map(|n| format!("\"p{n}\":true")).collect();
    let wide = format!("{{\"properties\":{{{}}}}}", names.join(","));
    let nested = |depth: usize| {
        format!(
            "{}true{}",
            "{\"items\":".repeat(depth - 1),
            "}".repeat(depth - 1)
        )
    };
    let (deepest, deeper) = (nested(32), nested(33));
    let deeper_path = format!("too large {}", "/items".repeat(32));
    let rows = [
        ("{}", "ready "),
        (
            r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","title":"t"}"#,
            "ready ",
        ),
        ("3", "malformed "),
        (r#"{"type":"integr"}"#, "malformed /type"),
        (r#"{"type":["null","null"]}"#, "malformed /type"),
        (r#"{"properties":[]}"#, "malformed /properties"),
        (r#"{"required":["a","a"]}"#, "malformed /required"),
        (r#"{"minLength":-1}"#, "malformed /minLength"),
        (r#"{"maxItems":1.5}"#, "malformed /maxItems"),
        (r#"{"enum":[]}"#, "malformed /enum"),
        (r#"{"enum":[1,1]}"#, "malformed /enum"),
        (r#"{"enum":[1,1.0]}"#, "unsupported /enum"),
        (r#"{"enum":["a","\u0061"]}"#, "malformed /enum"),
        (
            r#"{"properties":{"a/b":{"items":7}}}"#,
            "malformed /properties/a~1b/items",
        ),
        (r##"{"$ref":"#"}"##, "unsupported /$ref"),
        (r#"{"minimum":1.5}"#, "unsupported /minimum"),
        (r#"{"enum":[1,[1]]}"#, "unsupported /enum"),
        (
            r#"{"properties":{"a":{"oneOf":[]}}}"#,
            "unsupported /properties/a/oneOf",
        ),
        (wide.as_str(), "too large /properties"),
        (deepest.as_str(), "ready "),
        (deeper.as_str(), deeper_path.as_str()),
    ];
    let mut main = String::new();
    let mut expected = String::new();
    for (schema, answer) in rows {
        main.push_str(&format!("    state_line({schema:?});\n"));
        expected.push_str(&format!("{answer}\n"));
    }
    prints(&program(&main), 0, &expected);

    // A refused schema accepts nothing.
    agrees(r#"{"unknownKeyword":true}"#, &[("1", "not ready")]);
}

#[test]
fn numbers_compare_exactly() {
    agrees(
        r#"{"type":"integer","minimum":9007199254740993}"#,
        &[
            ("9007199254740993", "valid"),
            ("9007199254740992", "invalid minimum "),
            ("99999999999999999999", "valid"),
            ("-99999999999999999999", "invalid minimum "),
            ("1e30", "valid"),
            ("-1e30", "invalid minimum "),
            ("1.5", "invalid type "),
        ],
    );
    agrees(
        r#"{"exclusiveMinimum":0,"exclusiveMaximum":2}"#,
        &[
            ("0.5", "valid"),
            ("1.5", "valid"),
            ("0", "invalid exclusiveMinimum "),
            ("-0.5", "invalid exclusiveMinimum "),
            ("2.0", "invalid exclusiveMaximum "),
            ("\"text\"", "valid"),
        ],
    );
    agrees(
        r#"{"enum":[1,null,"1"]}"#,
        &[
            ("1.0", "valid"),
            ("null", "valid"),
            ("\"1\"", "valid"),
            ("true", "invalid enum "),
            ("1.5", "invalid enum "),
        ],
    );
}

#[test]
fn members_use_their_own_schema_or_the_additional_one() {
    agrees(
        r#"{"properties":{"no":false,"a":{"type":["string","null"]}},"required":["b"],"additionalProperties":{"type":"integer"}}"#,
        &[
            (r#"{"a":null,"b":1,"c":2}"#, "valid"),
            (r#"{"a":1,"b":1}"#, "invalid type /a"),
            (r#"{"b":"x"}"#, "invalid type /b"),
            (r#"{"a":"x"}"#, "invalid required  b"),
            (r#"{"b":1,"no":0}"#, "invalid false /no"),
        ],
    );
}

#[test]
fn a_value_over_the_node_limit_has_its_own_outcome() {
    // The decoded form is made directly, as the limit comes before any read.
    let main = r#"    let schema = compiled("true");
    let most: Json = nulls(16384);
    let over: Json = nulls(16385);
    verdict_line(schema, most);
    verdict_line(schema, over);
"#;
    let source = program(main)
        + r#"
@id("caller.nulls")
fn nulls(count: i64) -> Json
{
    let mut nodes: Vec<i64> = [0, 4, 1];
    let mut at = 1;
    while at < count {
        nodes.push(0);
        nodes.push(4);
        nodes.push(at + 1);
        at += 1;
    }
    Json { text: "null", nodes: nodes }
}
"#;
    prints(&source, 0, "valid\nvalue too large\n");
}

/// Source and graph: the canonical text is the same program.
#[test]
fn the_library_survives_formatting_and_keeps_its_identities() {
    let path = Path::new("schema.spx");
    let (source, _) = checks("true", &[("1", "valid")], 1);
    let program = parse(&source, path).unwrap();
    let errors: Vec<_> = (verify::verify(&program).into_iter())
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let full = format::canonical(&program);
    let again = parse(&full, path).unwrap();
    assert_eq!(format::canonical(&again), full);
    let graph = graph::to_json(&program).unwrap();
    assert_eq!(graph::to_json(&again).unwrap(), graph);
    for id in ["schema.compile", "schema.validate", "schema.rule.required"] {
        assert!(graph.contains(&format!("\"{id}\"")), "{id}");
    }
}
