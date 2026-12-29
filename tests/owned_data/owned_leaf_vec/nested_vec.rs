//! `Vec<Vec<T>>`: one row is one owned leaf, with equal engines and cleanup.
use semaprax::interpreter::internal_strings;
use semaprax::{codegen, interpreter, wasm};
use std::process::Command;

const SOURCE: &str = include_str!("../../fixtures/nested-vec.spx");

/// `failure` names the expected `semaprax.vec.v1` code and Wasm status.
fn run(source: &str, failure: Option<(u32, &str)>, mode: &str) {
    run_counted(source, failure, mode, None);
}

/// `allocations` also fixes the number of native allocations of one call.
pub(super) fn run_counted(
    source: &str,
    failure: Option<(u32, &str)>,
    mode: &str,
    allocations: Option<u64>,
) {
    let root = crate::temp_dir::TempDir::new("nested-vec");
    let path = root.join("app.spx");
    std::fs::write(&path, source).unwrap();
    let program = semaprax::check(source, &path).expect("checked nested Vec source");
    // As `run` does: the second profile also admits calls that pass a text.
    let options = Default::default();
    let result = match interpreter::interpret(&path, "app.main", &[], &options) {
        Ok(result) => {
            interpreter::verify_envelope(&result.envelope).unwrap();
            result
        }
        Err(refused) => {
            assert_eq!(refused[0].code, "SPX-F102", "{refused:?}");
            let result = internal_strings::interpret(&path, "app.main", &[], &options).unwrap();
            internal_strings::verify_envelope(&result.envelope).unwrap();
            result
        }
    };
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
            allocations,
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
fn nested_row_iteration_requires_the_indexed_copy_lowering() {
    use semaprax::ast::{ExprKind, Statement};
    let text = main_with("let rows = grid(); for cells in rows { } 0");
    let checked = semaprax::check(&text, "copied-rows.spx").unwrap();
    assert!(semaprax::format::canonical(&checked).contains("vec_clone_at<Vec<i64>>"));
    // Hide the result type during parsing, then restore the same call to
    // verify that raw traversal cannot borrow a whole nested vector.
    let mut raw = semaprax::parse(
        &text.replace("let rows = grid();", "let rows = spec();"),
        "raw-rows.spx",
    )
    .unwrap();
    let main = raw.functions.iter_mut().find(|f| f.name == "main").unwrap();
    let ExprKind::Block { statements, .. } = &mut main.body.kind else {
        panic!("expected block")
    };
    let Statement::Let { value, .. } = &mut statements[0] else {
        panic!("expected rows")
    };
    let ExprKind::Call { name, .. } = &mut value.kind else {
        panic!("expected grid call")
    };
    assert_eq!(name, "spec");
    *name = "grid".into();
    let errors = semaprax::verify::verify(&raw);
    assert!(
        errors.iter().any(|error| error.code == "SPX-T284"
            && error
                .help
                .as_deref()
                .is_some_and(|text| text.contains("vec_row_len<Vec<i64>>(rows, row)"))),
        "{errors:?}"
    );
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
fn owned_records_are_traversed_with_and_without_borrow() {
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
    run(&source("item"), None, "none");
    run(&source("borrow item"), None, "none");
}

/// The rows an iterator has not given out belong to it, and a row it gave out
/// belongs to the binding. `grid()` allocates its storage and two rows, and no
/// form of consuming it allocates or copies a row.
#[test]
fn an_iterator_over_rows_settles_every_row_at_an_early_exit() {
    let consume = |declarations: &str, main: &str| {
        main_with(main).replace(
            "@id(\"app.main\")",
            &format!("{declarations}\n@id(\"app.main\")"),
        )
    };
    let next = |arm: &str| {
        format!(
            "match own iter_next<Vec<i64>>(vec_into_iter<Vec<i64>>(grid())) {{ IterStep::Done {{}} => 0, IterStep::Yield {{ item, rest }} => {arm}, }}"
        )
    };
    let head = "fn part(rows: own Vec<Vec<i64>>) -> i64 { let mut total = 0; for own cells in vec_into_iter<Vec<i64>>(rows)";
    let first = "total = total + vec_get<i64>(cells, 1usize);";
    for (name, declarations, main) in [
        (
            "break",
            format!("@id(\"app.part\") {head} {{ {first} break; }} total }}"),
            "part(grid()) + 40".to_owned(),
        ),
        (
            "return",
            format!("@id(\"app.part\") {head} {{ {first} if total == 2 {{ return 42; }} }} total }}"),
            "part(grid())".to_owned(),
        ),
        (
            "unused iterator",
            "@id(\"app.part\") fn part(rows: own Iter<Vec<i64>>) -> i64 { 42 }".to_owned(),
            "part(vec_into_iter<Vec<i64>>(grid()))".to_owned(),
        ),
        (
            "unvisited rest",
            String::new(),
            next("vec_get<i64>(item, 1usize) + 40"),
        ),
        (
            "unused row",
            "@id(\"app.part\") fn part(rows: own Iter<Vec<i64>>) -> i64 { let mut total = 0; for own cells in rows { total = total + vec_get<i64>(cells, 0usize); } total }".to_owned(),
            next("part(rest) + 39"),
        ),
    ] {
        eprintln!("{name}");
        run_counted(&consume(&declarations, &main), None, "none", Some(3));
    }
    // The first row fails its read while the iterator owns the second, then the
    // second row fails after the first was released.
    for column in ["2usize", "if total > 0 { 9usize } else { 0usize }"] {
        let body = format!("total = total + vec_get<i64>(cells, {column});");
        let declarations = format!("@id(\"app.part\") {head} {{ {body} }} total }}");
        run(
            &consume(&declarations, "part(grid())"),
            Some((2, "14")),
            "none",
        );
    }
}

#[test]
fn an_iterator_over_rows_refuses_reuse_and_deeper_elements() {
    for (body, code) in [
        (
            "let rows = vec_into_iter<Vec<i64>>(grid()); let a = iter_next<Vec<i64>>(rows); let b = iter_next<Vec<i64>>(rows); 0",
            "SPX-O101",
        ),
        (
            "let rows = grid(); let all = vec_into_iter<Vec<i64>>(rows); sum(rows)",
            "SPX-O101",
        ),
        (
            "let rows = vec_with_capacity<Vec<string>>(1usize); 0",
            "SPX-T281",
        ),
    ] {
        let errors = semaprax::check(&main_with(body), "refused.spx").unwrap_err();
        assert!(errors.iter().any(|error| error.code == code), "{body}: {errors:?}");
    }
}
