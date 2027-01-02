use super::*;

const ENTITY: &str = r#"module desk;
record Task { title: string, done: bool, }
fn task_valid(title: string) -> bool requires string_len(title) > 0 { true }
"#;
const FORM: &str = r#"
record TaskForm { done: string, title: string, }
fn task_form() -> TaskForm {
    TaskForm { title: "Work item", done: "Is <done>?", }
}
"#;

#[test]
fn labels_follow_the_record_while_storage_keeps_its_order() {
    let source = format!("{ENTITY}{FORM}");
    let path = write_temp("form-order", &source);
    let projected = generate(&path).unwrap();
    let plain = generate(&write_temp("form-plain", ENTITY)).unwrap();
    let js = schema(&projected);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(projected.counts, plain.counts);
    assert_eq!(projected.api, plain.api);
    assert_eq!(projected.files[1..], plain.files[1..]);
    assert!(!js.contains("TaskForm") && !js.contains("task_form"));
    let form = concat!(
        ",\n    form: [",
        "\n      { name: \"done\", label: \"Is <done>?\" },",
        "\n      { name: \"title\", label: \"Work item\" },",
        "\n    ]"
    );
    assert_eq!(js.matches(form).count(), 1);
    assert_eq!(
        schema_body(&projected, &source).replacen(form, "", 1),
        schema_body(&plain, ENTITY)
    );
}

#[test]
fn a_scalar_form_is_still_computed_and_a_record_alone_is_stored() {
    let source = format!(
        "{ENTITY}record TaskForm {{ label: string, }}
fn task_form(title: string) -> string {{ title }}"
    );
    let plain = generate(&write_temp("form-scalar", &source)).unwrap();
    assert_eq!(plain.counts.entities, 2);
    assert!(plain.api.contains("task_form label:string"));
    assert!(schema(&plain).contains("name: \"form\", type: \"string\""));
    assert!(!schema(&plain).contains("form: ["));
}

#[test]
fn forms_refuse_ambiguous_names_accounts_and_dynamic_labels() {
    for (name, body) in [
        ("extra", FORM.replace("done", "other")),
        (
            "missing",
            FORM.replace("done: string, ", "")
                .replace("done: \"Is <done>?\",", ""),
        ),
        ("blank", FORM.replace("Work item", "   ")),
        ("duplicate", FORM.replace("Is <done>?", " Work   item ")),
        (
            "typed",
            FORM.replace("done: string", "done: bool")
                .replace("\"Is <done>?\"", "true"),
        ),
        (
            "dynamic",
            FORM.replace("\"Work item\"", "string_concat(\"Work\", \" item\")"),
        ),
        (
            "param",
            FORM.replace("task_form()", "task_form(done: bool)"),
        ),
        (
            "shadow",
            format!("{FORM}fn task_form_can_write() -> bool {{ true }}"),
        ),
        (
            "reference",
            format!("{FORM}record Link {{ task_form_id: i64, }}"),
        ),
        (
            "account",
            format!("{FORM}fn task_account(title: string, done: bool) -> bool {{ done }}"),
        ),
    ] {
        let errors = generate(&write_temp(
            &format!("form-{name}"),
            &format!("{ENTITY}{body}"),
        ))
        .unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{name}: {errors:?}");
        assert!(errors[0].help.is_some(), "{name}");
    }
    let indirect = FORM.replace("TaskForm { title:", "let label = \"A\"; TaskForm { title:");
    let errors = generate(&write_temp("form-block", &format!("{ENTITY}{indirect}"))).unwrap_err();
    assert_eq!(errors[0].code, "SPX-WA103", "{errors:?}");
}

#[test]
fn controls_and_hints_are_ordered_optional_metadata_only() {
    let plain = r#"module desk;
record Task { title: string, done: bool, mail: string, phone: string, link: string, query: string, notes: string, }
fn task_valid(title: string) -> bool requires string_len(title) > 0 { true }
"#;
    let metadata = r#"
record TaskControls { notes: string, title: string, query: string, mail: string, link: string, phone: string, }
fn task_controls() -> TaskControls {
    TaskControls { title: "text", mail: "email", phone: "tel", link: "url", query: "search", notes: "multiline" }
}
record TaskHints { done: string, title: string, }
fn task_hints() -> TaskHints {
    TaskHints { title: "Use \"quotes\" & <text>", done: "Mark when finished" }
}
"#;
    let controls = r#",
    controls: [
      { name: "notes", mode: "multiline" },
      { name: "title", mode: "text" },
      { name: "query", mode: "search" },
      { name: "mail", mode: "email" },
      { name: "link", mode: "url" },
      { name: "phone", mode: "tel" },
    ]"#;
    let hints = r#",
    hints: [
      { name: "done", text: "Mark when finished" },
      { name: "title", text: "Use \"quotes\" & <text>" },
    ]"#;
    let source = format!("{plain}{metadata}");
    let path = write_temp("controls-order", &source);
    let projected = generate(&path).unwrap();
    let original = generate(&write_temp("controls-plain", plain)).unwrap();
    assert_eq!(schema(&projected), schema(&generate(&path).unwrap()));
    assert_eq!(projected.counts, original.counts);
    assert_eq!(projected.api, original.api);
    assert_eq!(projected.files[1..], original.files[1..]);
    let body = schema_body(&projected, &source);
    assert!(body.contains(controls) && body.contains(hints), "{body}");
    assert_eq!(
        body.replacen(controls, "", 1).replacen(hints, "", 1),
        schema_body(&original, plain)
    );
}

#[test]
fn rule_messages_preserve_checked_rules_api_and_constructor_identity() {
    let plain = format!(
        r#"{ENTITY}
record TaskHints {{ title: string, }}
fn task_hints() -> TaskHints {{ TaskHints {{ title: "Short title" }} }}
"#
    );
    let metadata = r#"
@id("desk.errors")
record TaskErrors { done: string, title: string, }
@id("desk.messages")
fn task_errors() -> TaskErrors {
    TaskErrors { title: "Enter a \"title\" & <text>", done: "Check this field" }
}
"#;
    let messages = r#",
    ruleMessages: [
      { name: "done", text: "Check this field" },
      { name: "title", text: "Enter a \"title\" & <text>" },
    ]"#;
    let source = format!("{plain}{metadata}");
    let path = write_temp("rule-messages", &source);
    let original = generate(&write_temp("rule-messages-plain", &plain)).unwrap();
    let projected = generate(&path).unwrap();
    assert_eq!(projected.counts.rules, 1);
    assert_eq!(projected.counts, original.counts);
    assert_eq!(projected.api, original.api);
    assert_eq!(projected.files[1..], original.files[1..]);
    let body = schema_body(&projected, &source);
    assert_eq!(body.matches(messages).count(), 1, "{body}");
    assert_eq!(
        body.replacen(messages, "", 1),
        schema_body(&original, &plain)
    );

    let (program, canonical) = crate::parse_canonical(&source, &path).unwrap();
    let formatted = write_temp("rule-messages-formatted", &canonical);
    let (reparsed, again) = crate::parse_canonical(&canonical, &formatted).unwrap();
    assert_eq!(again, canonical);
    let revision = crate::graph::revision(&program);
    assert_eq!(revision, crate::graph::revision(&reparsed));
    let graph: serde_json::Value = serde_json::from_str(&graph_json(&formatted).unwrap()).unwrap();
    assert_eq!(graph["revision"], revision);
    let nodes = graph["nodes"].as_array().unwrap();
    let node = |name: &str| nodes.iter().find(|node| node["name"] == name).unwrap();
    assert_eq!(node("TaskErrors")["id"], "desk.errors");
    let builder = node("task_errors");
    assert_eq!(builder["id"], "desk.messages");
    assert_eq!(builder["body"]["tail"]["kind"], "construct_record");
    assert_eq!(builder["body"]["tail"]["record"], "desk.errors");
}

#[test]
fn controls_preserve_scalar_computations_and_unpaired_records() {
    for (record, name) in [
        ("TaskControls", "controls"),
        ("TaskHints", "hints"),
        ("TaskErrors", "errors"),
    ] {
        let source = format!(
            "{ENTITY}record {record} {{ label: string, }}
fn task_{name}(title: string) -> string {{ title }}"
        );
        let projected = generate(&write_temp(&format!("controls-scalar-{name}"), &source)).unwrap();
        assert_eq!(projected.counts.entities, 2);
        assert!(projected.api.contains(&format!("task_{name} label:string")));
        assert!(schema(&projected).contains(&format!("name: \"{name}\", type: \"string\"")));
        let key = if name == "errors" {
            "ruleMessages"
        } else {
            name
        };
        assert!(!schema(&projected).contains(&format!("{key}: [")));
    }
}

#[test]
fn controls_reject_ambiguous_or_dynamic_metadata() {
    for (record, name) in [
        ("TaskControls", "controls"),
        ("TaskHints", "hints"),
        ("TaskErrors", "errors"),
    ] {
        let pair = format!(
            "record {record} {{ title: string, }}
fn task_{name}() -> {record} {{ {record} {{ title: \"text\" }} }}"
        );
        let check = |case: &str, body: String, code: &str| {
            let path = write_temp(
                &format!("controls-{name}-{case}"),
                &format!("{ENTITY}{body}"),
            );
            let errors = generate(&path).unwrap_err();
            assert_eq!(errors[0].code, code, "{name}-{case}: {errors:?}");
        };
        for (case, body) in [
            ("unknown", pair.replace("title", "missing")),
            (
                "empty",
                pair.replace("title: string,", "")
                    .replace("title: \"text\"", ""),
            ),
            (
                "typed",
                pair.replace("title: string", "title: bool")
                    .replace("\"text\"", "true"),
            ),
            ("param", pair.replace("()", "(done: bool)")),
            (
                "contract",
                pair.replace(
                    &format!("-> {record} {{"),
                    &format!("-> {record} requires true {{"),
                ),
            ),
            (
                "dynamic",
                pair.replace("\"text\"", r#"string_concat("te", "xt")"#),
            ),
            (
                "account",
                format!("{pair}fn task_account(title: string, done: bool) -> bool {{ done }}"),
            ),
            (
                "policy",
                format!("{pair}fn task_{name}_can_write() -> bool {{ true }}"),
            ),
            (
                "link",
                format!("{pair}record Link {{ task_{name}_id: i64, }}"),
            ),
        ] {
            check(case, body, "SPX-WA102");
        }
        check(
            "indirect",
            pair.replace(
                &format!("{record} {{ title: \"text\""),
                &format!("let v = \"text\"; {record} {{ title: v"),
            ),
            "SPX-WA103",
        );
        if name == "controls" {
            check("bool", pair.replace("title", "done"), "SPX-WA102");
            for (case, mode) in [
                ("password", "password"),
                ("number", "number"),
                ("uppercase", "Text"),
                ("padded", " text "),
            ] {
                check(case, pair.replace("text", mode), "SPX-WA102");
            }
        } else {
            check("blank", pair.replace("text", "   "), "SPX-WA102");
        }
    }
}
