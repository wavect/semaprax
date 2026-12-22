use super::{invoke_args, projection, site_digest};
use serde_json::{json, Value};

const NESTED: &str = r#"module nested;
@id("calc.add") fn add(left: i64, right: i64) -> i64 { left + right }
@id("app.main") fn main() -> i64
    ensures result == add(1, 5)
{
    let number = add(1, add(2, 3));
    number
}
"#;

fn view(source: &str, start: usize, end: usize) -> Vec<Value> {
    let report = projection(
        &["hints", &start.to_string(), &end.to_string(), "65536"],
        source,
    );
    assert_eq!(report["schema"], "semaprax.hints.v1");
    assert_eq!(report["start"], start);
    assert_eq!(report["end"], end);
    let rows = report["hints"].as_array().unwrap();
    let mut previous = 0;
    for row in rows {
        let first = row["start"].as_u64().unwrap() as usize;
        assert!((start..end).contains(&first) && previous <= first);
        previous = first;
        assert!(!span(source, row).is_empty());
    }
    rows.clone()
}

fn span<'a>(source: &'a str, row: &Value) -> &'a str {
    let start = row["start"].as_u64().unwrap() as usize;
    let end = row["end"].as_u64().unwrap() as usize;
    &source[start..end]
}

#[test]
fn inferred_bindings_distinguish_owners_and_skip_annotations_and_generated_lets() {
    let source = r#"module bindings;
@id("one") fn positive(x: i64) -> bool {
    let local = x > 0;
    local
}
@id("two") fn main() -> i64 {
    let mut local = 1;
    let extra: i64 = 2;
    if positive(local) { local = local + extra; }
    local
}
"#;
    let rows = view(source, 0, source.len());
    let locals = rows
        .iter()
        .filter(|row| row["kind"] == "let")
        .collect::<Vec<_>>();
    assert_eq!(locals.len(), 2, "{rows:?}");
    for row in &locals {
        assert_eq!(span(source, row), "local");
        assert_eq!(row["name"], "local");
        assert!(!row["binding"].as_str().unwrap().is_empty());
    }
    assert_ne!(locals[0]["binding"], locals[1]["binding"]);
    for (row, owner, ty, mutable) in [
        (locals[0], "one", "bool", false),
        (locals[1], "two", "i64", true),
    ] {
        assert_eq!(row["owner"], owner);
        assert_eq!(row["type"], ty);
        assert_eq!(row["mutable"], mutable);
    }
}

#[test]
fn nested_and_contract_calls_use_resolved_targets_and_authored_arguments() {
    let rows = view(NESTED, 0, NESTED.len());
    let args = rows
        .iter()
        .filter(|row| row["kind"] == "argument")
        .collect::<Vec<_>>();
    assert_eq!(args.len(), 6);
    for (n, (arg, text)) in args
        .iter()
        .zip(["1", "5", "1", "add(2, 3)", "2", "3"])
        .enumerate()
    {
        assert_eq!(arg["owner"], "app.main");
        assert_eq!(arg["target"], "calc.add");
        assert_eq!(arg["index"], n % 2);
        assert_eq!(arg["name"], ["left", "right"][n % 2]);
        assert_eq!(arg["ownership"], "value");
        assert_eq!(span(NESTED, arg), text);
    }
    let source = r#"module views;
@id("length") fn measure(text: borrow str) -> i64 { str_len_bytes(text) }
@id("main") fn main() -> i64 { let word = "a,b"; let view = string_as_str(word); measure(view) }
"#;
    let rows = view(source, 0, source.len());
    let args = rows
        .iter()
        .filter(|row| row["kind"] == "argument")
        .collect::<Vec<_>>();
    assert_eq!(args.len(), 1);
    assert_eq!(args[0]["ownership"], "borrow");
    assert_eq!(args[0]["name"], "text");
    assert_eq!(span(source, args[0]), "view");
}

#[test]
fn same_case_spelling_binds_distinct_verified_owners() {
    let source = r#"module signals;
@id("a") variant First { @id("a.ready") Ready, @id("a.stop") Stop, }
@id("b") variant Second { @id("b.ready") Ready, @id("b.stop") Stop, }
@id("main") fn main() -> i64 {
    let first = First::Ready {};
    let second = Second::Ready {};
    if first == First::Stop {} && second == Second::Stop {} { 0 } else { 1 }
}
"#;
    let rows = view(source, 0, source.len());
    let cases = rows
        .iter()
        .filter(|row| row["kind"] == "case")
        .collect::<Vec<_>>();
    assert_eq!(cases.len(), 4);
    for (n, case) in cases.iter().enumerate() {
        assert_eq!(case["variant"], ["a", "b"][n % 2]);
        assert_eq!(case["case"], ["a.ready", "b.ready", "a.stop", "b.stop"][n]);
        assert_eq!(span(source, case), ["Ready", "Stop"][n / 2]);
    }
    let start = source.find("First::Ready").unwrap() + 7;
    assert_eq!(view(source, start, start + 1), vec![cases[0].clone()]);
}

#[test]
fn range_selects_by_start_without_clipping_utf8_ranges_or_changing_source() {
    let source = format!("// 🧭\r\n{}", NESTED.replace('\n', "\r\n"));
    let first = source.find("add(2, 3)").unwrap();
    let selected = view(&source, first, first + 1);
    assert_eq!(selected.len(), 1);
    assert_eq!(span(&source, &selected[0]), "add(2, 3)");
    assert!(view(&source, first, first).is_empty());
    assert!(view(&source, source.len(), source.len()).is_empty());
    let full = view(&source, 0, source.len());
    let mut halves = view(&source, 0, first);
    halves.extend(view(&source, first, source.len()));
    assert_eq!(halves, full);
}

fn refused(source: &[u8], args: &[&str], code: i32) {
    let out = invoke_args(args, source);
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

#[test]
fn invalid_ranges_unsupported_shapes_and_bad_source_refuse_atomically() {
    for args in [
        &["hints", "0", "2"][..],
        &["hints", "0", "1", "0"],
        &["hints", "-1", "1", "512"],
        &["hints", "0", "3", "16777217"],
    ] {
        refused(NESTED.as_bytes(), args, 2);
    }
    for (start, end) in [("2", "1"), ("0", "9999"), ("4", "5")] {
        refused(
            format!("// 🧭\n{NESTED}").as_bytes(),
            &["hints", start, end, "65536"],
            1,
        );
    }
    let args = ["hints", "0", "0", "1024"];
    refused(b"\xff", &args, 1);
    refused(&vec![b' '; 256 * 1024 + 1], &args, 1);
    refused(NESTED.replace("@id(\"calc.add\")", "").as_bytes(), &args, 1);
    refused(
        NESTED.replace("left + right", "unknown()").as_bytes(),
        &args,
        1,
    );
    refused(
        NESTED
            .replace(
                "module nested;",
                "module nested; @id(\"cls\") class Object { @id(\"field\") flag: bool, }",
            )
            .as_bytes(),
        &args,
        1,
    );
}

#[test]
fn full_range_budget_and_byte_cost_against_semantic_graph() {
    let end = NESTED.len().to_string();
    let out = invoke_args(&["hints", "0", &end, "65536"], NESTED.as_bytes());
    assert!(out.status.success(), "{out:?}");
    let n = out.stdout.len();
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["source_sha256"], site_digest(NESTED));
    assert_eq!(report["projection"]["hints"].as_array().unwrap().len(), 7);
    let exact = invoke_args(&["hints", "0", &end, &n.to_string()], NESTED.as_bytes());
    assert!(exact.status.success());
    assert_eq!(out.stdout, exact.stdout);
    assert_eq!(out.stdout.last(), Some(&b'\n'));
    refused(
        NESTED.as_bytes(),
        &["hints", "0", &end, &(n - 1).to_string()],
        1,
    );
    let program = semaprax::parse(NESTED, "editor.spx").unwrap();
    let graph = semaprax::graph::to_json(&program).unwrap();
    let decoded: Value = serde_json::from_str(&graph).unwrap();
    assert_ne!(decoded, json!(null));
    assert!(n < graph.len());
    eprintln!(
        "checked 7 hints, complete reply {n} bytes, semantic graph {} bytes",
        graph.len()
    );
}
