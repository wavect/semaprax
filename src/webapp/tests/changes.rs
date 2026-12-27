use super::*;

const ENTITY: &str = r#"module desk;
record Task { title: string, points: i64, open: bool, }
fn task_valid(points: i64) -> bool requires points >= 0 { true }
"#;
const CHANGE: &str = r#"
record TaskChanges { points: i64, }
fn task_action_add(points: i64) -> TaskChanges {
    TaskChanges { points: points + 1 }
}
"#;

#[test]
fn shared_changes_run_once_in_literal_order_then_keep_current_fields() {
    let source = r#"module desk;
record Team { name: string, }
record Task { __proto__: string, points: i64, title: string, team_id: i64, }
record TaskChanges { points: i64, team_id: i64, }
fn next_points(points: i64) -> i64 { points + 1 }
fn task_action_update(points: i64, team_id: i64) -> TaskChanges
    requires points >= 0
{
    TaskChanges { team_id: team_id + 1, points: next_points(points) }
}
fn task_action_reset_view(team_id: i64) -> TaskChanges {
    TaskChanges { points: 0, team_id: team_id }
}
"#;
    let path = write_temp("shared-changes", source);
    let projected = generate(&path).unwrap();
    let js = schema(&projected);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(projected.counts.entities, 2);
    assert!(!projected.api.contains("task_changes"));
    assert!(!js.contains("TaskChanges") && !js.contains("task_changes"));
    assert!(projected.api.contains("team_id->team"));
    for verb in ["update", "reset_view"] {
        assert!(projected
            .api
            .contains(&format!("action POST /api/task/<id>/actions/{verb} {{}}")));
    }
    assert_eq!(js.matches("f_next_points(r.points)").count(), 1);
    let first = concat!(
        "name: \"update\", apply: (r) => { rt.precondition((r.points >= 0n)); ",
        "const action_0 = rt.add(r.team_id, 1n); const action_1 = f_next_points(r.points); ",
        "return { __proto__: null, [\"team_id\"]: action_0, [\"points\"]: action_1, ",
        "[\"__proto__\"]: r[\"__proto__\"], [\"title\"]: r[\"title\"] }; }"
    );
    assert!(js.contains(first), "{js}");
    assert_eq!(js.matches("[\"title\"]: r[\"title\"]").count(), 2);
}

#[test]
fn changes_require_a_named_action_and_preserve_the_storage_projection() {
    let plain = generate(&write_temp("unchanged", ENTITY)).unwrap();
    let partial = generate(&write_temp("partial", &format!("{ENTITY}{CHANGE}"))).unwrap();
    assert_eq!(plain.counts, partial.counts);
    assert_eq!(plain.counts.rules, 1);
    assert_eq!(plain.files[1..], partial.files[1..]);
    let action = concat!(
        ",\n    actions: [\n      { name: \"add\", apply: (r) => { ",
        "const action_0 = rt.add(r.points, 1n); return { __proto__: null, ",
        "[\"points\"]: action_0, [\"title\"]: r[\"title\"], [\"open\"]: r[\"open\"] }; } },\n    ]"
    );
    assert_eq!(schema(&partial).matches(action).count(), 1);
    assert_eq!(
        schema(&partial)
            .replace(action, "")
            .lines()
            .skip(2)
            .collect::<Vec<_>>(),
        schema(&plain).lines().skip(2).collect::<Vec<_>>()
    );
    let unrelated = format!(
        "{ENTITY}record TaskChanges {{ points: i64, }}
fn task_action_add(points: i64) -> i64 {{ points + 1 }}
fn task_changes_action_zero() -> TaskChanges {{ TaskChanges {{ points: 0 }} }}"
    );
    let ordinary = generate(&write_temp("ordinary-changes", &unrelated)).unwrap();
    assert_eq!(ordinary.counts.entities, 2);
    assert_eq!(ordinary.counts.computed, 1);
    assert!(ordinary.api.contains("task_changes points:int"));
    assert!(ordinary.api.contains("/api/task_changes/<id>/actions/zero"));
}

#[test]
fn changes_refuse_incompatible_fields_hidden_dependencies_and_ambiguous_routes() {
    for (name, change) in [
        ("type", CHANGE.replace("points: i64,", "points: bool,").replace("points + 1", "true")),
        ("field", CHANGE.replace("points", "missing")),
        ("empty", "record TaskChanges {} fn task_action_add() -> TaskChanges { TaskChanges {} }".to_owned()),
        ("invariant", CHANGE.replace("i64, }", "i64, } requires points >= 0")),
        ("owner", CHANGE.replace("TaskChanges", "OtherChanges")),
        ("computed", format!("{CHANGE}fn task_changes(points: i64) -> i64 {{ points }}")),
        ("account", format!("{CHANGE}fn task_account(title: string) -> bool {{ true }}")),
        ("link", format!("{CHANGE}record Link {{ task_changes_id: i64, }}")),
        ("policy", format!("{CHANGE}fn task_changes_can_read() -> bool {{ true }}")),
        ("verb", CHANGE.replace("task_action_add", "task_action_Add")),
        ("alias", format!("{CHANGE}fn taskchanges_key(points: i64) -> i64 {{ points }}")),
        ("route", format!("{CHANGE}record Taskchanges {{ total: i64, }}")),
        ("shadow", format!("{CHANGE}record TaskAction {{ total: i64, }}")),
        ("constraint", format!("{CHANGE}fn task_constraint(other_task_changes_points: i64) -> bool {{ true }}")),
        ("rollup", format!("{CHANGE}fn task_total(count_task_changes: i64) -> i64 {{ count_task_changes }}")),
        ("foreign", format!("{CHANGE}record Job {{ points: i64, }} fn job_action_set() -> TaskChanges {{ TaskChanges {{ points: 1 }} }}")),
        ("indirect", CHANGE.replace("TaskChanges { points: points", "let old_points = points; TaskChanges { points: old_points")),
    ] {
        let path = write_temp(&format!("change-{name}"), &format!("{ENTITY}{change}"));
        let errors = generate(&path).unwrap_err();
        let code = if name == "indirect" { "SPX-WA103" } else { "SPX-WA102" };
        assert_eq!(errors[0].code, code, "{name}: {errors:?}");
        assert!(errors[0].help.is_some(), "{name}");
    }
}

#[test]
fn changes_match_the_declared_variant_and_canonical_owner() {
    let source = r#"module desk;
variant Stage { Open, Done, }
variant Review { Open, Done, }
record WorkItem { stage: Stage, amount: i64, }
record WorkItemChanges { stage: Stage, }
fn work_item_action_close() -> WorkItemChanges { WorkItemChanges { stage: Stage::Done {} } }
"#;
    let valid = generate(&write_temp("change-variant", source)).unwrap();
    assert!(schema(&valid).contains("[\"amount\"]: r[\"amount\"]"));
    for (name, body) in [
        (
            "other-enum",
            source.replace("Changes { stage: Stage", "Changes { stage: Review"),
        ),
        (
            "short-prefix",
            source.replace("work_item_action", "workitem_action"),
        ),
    ] {
        let errors = generate(&write_temp(&format!("change-{name}"), &body)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{name}: {errors:?}");
    }
}
