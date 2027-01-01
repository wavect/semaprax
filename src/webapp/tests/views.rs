use super::*;

const ENTITY: &str = r#"module desk;
record Task { name: string, amount: i64, open: bool, }
fn task_valid(amount: i64) -> bool requires amount >= 0 { true }
fn task_next(amount: i64) -> i64 { amount + 1 }
"#;

const VIEW: &str = r#"
record TaskView { title: string, subtitle: string, badge: string, highlight: bool, }
fn label(amount: i64) -> string { string_from_i64(amount + 1) }
fn task_view(name: string, amount: i64, open: bool) -> TaskView {
    TaskView {
        badge: if open { "active" } else { "closed" },
        subtitle: label(amount),
        title: name,
        highlight: open && amount > 9007199254740991,
    }
}
"#;

#[test]
fn typed_view_evaluates_once_in_authored_order_and_stays_out_of_storage() {
    let source = format!("{ENTITY}{VIEW}");
    let path = write_temp("view-order", &source);
    let projected = generate(&path).unwrap();
    let plain = generate(&write_temp("view-plain", ENTITY)).unwrap();
    let js = schema(&projected);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(projected.counts, plain.counts);
    assert_eq!(projected.api, plain.api);
    assert_eq!(projected.files[1..], plain.files[1..]);
    assert!(!js.contains("TaskView") && !js.contains("task_view"));
    let helper = "function f_label(p_amount) { return rt.fromI64(rt.add(p_amount, 1n)); }\n";
    assert_eq!(js.matches(helper).count(), 1);
    assert_eq!(js.matches("f_label(r.amount)").count(), 1);
    let view = concat!(
        ",\n    view: (r) => { const view_badge = (r.open ? \"active\" : \"closed\"); ",
        "const view_subtitle = f_label(r.amount); const view_title = r.name; ",
        "const view_highlight = (r.open && (r.amount > 9007199254740991n)); ",
        "return { badge: view_badge, subtitle: view_subtitle, title: view_title, highlight: view_highlight }; }"
    );
    assert!(js.contains(view), "{js}");
    // Except for the new helper and callback, even the generated field,
    // rule, computed, and policy descriptors are identical.
    assert_eq!(
        schema_body(&projected, &source)
            .replacen(helper, "", 1)
            .replacen(view, "", 1),
        schema_body(&plain, ENTITY)
    );
}

#[test]
fn view_is_opt_in_even_for_a_record_and_computed_field_with_those_names() {
    let source = format!(
        "{ENTITY}record TaskView {{ title: string, }}
fn task_view(name: string) -> string {{ name }}"
    );
    let plain = generate(&write_temp("view-scalar", &source)).unwrap();
    assert_eq!(plain.counts.entities, 2);
    assert_eq!(plain.counts.computed, 2);
    assert!(plain.api.contains("task_view title:string"));
    assert!(schema(&plain).contains("name: \"view\", type: \"string\""));
    assert!(!schema(&plain).contains("view: (r)"));
    let typed = generate(&write_temp(
        "view-title",
        &source.replace(
            "-> string { name }",
            "-> TaskView { TaskView { title: name } }",
        ),
    ))
    .unwrap();
    assert_eq!(typed.counts.entities, 1);
    assert!(schema(&typed)
        .contains("view: (r) => { const view_title = r.name; return { title: view_title }; }"));
}

#[test]
fn view_refuses_ambiguous_relationships_and_unsupported_shapes() {
    let simple = r#"record TaskView { title: string, }
fn task_view(name: string) -> TaskView { TaskView { title: name } }"#;
    let cases = [
        (
            "reference",
            format!("{simple}\nrecord Link {{ task_view_id: i64, }}"),
        ),
        (
            "policy",
            format!("{simple}\nfn task_view_can_read() -> bool {{ true }}"),
        ),
        (
            "alias",
            format!("{simple}\nfn taskview_key(title: string) -> string {{ title }}"),
        ),
        (
            "invariant",
            simple.replace("}\nfn", "} requires string_len(title) > 0\nfn"),
        ),
        (
            "contract",
            simple.replace(
                "-> TaskView {",
                "-> TaskView requires string_len(name) > 0 {",
            ),
        ),
        ("shape", simple.replace("title:", "badge:")),
        (
            "extra",
            simple
                .replace("title: string,", "title: string, html: bool,")
                .replace("title: name", "title: name, html: false"),
        ),
        ("binding", simple.replace("name", "unknown")),
        (
            "type",
            simple
                .replace("name: string", "name: i64")
                .replace("title: name", "title: string_from_i64(name)"),
        ),
        (
            "highlight",
            simple
                .replace("title: string,", "title: string, highlight: string,")
                .replace("title: name", "title: name, highlight: \"no\""),
        ),
        (
            "constraint",
            format!("{simple}\nfn task_constraint(other_task_view_id: i64) -> bool {{ true }}"),
        ),
        (
            "rollup",
            format!("{simple}\nfn task_total(count_task_view: i64) -> i64 {{ count_task_view }}"),
        ),
        ("wrong-record", simple.replace("TaskView", "Card")),
        (
            "effect",
            simple.replace(
                "-> TaskView {",
                "-> TaskView uses { process.stdout.write } { println(\"view\");",
            ),
        ),
        (
            "indirect",
            simple.replace(
                "TaskView { title: name }",
                "let text = name; TaskView { title: text }",
            ),
        ),
        (
            "rhs",
            simple.replace(
                "title: name",
                "title: { let mut n = 0; n = n + 1; string_concat(name, string_from_i64(n)) }",
            ),
        ),
    ];
    for (name, body) in cases {
        let entity = if name == "effect" {
            ENTITY.replace(
                "module desk;",
                "module desk; permit { process.stdout.write }",
            )
        } else {
            ENTITY.to_owned()
        };
        let source = format!("{entity}{body}");
        let errors = generate(&write_temp(&format!("view-{name}"), &source)).unwrap_err();
        let code = if matches!(name, "indirect" | "rhs") {
            "SPX-WA103"
        } else {
            "SPX-WA102"
        };
        assert_eq!(errors[0].code, code, "{name}: {errors:?}");
        assert!(errors[0].help.is_some(), "{name}");
    }
}
