use super::*;

const TASKS: &str = r#"module desk;
variant Stage { Open, InProgress, Done, }
record Task { points: i64, active: bool, stage: Stage, }
    requires points >= 0
"#;
const CARD: &str = r#"
record TaskView { title: string, }
fn task_view(points: i64) -> TaskView { TaskView { title: string_from_i64(points) } }
fn task_action_reset_summary(points: i64, active: bool, stage: Stage) -> Task {
    Task { points: points, active: active, stage: stage }
}
"#;
const DASHBOARD: &str = r#"
record TaskSummary { title: string, value: i64, detail: string, highlight: bool, }
fn task_summary(count_rows: i64, count_stage_in_progress: i64, sum_points: i64, count_active: i64) -> TaskSummary {
    TaskSummary {
        title: "Work in progress",
        value: count_stage_in_progress,
        detail: string_concat(string_from_i64(count_rows), string_concat(" tasks · ", string_concat(string_from_i64(sum_points), " points"))),
        highlight: count_active > 0,
    }
}
"#;

#[test]
fn dashboard_binds_only_aggregate_inputs_and_preserves_every_stored_descriptor() {
    let source = format!("{TASKS}{DASHBOARD}{CARD}");
    let path = write_temp("dashboard", &source);
    let p = generate(&path).unwrap();
    let js = schema(&p);
    let reversed = generate(&write_temp(
        "dashboard-last",
        &format!("{TASKS}{CARD}{DASHBOARD}"),
    ))
    .unwrap();
    let plain = generate(&write_temp("dashboard-plain", &format!("{TASKS}{CARD}"))).unwrap();
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(p.counts.entities, 1);
    assert_eq!(p.api, plain.api);
    assert_eq!(p.counts, plain.counts);
    assert_eq!(p.files[1..], plain.files[1..]);
    assert!(!schema(&plain).contains("dashboard:"));
    let dashboard = concat!(
        ",\n    dashboard: { inputs: [{ name: \"count_rows\", kind: \"count\" }, ",
        "{ name: \"count_stage_in_progress\", kind: \"case\", field: \"stage\", value: \"InProgress\" }, ",
        "{ name: \"sum_points\", kind: \"sum\", field: \"points\" }, ",
        "{ name: \"count_active\", kind: \"bool\", field: \"active\" }], ",
        "render: (r) => { const summary_title = \"Work in progress\"; ",
        "const summary_value = r.count_stage_in_progress; ",
        "const summary_detail = rt.concat(rt.fromI64(r.count_rows), rt.concat(\" tasks · \", ",
        "rt.concat(rt.fromI64(r.sum_points), \" points\"))); ",
        "const summary_highlight = (r.count_active > 0n); ",
        "return { title: summary_title, value: summary_value, detail: summary_detail, highlight: summary_highlight }; } }"
    );
    let body = |projection: &Projection| {
        schema(projection)
            .split_once("export const app")
            .unwrap()
            .1
            .to_owned()
    };
    assert!(js.contains(dashboard), "{js}");
    assert_eq!(body(&p), body(&reversed));
    assert_eq!(body(&p).replace(dashboard, ""), body(&plain));
}

const MINIMAL: &str = r#"record TaskSummary { title: string, value: i64, }
fn task_summary() -> TaskSummary { TaskSummary { title: "Total", value: 0 } }"#;

#[test]
fn dashboard_allows_constants_and_leaves_scalar_summary_unchanged() {
    let constant = generate(&write_temp("dashboard-zero", &format!("{TASKS}{MINIMAL}"))).unwrap();
    assert!(schema(&constant).contains("dashboard: { inputs: [], render: (r)"));
    let source = format!(
        "{TASKS}record TaskSummary {{ title: string, value: i64, }}
fn task_summary(points: i64) -> i64 {{ points }}"
    );
    let plain = generate(&write_temp("dashboard-scalar", &source)).unwrap();
    assert_eq!(plain.counts.computed, 1);
    assert_eq!(plain.counts.entities, 2);
    assert!(plain.api.contains("task_summary title:string value:int"));
    assert!(schema(&plain).contains("name: \"summary\", type: \"int\""));
    assert!(!schema(&plain).contains("dashboard:"));
}

#[test]
fn dashboard_rejects_ambiguous_or_unavailable_values() {
    for (case, field, param) in [
        ("reference", "team_id: i64,", "sum_team_id: i64"),
        ("row", "", "points: i64"),
        ("account", "", "me: i64"),
        ("ty", "", "count_rows: bool"),
        ("wrong-sum", "", "sum_active: i64"),
        ("wrong-count", "", "count_points: i64"),
        ("case", "", "count_stage_inprogress: i64"),
        ("case-bool", "stage_open: bool,", "count_stage_open: i64"),
        (
            "case-case",
            "stage_in: Step,",
            "count_stage_in_progress: i64",
        ),
        ("bool-rows", "rows: bool,", "count_rows: i64"),
        ("field", "sum_points: i64,", "sum_points: i64"),
        ("computed", "", "sum_double: i64"),
        ("computed-shadow", "", "count_active: i64"),
    ] {
        let entity = TASKS
            .replace(
                "record Task",
                "variant Step { Progress, Done, }\nrecord Task",
            )
            .replace("stage: Stage,", &format!("stage: Stage, {field}"));
        let summary = MINIMAL.replace("task_summary()", &format!("task_summary({param})"));
        let source = format!(
            "{entity}record Team {{ name: string, }}\n{summary}
fn task_double(points: i64) -> i64 {{ points * 2 }}
fn task_count_active(active: bool) -> i64 {{ if active {{ 1 }} else {{ 0 }} }}"
        );
        let errors =
            generate(&write_temp(&format!("dashboard-input-{case}"), &source)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{case}: {errors:?}");
        assert!(
            errors[0].message.contains("aggregate"),
            "{case}: {errors:?}"
        );
    }
}

#[test]
fn dashboard_rejects_presentation_leaks_and_nonliteral_bodies() {
    for (case, body) in [
        ("policy", format!("{MINIMAL}\nfn task_summary_can_read() -> bool {{ true }}")),
        ("alias", format!("{MINIMAL}\nfn tasksummary_key(value: i64) -> i64 {{ value }}")),
        ("reference", format!("{MINIMAL}\nrecord Link {{ task_summary_id: i64, }}")),
        ("account", format!("{MINIMAL}\nfn task_account(email: string) -> bool {{ true }}")),
        ("invariant", MINIMAL.replace("}\nfn", "} requires value >= 0\nfn")),
        ("contract", MINIMAL.replace("-> TaskSummary {", "-> TaskSummary requires true {")),
        ("missing", MINIMAL.replace("value:", "total:")),
        ("wrong-type", MINIMAL.replace("value: i64", "value: bool").replace("value: 0", "value: true")),
        ("indirect", MINIMAL.replace("{ TaskSummary {", "{ let n = 0; TaskSummary {").replace("value: 0", "value: n")),
        ("effect", MINIMAL.replace("-> TaskSummary {", "-> TaskSummary uses { process.stdout.write } { println(\"dashboard\");")),
        ("hidden", format!("{CARD}{MINIMAL}\nfn task_summary_view() -> TaskView {{ TaskView {{ title: \"hidden\" }} }}")),
    ] {
        let entity = if case == "account" {
            TASKS.replace("points: i64,", "email: string, points: i64,")
        } else if case == "effect" {
            TASKS.replace("module desk;", "module desk; permit { process.stdout.write }")
        } else {
            TASKS.to_owned()
        };
        let errors = generate(&write_temp(&format!("dashboard-shape-{case}"), &format!("{entity}{body}"))).unwrap_err();
        let code = if case == "indirect" { "SPX-WA103" } else { "SPX-WA102" };
        assert_eq!(errors[0].code, code, "{case}: {errors:?}");
    }
}
