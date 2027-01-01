use super::*;

const ENTITY: &str = r#"module desk;
record Task { title: string, points: i64, open: bool, }
fn task_valid(points: i64) -> bool requires points >= 0 { true }
"#;
const DEFAULTS: &str = r#"
record TaskDefaults { points: i64, }
fn task_defaults() -> TaskDefaults { TaskDefaults { points: 3 } }
"#;

#[test]
fn editable_defaults_are_only_create_form_metadata() {
    let source = format!("{ENTITY}{DEFAULTS}");
    let path = write_temp("defaults", &source);
    let p = generate(&path).unwrap();
    let plain = generate(&write_temp("defaults-free", ENTITY)).unwrap();
    let js = schema(&p);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(p.counts, plain.counts);
    assert_eq!(p.api, plain.api);
    assert_eq!(p.files[1..], plain.files[1..]);
    assert!(!js.contains("TaskDefaults") && !js.contains("task_defaults"));
    let defaults = ",\n    defaults: [\n      { name: \"points\", value: 3n },\n    ]";
    assert_eq!(js.matches(defaults).count(), 1);
    assert_eq!(
        schema_body(&p, &source).replacen(defaults, "", 1),
        schema_body(&plain, ENTITY)
    );
    let scalar = generate(&write_temp(
        "scalar-defaults",
        &format!(
            "{ENTITY}record TaskDefaults {{ points: i64, }}
fn task_defaults(points: i64) -> i64 {{ points }}"
        ),
    ))
    .unwrap();
    assert_eq!(scalar.counts.entities, 2);
    assert_eq!(scalar.counts.computed, 1);
    assert!(!schema(&scalar).contains("defaults: ["));
}

#[test]
fn defaults_preserve_exact_signed_literals_and_data_keys() {
    let source = r#"module desk;
record Task { __proto__: string, points: i64, open: bool, }
record TaskDefaults { __proto__: string, points: i64, open: bool, }
fn task_defaults() -> TaskDefaults {
    TaskDefaults { points: 9007199254740993, open: false, __proto__: "<img src=x> & \"data\"" }
}
"#;
    for value in [
        "9007199254740993",
        "9223372036854775807",
        "-9223372036854775808",
        "-7",
        "0",
    ] {
        let p = generate(&write_temp(
            &format!("defaults-{value}"),
            &source.replace("9007199254740993", value),
        ))
        .unwrap();
        let js = schema(&p);
        assert!(js.contains(&format!("{{ name: \"points\", value: {value}n }}")));
        assert!(js.contains(r#"{ name: "open", value: false }"#));
        assert!(js.contains(r#"{ name: "__proto__", value: "<img src=x> & \"data\"" }"#));
    }
}

#[test]
fn defaults_refuse_unsupported_literals_roles_and_dependencies() {
    for (name, body) in [
        (
            "type",
            DEFAULTS
                .replace("points: i64", "points: bool")
                .replace("points: 3", "points: true"),
        ),
        ("unknown", DEFAULTS.replace("points", "missing")),
        (
            "empty",
            DEFAULTS
                .replace("points: i64,", "")
                .replace("points: 3", ""),
        ),
        (
            "arg",
            DEFAULTS.replace("task_defaults()", "task_defaults(points: i64)"),
        ),
        ("expr", DEFAULTS.replace("points: 3", "points: 1 + 2")),
        ("neg", DEFAULTS.replace("points: 3", "points: -(1 + 2)")),
        (
            "newline",
            DEFAULTS
                .replace("points: i64", "title: string")
                .replace("points: 3", r#"title: "a\nb""#),
        ),
        (
            "contract",
            DEFAULTS.replace("-> TaskDefaults {", "-> TaskDefaults requires true {"),
        ),
        (
            "invariant",
            DEFAULTS.replace("i64, }", "i64, } requires points >= 0"),
        ),
        (
            "account",
            format!("{DEFAULTS}fn task_account(title: string) -> bool {{ true }}"),
        ),
        (
            "policy",
            format!("{DEFAULTS}fn task_defaults_can_write() -> bool {{ true }}"),
        ),
        (
            "alias",
            format!("{DEFAULTS}fn taskdefaults_key(points: i64) -> i64 {{ points }}"),
        ),
        (
            "link",
            format!("{DEFAULTS}record Link {{ task_defaults_id: i64, }}"),
        ),
        (
            "constraint",
            format!("{DEFAULTS}fn task_constraint(other_task_defaults_id: i64) -> bool {{ true }}"),
        ),
        (
            "indirect",
            DEFAULTS.replace(
                "TaskDefaults { points: 3",
                "let p = 3; TaskDefaults { points: p",
            ),
        ),
    ] {
        let errors = generate(&write_temp(
            &format!("defaults-{name}"),
            &format!("{ENTITY}{body}"),
        ))
        .unwrap_err();
        let code = if name == "indirect" {
            "SPX-WA103"
        } else {
            "SPX-WA102"
        };
        assert_eq!(errors[0].code, code, "{name}: {errors:?}");
        assert!(errors[0].help.is_some());
    }
}

#[test]
fn defaults_cannot_select_references_workflow_states_or_floats() {
    for (name, field, value) in [
        ("reference", "team_id: i64", "team_id: 1"),
        ("workflow", "stage: Stage", "stage: Stage::Done {}"),
        ("float", "cost: f64", "cost: 1.5"),
    ] {
        let source = format!(
            "module desk;
variant Stage {{ Open, Done, }}
record Team {{ name: string, }}
record Task {{ stage: Stage, team_id: i64, cost: f64, }}
fn task_stage_step(from: Stage, to: Stage) -> bool {{ from == Stage::Open {{}} }}
record TaskDefaults {{ {field}, }}
fn task_defaults() -> TaskDefaults {{ TaskDefaults {{ {value} }} }}"
        );
        let errors = generate(&write_temp(&format!("defaults-{name}"), &source)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{name}: {errors:?}");
        assert!(errors[0].message.contains("defaults"), "{errors:?}");
    }
}

#[test]
fn locked_defaults_emit_lock_and_keep_restrictions() {
    let locked = DEFAULTS.replace("TaskDefaults", "TaskLockedDefaults");
    let source = format!("{ENTITY}{locked}");
    let generated = generate(&write_temp("locked-defaults", &source)).unwrap();
    let js = schema(&generated);
    assert!(js.contains(r#"{ name: "points", value: 3n, locked: true }"#));
    assert!(!js.contains("TaskLockedDefaults"));
    for (name, invalid) in [
        (
            "parameter",
            locked.replace("task_defaults()", "task_defaults(points: i64)"),
        ),
        ("expression", locked.replace("points: 3", "points: 1 + 2")),
        ("unknown", locked.replace("points", "missing")),
        (
            "contract",
            locked.replace(
                "-> TaskLockedDefaults {",
                "-> TaskLockedDefaults requires true {",
            ),
        ),
    ] {
        let errors = generate(&write_temp(
            &format!("locked-defaults-{name}"),
            &format!("{ENTITY}{invalid}"),
        ))
        .unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{name}: {errors:?}");
    }
}
