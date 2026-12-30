use super::*;

const TASKS: &str = r#"module desk;
variant Stage { Open, Done, }
record Task { title: string, points: i64, stage: Stage, review: Stage, }
fn task_valid(points: i64) -> bool requires points >= 0 { true }
fn task_action_count(points: i64) -> i64 requires points >= 0 { points }
"#;

#[test]
fn actions_bind_row_fields_check_preconditions_and_keep_scalar_contracts() {
    let source = format!(
        "{TASKS}{}",
        r#"
fn next_points(points: i64) -> i64 { points + 1 }
fn task_action_complete(title: string, points: i64, stage: Stage, review: Stage) -> Task
    requires stage == Stage::Open {}
    requires review == stage
{
    Task { review: Stage::Done {}, points: next_points(points), title: title, stage: Stage::Done {}, }
}
"#
    );
    // A row owning text and enum fields cannot yet be constructed with
    // an executable record invariant. The Web projection must respect
    // that refusal even though it also enforces invariants at write time.
    let restricted = source.replace(
        "fn task_valid(points: i64) -> bool requires points >= 0 { true }",
        "    requires points >= 0",
    );
    let errors = generate(&write_temp("action-restricted", &restricted)).unwrap_err();
    assert_eq!(errors[0].code, "SPX-T309", "{errors:?}");
    let path = write_temp("action-complete", &source);
    let projected = generate(&path).unwrap();
    let js = schema(&projected);
    let plain = generate(&write_temp("action-scalar", TASKS)).unwrap();
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert_eq!(plain.counts, projected.counts);
    assert_eq!(plain.counts.computed, 1);
    assert_eq!(plain.counts.rules, 1);
    assert!(!schema(&plain).contains("actions:"));
    assert!(!plain.api.contains("/actions/"));
    assert!(projected
        .api
        .contains("action POST /api/task/<id>/actions/complete {}"));
    let helper = "function f_next_points(p_points) { return rt.add(p_points, 1n); }\n";
    assert_eq!(js.matches(helper).count(), 1);
    assert_eq!(js.matches("f_next_points(r.points)").count(), 1);
    let actions = concat!(
        ",\n    actions: [\n      { name: \"complete\", apply: (r) => { ",
        "rt.precondition((r.stage === \"Open\")); rt.precondition((r.review === r.stage)); ",
        "const action_0 = \"Done\"; const action_1 = f_next_points(r.points); ",
        "const action_2 = r.title; const action_3 = \"Done\"; ",
        "return { __proto__: null, [\"review\"]: action_0, [\"points\"]: action_1, ",
        "[\"title\"]: action_2, [\"stage\"]: action_3 }; } },\n    ]"
    );
    assert!(js.contains(actions), "{js}");
    assert_eq!(
        schema_body(&projected, &source)
            .replacen(helper, "", 1)
            .replacen(actions, "", 1),
        schema_body(&plain, TASKS)
    );
}

#[test]
fn actions_keep_prototype_names_as_own_keys_and_can_end_in_view() {
    let source = r#"module desk;
record Proto { __proto__: string, constructor: string, prototype: string, }
fn proto_action_reset_view(constructor: string, prototype: string) -> Proto {
    Proto { __proto__: "text", constructor: constructor, prototype: prototype }
}
"#;
    let projected = generate(&write_temp("action-proto", source)).unwrap();
    assert_eq!(projected.counts.entities, 1);
    let js = schema(&projected);
    assert!(js.contains("name: \"reset_view\", apply: (r)"));
    assert!(js.contains("return { __proto__: null, [\"__proto__\"]: action_0, [\"constructor\"]: action_1, [\"prototype\"]: action_2 };"));
    assert!(!js.contains("view: (r)"));
}

#[test]
fn actions_refuse_account_mutations_shadowing_and_unsupported_shapes() {
    let action = "fn job_action_finish(name: string) -> Job { Job { name: name } }";
    let cases = [
        ("account", format!("{action}\nfn job_account(name: string) -> bool {{ true }}")),
        ("shadow", format!("record JobAction {{ flag: bool, }}\n{action}")),
        ("uppercase", action.replace("finish", "Finish")),
        ("empty", action.replace("finish", "")),
        ("separator", action.replace("finish", "mark__done")),
        ("input", action.replace("name: string", "my_name: string").replace("name: name", "name: my_name")),
        ("id", action.replace("name: string", "id: i64").replace("name: name", "name: string_from_i64(id)")),
        ("password", action.replace("name: string", "password: string").replace("name: name", "name: password")),
        ("wrong-record", "record Note { name: string, } fn job_action_finish(name: string) -> Note { Note { name: name } }".to_owned()),
        ("effect", action.replace("-> Job {", "-> Job uses { process.stdout.write } { println(\"write\");")),
        ("indirect", action.replace("Job { name: name }", "let text = name; Job { name: text }")),
        ("unsupported", action.replace("name: name", "name: { let mut n = 0; n = n + 1; string_concat(name, string_from_i64(n)) }")),
    ];
    for (name, body) in cases {
        let permit = if name == "effect" {
            "permit { process.stdout.write }"
        } else {
            ""
        };
        let source = format!("module desk; {permit} record Job {{ name: string, }}\n{body}");
        let errors = generate(&write_temp(&format!("action-{name}"), &source)).unwrap_err();
        let code = if matches!(name, "indirect" | "unsupported") {
            "SPX-WA103"
        } else {
            "SPX-WA102"
        };
        assert_eq!(errors[0].code, code, "{name}: {errors:?}");
        assert!(errors[0].help.is_some(), "{name}");
    }
    let source = r#"module desk;
record WorkItem { value: i64, }
fn workitem_action_close(value: i64) -> i64 { value }
fn work_item_action_close(value: i64) -> WorkItem { WorkItem { value: value } }
"#;
    let errors = generate(&write_temp("action-shadow-alias", source)).unwrap_err();
    assert_eq!(errors[0].code, "SPX-WA102", "{errors:?}");
}

#[test]
fn action_inputs_follow_parameter_order_and_never_replace_stored_bindings() {
    let source = r#"module desk;
variant Stage { Open, Done, }
record Job { input_amount: i64, stage: Stage, title: string, rate: f64, mark: char, active: bool, }
fn job_action_edit(input_stage: Stage, input_amount: i64, input_delta: i64,
                   input_title: string, input_rate: f64, input_mark: char, input_active: bool) -> Job
    requires input_delta > 0
{
    Job { input_amount: input_amount + input_delta, stage: input_stage, title: input_title,
          rate: input_rate, mark: input_mark, active: input_active, }
}
record JobChanges { input_amount: i64, }
fn job_action_repeat(input_amount: i64) -> JobChanges {
    JobChanges { input_amount: input_amount }
}
"#;
    let path = write_temp("action-inputs", source);
    let projected = generate(&path).unwrap();
    let js = schema(&projected);
    assert_eq!(js, schema(&generate(&path).unwrap()));
    assert!(
        js.contains(concat!(
        "{ name: \"edit\", inputs: [{ name: \"input_stage\", type: \"enum\", enum: \"Stage\" }, ",
        "{ name: \"input_delta\", type: \"int\" }, { name: \"input_title\", type: \"string\" }, ",
        "{ name: \"input_rate\", type: \"float\" }, { name: \"input_mark\", type: \"char\" }, ",
        "{ name: \"input_active\", type: \"bool\" }], apply: (r, inputs) => { ",
        "rt.precondition((inputs.input_delta > 0n)); ",
        "const action_0 = rt.add(r.input_amount, inputs.input_delta); ",
        "const action_1 = inputs.input_stage; const action_2 = inputs.input_title; ",
        "const action_3 = inputs.input_rate; const action_4 = inputs.input_mark; ",
        "const action_5 = inputs.input_active;"
    )),
        "{js}"
    );
    assert!(projected.api.contains(concat!(
        "action POST /api/job/<id>/actions/edit {input_stage:Stage, input_delta:int, ",
        "input_title:string, input_rate:float, input_mark:char, input_active:bool}"
    )));
    assert!(js.contains("{ name: \"repeat\", apply: (r) => { const action_0 = r.input_amount;"));
    assert!(!js.contains("inputs.input_amount"));
    assert!(projected
        .api
        .contains("action POST /api/job/<id>/actions/repeat {}"));
}

#[test]
fn action_inputs_refuse_mistyped_fields_noncanonical_names_and_authority() {
    for parameter in [
        "input_amount: bool",
        "input_: i64",
        "input_bad__key: i64",
        "input_Amount: i64",
        "input_2nd: i64",
        "input_id: i64",
        "input_team_id: i64",
        "input_actor: i64",
        "input_password: string",
        "input_me: i64",
        "input_my_role: bool",
        "input_text: borrow str",
        "input_size: usize",
    ] {
        let source = format!(
            "module desk; record Job {{ input_amount: i64, }}\n\
             fn job_action_reset({parameter}) -> Job {{ Job {{ input_amount: 0 }} }}"
        );
        let errors = generate(&write_temp("action-input-invalid", &source)).unwrap_err();
        assert_eq!(errors[0].code, "SPX-WA102", "{parameter}: {errors:?}");
        assert!(errors[0].help.as_deref().unwrap().contains("input_"));
    }
}

#[test]
fn action_postconditions_check_constructed_fields_after_initializers() {
    let source = r#"module desk;
record Job { __proto__: i64, amount: i64, }
record JobChanges { __proto__: i64, }
fn positive(value: i64) -> bool { value >= 0 }
fn job_action_full(amount: i64) -> Job
    ensures true
    ensures positive(result.amount) && result.__proto__ == amount
{
    Job { __proto__: amount, amount: amount }
}
fn job_action_partial(amount: i64, input_delta: i64) -> JobChanges
    ensures result.__proto__ == amount + input_delta
{
    JobChanges { __proto__: amount + input_delta }
}
"#;
    let projected = generate(&write_temp("action-postconditions", source)).unwrap();
    let js = schema(&projected);
    assert!(js.contains("rt.postcondition(true);"), "{js}");
    assert!(js.contains("f_positive(action_1)"), "{js}");
    assert!(js.contains("action_0"), "{js}");
    assert!(js.contains("inputs.input_delta"), "{js}");
    assert!(js.contains("[\"__proto__\"]: action_0"), "{js}");
    let initializer = js.find("const action_0 =").unwrap();
    let check = js[initializer..].find("rt.postcondition(").unwrap() + initializer;
    let returned = js[check..].find("return { __proto__: null").unwrap() + check;
    assert!(initializer < check && check < returned);
}

#[test]
fn action_postconditions_refuse_unsupported_expression() {
    let source = r#"module desk;
record Job { amount: i64, }
fn job_action_reset(amount: i64) -> Job
    ensures { let mut n = 0; n = n + 1; n > 0 }
{ Job { amount: amount } }
"#;
    let errors = generate(&write_temp("action-postcondition-assignment", source)).unwrap_err();
    assert_eq!(errors[0].code, "SPX-U106", "{errors:?}");

    let source = r#"module desk;
record Job { amount: i64, }
fn positive(value: Job) -> bool { value.amount > 0 }
fn job_action_reset(amount: i64) -> Job
    ensures positive(result)
{ Job { amount: amount } }
"#;
    let errors = generate(&write_temp("action-postcondition-record", source)).unwrap_err();
    assert_eq!(errors[0].code, "SPX-WA103", "{errors:?}");
}
