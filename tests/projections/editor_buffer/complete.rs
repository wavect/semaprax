use super::{invoke_args, projection, site_digest};
use serde_json::{json, Value};

const DECLS: &str = r#"module complete;
// 🧭 add(999, has no effect on a call
@id("calc.add") fn add(left: i64, right: i64) -> i64 { left + right }
@id("calc.choose") fn choose(flag: bool, value: i64) -> i64 { if flag { value } else { 0 } }
@id("app.main") fn main() -> i64 "#;

fn request(marked: &str) -> (String, usize) {
    let (a, b) = marked.split_once('|').unwrap();
    (format!("{a}{b}"), a.len())
}

fn complete(marked: &str) -> Value {
    let (source, offset) = request(marked);
    let doc = projection(&["complete", &offset.to_string(), "65536"], &source);
    assert_eq!(doc["schema"], "semaprax.complete.v1");
    assert_eq!(doc["owner"], "app.main");
    assert_eq!(doc["start"], offset);
    assert_eq!(doc["end"], offset);
    let choices = doc["options"].as_array().unwrap();
    assert!(!choices.is_empty());
    for candidate in choices {
        let mut edited = source.clone();
        edited.insert_str(offset, candidate["text"].as_str().unwrap());
        assert_eq!(candidate["candidate_sha256"], site_digest(&edited));
        let ast = semaprax::parse(&edited, "editor.spx").unwrap();
        let checked = semaprax::hir::resolve(&ast).unwrap();
        let owner = checked
            .functions
            .iter()
            .find(|f| f.id.as_str() == "app.main")
            .unwrap();
        let mut found = 0;
        semaprax::hir::function_value::walk(owner, |expr| {
            if let semaprax::hir::ResolvedExprKind::Call { callee, args, .. } = &expr.kind {
                if doc["call_start"] == expr.span.start {
                    assert_eq!(doc["target"], callee.as_str());
                    let arg = &args[doc["active"].as_u64().unwrap() as usize];
                    assert!(arg.span.start <= offset && offset < arg.span.end);
                    if let semaprax::hir::ResolvedExprKind::ConstructVariant {
                        variant, case, ..
                    } = &arg.kind
                    {
                        assert_eq!(candidate["variant"], variant.as_str());
                        assert_eq!(candidate["case"], case.as_str());
                    }
                    found += 1;
                }
            }
        });
        assert_eq!(found, 1);
    }
    doc
}

fn refused(source: &[u8], args: &[&str], code: i32) {
    let out = invoke_args(args, source);
    assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

fn blocked(marked: &str) {
    let (source, offset) = request(marked);
    refused(
        source.as_bytes(),
        &["complete", &offset.to_string(), "65536"],
        1,
    );
}

#[test]
fn active_parameter_and_signature_survive_unterminated_calls_and_trivia() {
    let first = complete(&format!("{DECLS}{{ choose( |\n}}"));
    assert_eq!(first["target"], "calc.choose");
    assert_eq!(first["active"], 0);
    assert_eq!(first["missing"], 2);
    assert_eq!(
        first["parameters"],
        json!([
            {"name":"flag","type":"bool","mode":"value"},
            {"name":"value","type":"i64","mode":"value"}
        ])
    );
    assert_eq!(first["result"], "i64");
    assert_eq!(first["options"][0]["text"], "false, 0)");
    let second = complete(&format!("{DECLS}{{ add(1, // 🧭 (,)\n  | ) }}").replace('\n', "\r\n"));
    assert_eq!(second["active"], 1);
    assert_eq!(second["missing"], 1);
    assert_eq!(second["options"][0]["text"], "0");
    let gap = complete(&format!("{DECLS}{{ choose(|, 7) }}"));
    assert_eq!(gap["options"][0]["text"], "false");
}

#[test]
fn innermost_direct_argument_is_located_by_parser() {
    let inner = complete(&format!("{DECLS}{{ add(10, choose(false, | }}"));
    assert_eq!(inner["target"], "calc.choose");
    assert_eq!(inner["active"], 1);
    assert_eq!(inner["options"][0]["text"], "0))");
    let outer = complete(&format!("{DECLS}{{ add(choose(true, 1), | }}"));
    assert_eq!(outer["target"], "calc.add");
    assert_eq!(outer["active"], 1);
    assert_eq!(outer["options"][0]["text"], "0)");
}

#[test]
fn scalar_examples_remain_typed_in_the_replayed_program() {
    let doc = complete(
        r#"module scalar;
@id("sample") fn sample(a: i32, b: u8, c: usize, d: char, e: f32, f: f64) -> i64 { 0 }
@id("app.main") fn main() -> i64 { sample(| }"#,
    );
    assert_eq!(doc["missing"], 6);
    assert_eq!(
        doc["options"][0]["text"],
        "0i32, 0u8, 0usize, 'a', 0.0f32, 0.0f64)"
    );
}

const CASES: &str = r#"module statuses;
@id("first") variant First { @id("first.ready") Ready, @id("first.retry") Retry, @id("first.wait") Wait, }
@id("second") variant Second { @id("second.ready") Ready, @id("second.wait") Wait, }
@id("app.pick") fn pick(state: First) -> i64 { 0 }
@id("app.main") fn main() -> i64 "#;

#[test]
fn only_expected_variant_owners_and_matching_cases_are_offered() {
    let empty = complete(&format!("{CASES}{{ pick(|) }}"));
    let options = empty["options"].as_array().unwrap();
    assert_eq!(options.len(), 3);
    assert!(options.iter().all(|v| v["variant"] == "first"));
    let prefix = complete(&format!("{CASES}{{ pick(First::Re| }}"));
    assert_eq!(prefix["options"][0]["text"], "ady {})");
    assert_eq!(prefix["options"][0]["case"], "first.ready");
    assert_eq!(prefix["options"][1]["text"], "try {})");
    assert_eq!(prefix["options"].as_array().unwrap().len(), 2);
    let qualified = complete(&format!("{CASES}{{ pick(First::|) }}"));
    assert_eq!(qualified["options"][2]["text"], "Wait {}");
    blocked(&format!("{CASES}{{ pick(Second::Re|) }}"));
    blocked(&format!("{CASES}{{ pick(First::Other|) }}"));
    blocked(&format!("{CASES}{{ pick(Re|) }}"));
}

#[test]
fn reject_invalid_peers_wrong_prior_arguments_surplus_and_non_code_positions() {
    for body in [
        "{ add(true, | }",
        "{ add(1, 2, | }",
        "{ missing(1, | }",
        "{ add(1, 2|) }",
        "{ add(1, // |\n ) }",
        "{ add(1, \"x, |\") }",
        "{ let bad = missing(); add(1, | }",
        "{ add(1, |false) }",
    ] {
        blocked(&format!("{DECLS}{body}"));
    }
    blocked(&format!(
        "{}{{ add(| }}",
        DECLS.replace("@id(\"calc.add\")", "")
    ));
    blocked(&format!(
        "{}{{ add(| }}",
        DECLS.replace("left + right", "false")
    ));
}

#[test]
fn exact_budget_digests_and_invalid_requests_never_emit_partial_json() {
    let (source, pos) = request(&format!("{DECLS}{{ add(1, | }}"));
    let offset = pos.to_string();
    let output = invoke_args(&["complete", &offset, "65536"], source.as_bytes());
    assert!(output.status.success(), "{output:?}");
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["source_sha256"], site_digest(&source));
    let n = output.stdout.len();
    let exact = invoke_args(&["complete", &offset, &n.to_string()], source.as_bytes());
    assert!(exact.status.success());
    assert_eq!(exact.stdout, output.stdout);
    assert_eq!(exact.stdout.last(), Some(&b'\n'));
    refused(
        source.as_bytes(),
        &["complete", &offset, &(n - 1).to_string()],
        1,
    );
    let inside = source.find('🧭').unwrap() + 1;
    refused(
        source.as_bytes(),
        &["complete", &inside.to_string(), "4096"],
        1,
    );
    refused(
        source.as_bytes(),
        &["complete", &(source.len() + 1).to_string(), "4096"],
        1,
    );
    refused(b"\xff", &["complete", "0", "4096"], 1);
    refused(&vec![b' '; 256 * 1024 + 1], &["complete", "0", "4096"], 1);
    for args in [
        &["complete"][..],
        &["complete", "-1", "512"],
        &["complete", "0", "0"],
        &["complete", "0", "16777217"],
    ] {
        refused(source.as_bytes(), args, 2);
    }
}
