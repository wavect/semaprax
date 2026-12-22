//! `Vec<Vec<T>>`: one row is one owned leaf, with equal engines and cleanup.
use semaprax::{codegen, interpreter, wasm};
use std::process::Command;

const SOURCE: &str = include_str!("../../fixtures/nested-vec.spx");

/// `failure` names the expected `semaprax.vec.v1` code and Wasm status.
fn run(source: &str, failure: Option<(u32, &str)>, mode: &str) {
    let root = crate::temp_dir::TempDir::new("nested-vec");
    let path = root.join("app.spx");
    std::fs::write(&path, source).unwrap();
    let program = semaprax::check(source, &path).expect("checked nested Vec source");
    let result = interpreter::interpret(&path, "app.main", &[], &Default::default()).unwrap();
    interpreter::verify_envelope(&result.envelope).unwrap();
    let wire: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
    let outcome = &wire["payload"]["outcome"];
    if let Some((code, _)) = failure {
        assert_eq!(outcome["status"]["domain_id"], "semaprax.vec.v1");
        assert_eq!(outcome["status"]["code"], code);
        super::super::nested_collection_record::failure::native_failure(
            &program,
            &root,
            "semaprax.vec.v1",
            code,
        );
    } else {
        assert_eq!(outcome["value"], "42", "{}", result.envelope);
        // The harness reruns one context and requires every owner settled.
        super::super::owned_collection_outcome::run_native_generated_with_allocation_count(
            codegen::emit_c(&program).unwrap(),
            &root,
            None,
        );
    }
    let module = root.join("app.wasm");
    std::fs::write(&module, wasm::emit_module(&program).unwrap()).unwrap();
    let output = Command::new("node")
        .arg(super::HOST)
        .arg(&module)
        .args([
            failure.map_or("0", |(_, status)| status),
            if failure.is_some() { "0" } else { "42" },
            mode,
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{mode}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn main_with(body: &str) -> String {
    let (declarations, _) = SOURCE.split_once("@id(\"app.main\")").unwrap();
    format!("{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

#[test]
fn nested_vec_builds_reads_replaces_iterates_and_settles_on_every_engine() {
    run(SOURCE, None, "none");
}

#[test]
fn nested_vec_failures_agree_and_settle_every_row() {
    for (body, code, status) in [
        ("let rows = grid(); vec_cell<Vec<i64>>(rows, 2usize, 0usize)", 2, "14"),
        ("let rows = grid(); vec_cell<Vec<i64>>(rows, 0usize, 2usize)", 2, "14"),
        (
            "let rows = grid(); if vec_row_len<Vec<i64>>(rows, 2usize) == 0usize { 1 } else { 2 }",
            2,
            "14",
        ),
        (
            "let rows = grid(); let copy = vec_clone_at<Vec<i64>>(rows, 2usize); vec_get<i64>(copy, 0usize)",
            2,
            "14",
        ),
        (
            "let rows = vec_replace<Vec<i64>>(grid(), 2usize, row(8, 9)); sum(rows)",
            2,
            "14",
        ),
        ("let rows = vec_push<Vec<i64>>(grid(), row(8, 9)); sum(rows)", 1, "13"),
    ] {
        run(&main_with(body), Some((code, status)), "none");
    }
}

#[test]
fn nested_vec_row_copy_allocation_refusal_settles_every_row() {
    let source = main_with("let rows = grid(); let copy = vec_clone_at<Vec<i64>>(rows, 0usize); vec_get<i64>(copy, 0usize)");
    let program = semaprax::check(&source, "refused-copy.spx").unwrap();
    let bytes = wasm::emit_module(&program).unwrap();
    super::run_host(&bytes, 15, 0, "row-clone-allocation", None);
}

#[test]
fn nested_vec_admits_every_copy_scalar_cell() {
    for (ty, value) in [
        ("i64", "-7"),
        ("i32", "-7i32"),
        ("u8", "255u8"),
        ("usize", "9usize"),
        ("char", "'é'"),
        ("f32", "1.5f32"),
        ("f64", "-2.5"),
        ("bool", "true"),
    ] {
        run(
            &format!(
                r#"module app.scalar;

@id("app.main")
fn main() -> i64
{{
    let cells = vec_of<{ty}>({value});
    let rows = vec_push<Vec<{ty}>>(vec_with_capacity<Vec<{ty}>>(1usize), cells);
    let copy = vec_clone_at<Vec<{ty}>>(rows, 0usize);
    let want: {ty} = {value};
    if vec_cell<Vec<{ty}>>(rows, 0usize, 0usize) == want && vec_get<{ty}>(copy, 0usize) == want {{ 42 }} else {{ 0 }}
}}
"#
            ),
            None,
            "none",
        );
    }
}

#[test]
fn nested_vec_formats_to_a_fixed_point_with_equal_graphs() {
    let program = semaprax::check(SOURCE, "nested.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let again = semaprax::check(&canonical, "nested.spx").unwrap();
    assert_eq!(canonical, semaprax::format::canonical(&again));
    let graph = semaprax::graph::to_json(&program).unwrap();
    assert_eq!(graph, semaprax::graph::to_json(&again).unwrap());
    assert!(graph.contains("semaprax.prelude.v20"));
}

#[test]
fn nested_vec_refusals_name_a_form_that_runs() {
    for (body, code, help) in [
        (
            "let rows = grid(); vec_get<Vec<i64>>(rows, 0usize); 0",
            "SPX-T281",
            "vec_cell<Vec<i64>>(rows, row, column)",
        ),
        (
            "let rows = grid(); vec_cell<i64>(rows, 0usize, 0usize)",
            "SPX-T281",
            "vec_cell<Vec<i64>>(...)",
        ),
        (
            "let deep = vec_with_capacity<Vec<Vec<i64>>>(1usize); 0",
            "SPX-T281",
            "one flat `Vec`",
        ),
        (
            "let rows = grid(); for cells in rows { } 0",
            "SPX-T284",
            "vec_row_len<Vec<i64>>(rows, row)",
        ),
    ] {
        let errors = semaprax::check(&main_with(body), "refused.spx").unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == code
                && error
                    .help
                    .as_deref()
                    .is_some_and(|text| text.contains(help))),
            "{body}: {errors:?}"
        );
    }
    for body in [
        "let rows = vec_sort_owned<Vec<i64>>(grid()); sum(rows)",
        "let rows = grid(); let moved = consume(rows); moved + sum(rows)",
    ] {
        assert!(
            semaprax::check(&main_with(body), "refused.spx").is_err(),
            "{body}"
        );
    }
}

#[test]
fn nested_vec_owned_record_traversal_help_names_the_borrow_form() {
    let source = |head: &str| {
        format!(
            r#"module app.items;

@id("app.item")
record Item {{ @id("app.item.name") name: string, @id("app.item.count") count: i64 }}

@id("app.total")
fn total(items: borrow Vec<Item>) -> i64
{{
    let mut total = 0;
    for {head} in items {{
        total = total + item.count;
    }}
    total
}}

@id("app.main")
fn main() -> i64
{{
    let items = vec_push<Item>(vec_with_capacity<Item>(1usize), Item {{ name: "a", count: 42 }});
    total(items)
}}
"#
        )
    };
    let errors = semaprax::check(&source("item"), "items.spx").unwrap_err();
    let refusal = errors
        .iter()
        .find(|error| error.code == "SPX-T284")
        .unwrap();
    let help = refusal.help.as_deref().unwrap();
    assert!(
        help.contains("`for borrow item in items { ... }`"),
        "{help}"
    );
    run(&source("borrow item"), None, "none");
}
