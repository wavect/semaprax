//! Serial task calls move whole flat concrete generic byte records (#4226).
//!
//! `flagged` and `flag_score` are the control from the generic repair fixture:
//! two ordinary calls return 204 together, and so do two tasks feeding `add`.
use super::super::owned_record_outcomes::agrees;
use semaprax::{codegen, format, graph, hir, parse, verify};
use serde_json::Value;

// flag.tasks 204; duo.tasks 64; task.layouts 171; flag.same 1.
const VALUE: i64 = 204 + 64 * 1000 + 171 * 1_000_000 + 1_000_000_000;
const SOURCE: &str = r#"module test.task_generic;

@id("pair")
record Pair<T, U> {
    @id("pair.left")
    left: T,
    @id("pair.right")
    right: U,
}

@id("flag.make")
fn flagged() -> Pair<Bytes, bool> {
    Pair<Bytes, bool> { left: bytes_zeroed(2usize), right: true }
}

@id("flag.score")
fn flag_score(pair: own Pair<Bytes, bool>) -> i64 {
    match own pair {
        Pair { left: payload, right: present } => if present { (byte_len(bytes_as_slice(payload)) as i64) + 100 } else { (byte_len(bytes_as_slice(payload)) as i64) },
    }
}

@id("flag.fail")
fn flag_fail(pair: own Pair<Bytes, bool>) -> i64 {
    match own pair {
        Pair { left: payload, right: present } => if present { 1 / ((byte_len(bytes_as_slice(payload)) as i64) - 2) } else { 0 },
    }
}

@id("flag.over")
fn flag_over(pair: own Pair<Bytes, bool>) -> i64 {
    match own pair {
        Pair { left: payload, right: present } => if present { 9223372036854775807 + (byte_len(bytes_as_slice(payload)) as i64) } else { 0 },
    }
}

@id("duo.make")
fn duo() -> Pair<Bytes, Bytes> {
    Pair<Bytes, Bytes> { left: bytes_zeroed(2usize), right: bytes_zeroed(3usize) }
}

@id("duo.score")
fn duo_score(pair: own Pair<Bytes, Bytes>) -> i64 {
    match own pair {
        Pair { left: first, right: second } => (byte_len(bytes_as_slice(first)) as i64) + (byte_len(bytes_as_slice(second)) as i64) * 10,
    }
}

@id("tail.make")
fn tailed(left: i64) -> Pair<i64, Bytes> {
    Pair<i64, Bytes> { left: left, right: bytes_zeroed(3usize) }
}

@id("tail.score")
fn tail_score(pair: own Pair<i64, Bytes>) -> i64 {
    match own pair {
        Pair { left: count, right: payload } => count + (byte_len(bytes_as_slice(payload)) as i64) * 10,
    }
}

@id("task.add")
fn add(a: i64, b: i64) -> i64 {
    a + b
}

@id("flag.serial")
fn flag_serial(first: own Pair<Bytes, bool>, second: own Pair<Bytes, bool>) -> i64 {
    flag_score(first) + flag_score(second)
}

@id("flag.tasks")
fn flag_tasks(first: own Pair<Bytes, bool>, second: own Pair<Bytes, bool>) -> i64 {
    tasks {
        let a = flag_score(first);
        let b = flag_score(second);
        let c = add(a, b);
        join c
    }
}

@id("flag.same")
fn same() -> i64 {
    if flag_tasks(flagged(), flagged()) == flag_serial(flagged(), flagged()) { 1 } else { 0 }
}

@id("duo.tasks")
fn duo_tasks(first: own Pair<Bytes, Bytes>, second: own Pair<Bytes, Bytes>) -> i64 {
    tasks {
        let a = duo_score(first);
        let b = duo_score(second);
        let c = add(a, b);
        join c
    }
}

@id("task.layouts")
fn layouts(flag: own Pair<Bytes, bool>, pair: own Pair<Bytes, Bytes>, tail: own Pair<i64, Bytes>) -> i64 {
    tasks {
        let a = flag_score(flag);
        let b = duo_score(pair);
        let c = tail_score(tail);
        let d = add(a, b);
        let e = add(d, c);
        join e
    }
}

@id("task.failure")
fn failure() -> i64 {
    let first = flagged();
    let second = flagged();
    tasks {
        let a = flag_fail(first);
        let b = flag_score(second);
        let c = add(a, b);
        join c
    }
}

@id("task.late")
fn late() -> i64 {
    let first = flagged();
    let second = flagged();
    tasks {
        let a = flag_score(first);
        let b = flag_fail(second);
        let c = add(a, b);
        join c
    }
}

@id("task.first")
fn first_wins() -> i64 {
    let first = flagged();
    let second = flagged();
    tasks {
        let a = flag_fail(first);
        let b = flag_over(second);
        let c = add(a, b);
        join c
    }
}

@id("app.main")
fn main() -> i64 {
    let flags = flag_tasks(flagged(), flagged());
    let duos = duo_tasks(duo(), duo());
    let mixed = layouts(flagged(), duo(), tailed(7));
    flags + duos * 1000 + mixed * 1000000 + same() * 1000000000
}
"#;

fn canonical() -> String {
    let ast = parse(SOURCE, "generic-captures.spx").unwrap();
    let canonical = format::canonical(&ast);
    let parsed = parse(&canonical, "generic-captures.spx").unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    assert_eq!(graph::revision(&ast), graph::revision(&parsed));
    assert!(canonical.contains("let a = flag_score(first);"));
    assert!(canonical.contains("Pair<Bytes, bool>"));
    assert!(canonical.contains("Pair<Bytes, Bytes>"));
    assert!(canonical.contains("Pair<i64, Bytes>"));
    canonical
}

fn codes(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&parse(source, "generic-captures-bad.spx").unwrap())
}

#[test]
fn concrete_generic_owners_are_settled_on_success_and_callee_failure() {
    let canonical = canonical();
    let parsed = parse(&canonical, "generic-captures.spx").unwrap();
    let diagnostics = verify::verify(&parsed);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let resolved = hir::resolve(&parsed).unwrap();
    hir::validate(&resolved).unwrap();
    // Owning calls stay on the caller.
    assert!(!codegen::emit_c(&parsed)
        .unwrap()
        .contains("spx_status = spx_task_dispatch("));
    agrees(&canonical, "task", VALUE);
}

#[test]
fn a_failing_callee_keeps_its_status_in_either_position() {
    let canonical = canonical();
    let (prefix, _) = canonical.split_once("fn main()").unwrap();
    // The first call fails while the second owner is still with the caller;
    // then the second fails after the first owner was consumed; then the
    // earlier division wins over a later overflow that never starts.
    for entry in ["failure()", "late()", "first_wins()"] {
        super::default_fails(
            &format!("{prefix}fn main() -> i64 {{ {entry} }}\n"),
            super::ARITHMETIC,
            "semaprax.arithmetic.v1 4",
        );
    }
}

#[test]
fn whole_generic_captures_survive_graph_and_context_replay() {
    let canonical = canonical();
    let ast = parse(&canonical, "generic-captures.spx").unwrap();
    let document = graph::to_json(&ast).unwrap();
    assert_eq!(graph::to_json(&ast).unwrap(), document);
    graph::verify_json(&ast, &document).unwrap();
    let g: Value = serde_json::from_str(&document).unwrap();
    let options = graph::AgentContextV2Options::new(
        0,
        16384,
        1,
        [graph::AgentContextFilter::Effects],
        graph::AgentContextDirection::Forward,
    )
    .unwrap();
    for (id, callees) in [
        ("flag.tasks", vec!["flag.score", "flag.score"]),
        ("duo.tasks", vec!["duo.score", "duo.score"]),
        (
            "task.layouts",
            vec!["flag.score", "duo.score", "tail.score"],
        ),
    ] {
        let node = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap_or_else(|| panic!("{id} is not in the graph"));
        let context: Value = serde_json::from_str(
            &graph::agent_context_v2_json(&ast, id, &options)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            context["facts"][0]["task_scopes"], node["task_scopes"],
            "{id}"
        );
        let tasks = node["task_scopes"][0]["tasks"].as_array().unwrap();
        let mut sources = Vec::new();
        for (index, task) in tasks.iter().enumerate() {
            let Some(callee) = callees.get(index) else {
                // The scalar rows capture nothing.
                assert!(task.get("capture").is_none(), "{id}: {task}");
                continue;
            };
            let capture = &task["capture"];
            assert_eq!(task["callee"], *callee, "{id}");
            assert_eq!(capture["mode"], "own", "{id}");
            assert!(capture["source"].is_string(), "{id}");
            // A whole binding has no field path.
            assert!(capture.get("projections").is_none(), "{id}: {capture}");
            assert_eq!(capture["commit"]["call"], task["call"], "{id}");
            assert_eq!(capture["cleanup_order"]["function"], *callee, "{id}");
            assert!(!sources.contains(&capture["source"]), "{id}");
            sources.push(capture["source"].clone());
        }
        assert_eq!(sources.len(), callees.len(), "{id}");
    }

    // A changed ownership mode is not the replayed document.
    let own = "\"capture\":{\"mode\":\"own\"";
    assert!(document.contains(own));
    let forged = document.replacen(own, "\"capture\":{\"mode\":\"borrow\"", 1);
    assert!(graph::verify_json(&ast, &forged).is_err());
}

/// `SOURCE` with one more function taking two owners of one instance.
fn clash(instance: &str, setup: &str, first: &str, second: &str, third: &str) -> String {
    format!(
        r#"{SOURCE}
@id("bad.peek")
fn peek(view: borrow Slice<u8>) -> i64 {{
    i64_from_usize(byte_len(view))
}}

@id("bad.clash")
fn clash(one: own {instance}, two: own {instance}) -> i64 {{
    {setup}
    tasks {{
        let a = {first};
        let b = {second};
        let c = {third};
        let d = add(a, b);
        let e = add(d, c);
        join e
    }}
}}
"#
    )
}

#[test]
fn a_repeated_whole_move_names_both_sites() {
    for (instance, score) in [
        ("Pair<Bytes, bool>", "flag_score"),
        ("Pair<Bytes, Bytes>", "duo_score"),
    ] {
        let call = format!("{score}(one)");
        let other = format!("{score}(two)");
        // A disjoint move between the two does not hide the conflict.
        for (first, second, third) in [(&call, &call, &other), (&call, &other, &call)] {
            let source = clash(instance, "", first, second, third);
            let errors = codes(&source);
            let conflict = errors
                .iter()
                .find(|e| e.code == "SPX-T399")
                .unwrap_or_else(|| panic!("{errors:?}\n{source}"));
            let argument = score.len() + 1;
            let previous = conflict.shown_related().next().expect("prior capture");
            assert_eq!(
                previous.span.start,
                source.find(&call).unwrap() + argument,
                "{conflict:?}"
            );
            assert_eq!(
                conflict.span.unwrap().start,
                source.rfind(&call).unwrap() + argument,
                "{conflict:?}"
            );
            assert!(errors.iter().all(|e| e.code != "SPX-T398"), "{errors:?}");
        }
    }
}

#[test]
fn a_view_of_a_leaf_conflicts_with_a_move_of_its_record_in_either_order() {
    for field in ["left", "right"] {
        let setup = format!("let view = bytes_as_slice(one.{field});");
        for (first, second) in [
            ("peek(view)", "duo_score(one)"),
            ("duo_score(one)", "peek(view)"),
        ] {
            let source = clash(
                "Pair<Bytes, Bytes>",
                &setup,
                first,
                second,
                "duo_score(two)",
            );
            let errors = codes(&source);
            let conflict = errors
                .iter()
                .find(|e| e.code == "SPX-T399")
                .unwrap_or_else(|| panic!("{first}, {second}: {errors:?}"));
            let previous = conflict.shown_related().next().unwrap();
            assert!(previous.span.start < conflict.span.unwrap().start);
        }
    }
}

#[test]
fn a_view_read_after_the_join_keeps_its_record_with_the_caller() {
    let source = format!(
        r#"{SOURCE}
@id("bad.peek")
fn peek(view: borrow Slice<u8>) -> i64 {{
    i64_from_usize(byte_len(view))
}}

@id("bad.outer")
fn outer(one: own Pair<Bytes, Bytes>) -> i64 {{
    let view = bytes_as_slice(one.left);
    let count = tasks {{
        let a = add(1, 2);
        let b = duo_score(one);
        let c = add(a, b);
        join c
    }};
    count + peek(view)
}}
"#
    );
    let errors = codes(&source);
    assert!(errors.iter().any(|e| e.code == "SPX-T265"), "{errors:?}");
}

#[test]
fn a_task_consumes_the_whole_instance_at_its_call() {
    for (instance, score) in [
        ("Pair<Bytes, bool>", "flag_score"),
        ("Pair<Bytes, Bytes>", "duo_score"),
    ] {
        let source = format!(
            r#"{SOURCE}
@id("bad.reuse")
fn reuse(one: own {instance}, two: own {instance}) -> i64 {{
    let count = tasks {{
        let a = {score}(one);
        let b = {score}(two);
        let c = add(a, b);
        join c
    }};
    count + {score}(one)
}}
"#
        );
        let errors = codes(&source);
        assert!(
            errors.iter().any(|e| e.code.starts_with("SPX-O")),
            "{errors:?}"
        );
        assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
    }

    // An instance with a moved leaf is not a whole owner.
    let partial = format!(
        r#"{SOURCE}
@id("bad.partial")
fn partial(one: own Pair<Bytes, Bytes>) -> i64 {{
    let old = one.left;
    let count = tasks {{
        let a = duo_score(one);
        let b = add(a, 1);
        join b
    }};
    count + (byte_len(bytes_as_slice(old)) as i64)
}}
"#
    );
    let errors = codes(&partial);
    assert!(
        errors
            .iter()
            .any(|e| e.code.starts_with("SPX-O") || e.code == "SPX-T398"),
        "{errors:?}"
    );
    assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
}

#[test]
fn templates_copy_only_nested_and_mismatched_instances_stay_refused() {
    let scope = |call: &str| format!("tasks {{ let a = {call}; let b = add(a, 1); join b }}");
    let cases = [
        // A template body, even when the owner it moves is concrete.
        (
            "generic caller",
            format!(
                "@id(\"bad.inside\") fn inside<T>(pair: own Pair<Bytes, bool>, extra: T) -> i64 {{ {} }}",
                scope("flag_score(pair)")
            ),
        ),
        // A template callee named with explicit type arguments.
        (
            "generic callee",
            format!(
                "@id(\"bad.any\") fn any_score<T>(pair: own Pair<Bytes, T>) -> i64 {{ 0 }}\n@id(\"bad.calls\") fn calls(pair: own Pair<Bytes, bool>) -> i64 {{ {} }}",
                scope("any_score<bool>(pair)")
            ),
        ),
        // An instance without a byte leaf owns nothing to transfer.
        (
            "Copy-only instance",
            format!(
                "@id(\"bad.copy\") fn copy_score(pair: Pair<i64, bool>) -> i64 {{ pair.left }}\n@id(\"bad.copies\") fn copies(pair: Pair<i64, bool>) -> i64 {{ {} }}",
                scope("copy_score(pair)")
            ),
        ),
        // The same template under other type arguments is another type.
        (
            "mismatched arguments",
            format!(
                "@id(\"bad.mismatch\") fn mismatch(pair: own Pair<Bytes, bool>) -> i64 {{ {} }}",
                scope("duo_score(pair)")
            ),
        ),
        // A concrete instance that holds another instance is not flat.
        (
            "nested instance",
            format!(
                "@id(\"wrap\") record Wrap<T> {{ @id(\"wrap.value\") value: T, }}\n@id(\"wrap.score\") fn wrap_score(outer: own Wrap<Pair<Bytes, Bytes>>) -> i64 {{ 0 }}\n@id(\"bad.nested\") fn nested(outer: own Wrap<Pair<Bytes, Bytes>>) -> i64 {{ {} }}",
                scope("wrap_score(outer)")
            ),
        ),
    ];
    for (name, extra) in cases {
        let source = format!("{SOURCE}\n{extra}\n");
        if name == "generic callee" {
            // Task syntax itself excludes an explicit type argument list.
            let error = parse(&source, "generic-callee.spx").unwrap_err();
            assert_eq!(error.code, "SPX-P199");
            assert_eq!(error.message, "a task must be one direct function call");
            continue;
        }
        let errors = codes(&source);
        assert!(
            errors.iter().any(|e| e.code == "SPX-T398"),
            "{name}: {errors:?}"
        );
    }

    // A parameter that no field uses gives the instance no substituted owner.
    let phantom = format!(
        "{SOURCE}\n@id(\"tag\") record Tag<T> {{ @id(\"tag.payload\") payload: bool, }}\n@id(\"tag.score\") fn tag_score(tag: own Tag<Bytes>) -> i64 {{ 0 }}\n@id(\"bad.phantom\") fn phantom(tag: own Tag<Bytes>) -> i64 {{ {} }}\n",
        scope("tag_score(tag)")
    );
    let errors = codes(&phantom);
    assert!(errors.iter().any(|e| e.code == "SPX-T398"), "{errors:?}");
}
