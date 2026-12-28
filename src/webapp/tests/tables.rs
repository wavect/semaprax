use super::*;

const ENTITY: &str = r#"module desk;
record Team { name: string, }
record Task { title: string, team_id: i64, open: bool, points: i64, }
"#;

const TABLE: &str = r#"
record TaskTable { doubled: string, team_id: string, title: string, }
fn task_table() -> TaskTable {
    TaskTable { title: "Work item", doubled: "Points <x2>", team_id: "Assigned team", }
}
"#;

const LATER: &str = r#"
fn task_doubled(points: i64) -> i64 { points * 2 }
fn task_valid(points: i64) -> bool requires points >= 0 { true }
"#;

const ACTION: &str = r#"
fn task_action_table(title: string, team_id: i64, open: bool, points: i64) -> Task {
    Task { title: title, team_id: team_id, open: open, points: points + 1 }
}
"#;

#[test]
fn table_order_and_subset_leave_storage_actions_and_clients_unchanged() {
    let source = format!("{ENTITY}{TABLE}{LATER}{ACTION}");
    let base = format!("{ENTITY}{LATER}{ACTION}");
    let path = write_temp("table-order", &source);
    let plain_path = write_temp("table-plain", &base);
    let projected = generate(&path).unwrap();
    let plain = generate(&plain_path).unwrap();
    let js = schema(&projected);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(projected.counts, plain.counts);
    assert_eq!(projected.files[1..], plain.files[1..]);
    assert_eq!(projected.api, plain.api);
    assert!(plain.api.contains("team_id->team"));
    assert!(plain.api.contains("/api/task/<id>/actions/table"));
    let table = r#",
    table: [
      { name: "doubled", label: "Points <x2>" },
      { name: "team_id", label: "Assigned team" },
      { name: "title", label: "Work item" },
    ]"#;
    assert_eq!(js.matches(table).count(), 1);
    // Verify both source bindings before comparing the remaining bytes.
    let digest = |text: &str| {
        format!(
            "sha256:{:x}",
            <Sha256 as sha2::Digest>::digest(text.as_bytes())
        )
    };
    let before = digest(&base);
    let after = digest(&source);
    for (module, expected) in [(js, &after), (schema(&plain), &before)] {
        assert!(module.contains(&format!("// Source: app.spx {expected}\n")));
        assert!(module.ends_with(&format!("export const sourceDigest = \"{expected}\";\n")));
    }
    assert_eq!(
        js.replace(table, "").replace(&after, &before),
        schema(&plain)
    );
    for render in [api_json, rust_client] {
        let with_table = render(&path).unwrap();
        let without = render(&plain_path).unwrap();
        assert_eq!(with_table.matches(&after).count(), 1);
        assert_eq!(without.matches(&before).count(), 1);
        assert_eq!(with_table.replace(&after, &before), without);
    }
}

#[test]
fn table_scalar_and_unpaired_record_keep_their_ordinary_meanings() {
    let source = format!(
        "{ENTITY}record TaskTable {{ label: string, }}
fn task_table(open: bool) -> bool {{ open }}"
    );
    let plain = generate(&write_temp("table-scalar", &source)).unwrap();
    assert_eq!(plain.counts.entities, 3);
    assert_eq!(plain.counts.computed, 1);
    assert!(plain.api.contains("task_table label:string"));
    assert!(schema(&plain).contains("name: \"table\", type: \"bool\""));
    assert!(!schema(&plain).contains("table: ["));
}

#[test]
fn table_refuses_invalid_labels_fields_owners_and_indirect_construction() {
    for (name, body) in [
        (
            "empty",
            "record TaskTable {} fn task_table() -> TaskTable { TaskTable {} }".to_owned(),
        ),
        ("unknown", TABLE.replace("doubled", "unknown")),
        ("implicit-id", TABLE.replace("doubled", "id")),
        ("reserved-id", TABLE.replace("Work item", " iD ")),
        ("reserved-actions", TABLE.replace("Work item", " aCTions ")),
        ("blank", TABLE.replace("Work item", "   ")),
        ("duplicate", TABLE.replace("Assigned team", " Work   item ")),
        (
            "dynamic",
            TABLE.replace("\"Work item\"", "string_concat(\"Work\", \" item\")"),
        ),
        (
            "typed",
            TABLE
                .replace("title: string", "title: bool")
                .replace("\"Work item\"", "true"),
        ),
        (
            "param",
            TABLE.replace("task_table()", "task_table(open: bool)"),
        ),
        (
            "reference",
            format!("{TABLE}record Link {{ task_table_id: i64, }}"),
        ),
        (
            "policy",
            format!("{TABLE}fn task_table_can_read() -> bool {{ true }}"),
        ),
        (
            "account",
            format!("{TABLE}fn task_account(title: string, open: bool) -> bool {{ open }}"),
        ),
    ] {
        let source = format!("{ENTITY}{body}{LATER}");
        let errors = generate(&write_temp(&format!("table-{name}"), &source)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{name}: {errors:?}");
        assert!(errors[0].help.is_some(), "{name}");
    }
    let indirect = TABLE.replace(
        "TaskTable { title:",
        "let label = \"A\"; TaskTable { title:",
    );
    let source = format!("{ENTITY}{indirect}{LATER}");
    let errors = generate(&write_temp("table-indirect", &source)).unwrap_err();
    assert_eq!(errors[0].code, "SPX-WA103", "{errors:?}");
}
