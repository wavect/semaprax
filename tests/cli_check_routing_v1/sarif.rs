//! `check --sarif` writes one SARIF 2.1.0 document with the same bytes each
//! time, and it satisfies the published schema.
use super::*;
use serde_json::Value;

/// OASIS SARIF 2.1.0 errata01, unchanged, from
/// docs.oasis-open.org/sarif/sarif/v2.1.0/errata01/os/schemas/sarif-schema-2.1.0.json
const SCHEMA: &str = include_str!("../data/sarif-schema-2.1.0.json");

/// The structural keywords that the schema uses. `format`, `pattern` and
/// `uniqueItems` are not checked.
fn validate(schema: &Value, node: &Value, value: &Value, at: &str) -> Result<(), String> {
    if let Some(reference) = node["$ref"].as_str() {
        let target = schema.pointer(reference.trim_start_matches('#')).unwrap();
        return validate(schema, target, value, at);
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(options) = node[key].as_array() {
            let mut options = options.iter();
            if !options.any(|option| validate(schema, option, value, at).is_ok()) {
                return Err(format!("{at}: no branch of {key}"));
            }
        }
    }
    let kind = |name: &str| match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        _ => value.is_null(),
    };
    let typed = match &node["type"] {
        Value::String(name) => kind(name),
        Value::Array(names) => names.iter().any(|name| kind(name.as_str().unwrap())),
        _ => true,
    };
    if !typed {
        return Err(format!("{at}: type"));
    }
    if let Some(allowed) = node["enum"].as_array() {
        if !allowed.contains(value) {
            return Err(format!("{at}: enum"));
        }
    }
    let number = value.as_i64();
    if node["minimum"]
        .as_i64()
        .zip(number)
        .is_some_and(|(m, n)| n < m)
    {
        return Err(format!("{at}: minimum"));
    }
    if let Some(object) = value.as_object() {
        for name in node["required"].as_array().into_iter().flatten() {
            if !object.contains_key(name.as_str().unwrap()) {
                return Err(format!("{at}: missing {name}"));
            }
        }
        for (name, member) in object {
            let at = format!("{at}/{name}");
            if let Some(property) = node["properties"].get(name) {
                validate(schema, property, member, &at)?;
            } else if node["additionalProperties"] == Value::Bool(false) {
                return Err(format!("{at}: not allowed"));
            } else if node["additionalProperties"].is_object() {
                validate(schema, &node["additionalProperties"], member, &at)?;
            }
        }
    }
    if let Some(items) = value.as_array() {
        if node["minItems"]
            .as_u64()
            .is_some_and(|m| (items.len() as u64) < m)
        {
            return Err(format!("{at}: minItems"));
        }
        if node["items"].is_object() {
            for (index, item) in items.iter().enumerate() {
                validate(schema, &node["items"], item, &format!("{at}/{index}"))?;
            }
        }
    }
    Ok(())
}

/// Run twice, compare the bytes and validate the document.
fn report(root: &Path, arguments: &[&str], status: i32) -> Value {
    let output = cli(root, arguments);
    same_result(&output, &cli(root, arguments));
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    validate(&schema, &schema, &value, "").unwrap();
    value
}

#[test]
fn sarif_reports_errors_and_lint_findings_as_rules_and_regions() {
    let root = fixture();
    fs::write(root.join("valid.spx"), VALID).unwrap();
    let clean = report(&root, &["valid.spx", "--sarif"], 0);
    assert_eq!(clean["runs"][0]["results"], serde_json::json!([]));

    let unknown = "module s.a;\n@id(\"s.a.main\")\nfn main() -> i64 { missing }\n";
    fs::write(root.join("wrong.spx"), unknown).unwrap();
    let wrong = report(&root, &["wrong.spx", "--sarif"], 1);
    let run = &wrong["runs"][0];
    let row = &run["results"][0];
    assert_eq!(row["level"], "error");
    assert_eq!(run["tool"]["driver"]["rules"][0]["id"], row["ruleId"]);
    assert_eq!(
        row["locations"][0]["physicalLocation"]["region"],
        serde_json::json!({"startLine":3,"startColumn":20,"endLine":3,"endColumn":27})
    );

    let unused =
        "module s.a;\n@id(\"s.a.main\")\nfn main() -> i64 {\n    let spare = 1;\n    0\n}\n";
    fs::write(root.join("lint.spx"), unused).unwrap();
    let plain = report(&root, &["lint.spx", "--sarif"], 0);
    assert_eq!(plain["runs"][0]["results"], serde_json::json!([]));
    let lint = report(&root, &["lint.spx", "--lint", "--sarif"], 0);
    let row = &lint["runs"][0]["results"][0];
    assert_eq!(row["level"], "warning");
    assert!(
        row["ruleId"].as_str().unwrap().starts_with("SPX-LINT"),
        "{row}"
    );
    assert!(
        row["fixes"][0]["artifactChanges"][0]["replacements"][0].is_object(),
        "{row}"
    );
    report(
        &root,
        &["lint.spx", "--lint", "--fatal-warnings", "--sarif"],
        1,
    );

    let both = cli(&root, &["valid.spx", "--sarif", "--json"]);
    assert_eq!(both.status.code(), Some(2));
    fs::remove_dir_all(root).unwrap();
}
