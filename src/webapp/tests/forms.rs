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
    let path = write_temp("form-order", &format!("{ENTITY}{FORM}"));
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
    // Compare the entire schema after the source digest header.
    assert_eq!(
        js.replace(form, "").lines().skip(2).collect::<Vec<_>>(),
        schema(&plain).lines().skip(2).collect::<Vec<_>>()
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
