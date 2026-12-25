use super::{invoke_args, Digest, Sha256, Value};

fn review(source: &str, ok: bool) -> Value {
    let output = invoke_args(&["sketch-review", "16384"], source.as_bytes());
    assert_eq!(
        output.status.code(),
        Some(if ok { 0 } else { 1 }),
        "{output:?}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["schema"], "semaprax.editor-buffer.v1");
    assert_eq!(doc["operation"], "sketch-review");
    assert_eq!(
        doc["source_sha256"],
        format!(
            "sha256:{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
        )
    );
    assert_eq!(
        invoke_args(&["sketch-check"], source.as_bytes()).status,
        output.status
    );
    doc["projection"].clone()
}

#[test]
fn maps_errors_through_multiple_insertions_and_generated_main() {
    let bad="src.deep prefix.long\nfn clip(n:i64)->i64{n}\nfn twice(n:i64)->i64{clip(clop(n))}\nreturn twice(1)";
    let late = "other m\nfn clip(n:i64)->i64{n}\nreturn clip(clop(22))";
    let source = format!("ok p\nreturn 1\n---\n{bad}\n---\n{late}\n");
    let result = review(&source, false);
    assert_eq!(result["members"], 3);
    let errors = result["failures"].as_array().unwrap();
    assert_eq!(errors.len(), 2);
    for (i, snippet) in ["clop(n)", "clop(22)"].iter().enumerate() {
        let start = source.find(snippet).unwrap();
        let row = &errors[i];
        assert_eq!(row["member"], i + 2);
        assert_eq!(row["code"], "SPX-T203");
        assert_eq!(
            row["range"],
            serde_json::json!([start, start + snippet.len()])
        );
        assert_eq!(
            row["help"],
            "did you mean `clip`?\n    function clip(n: i64) -> i64"
        );
    }
    let corrected = source.replace("clop", "clip");
    assert_eq!(
        review(&corrected, true),
        serde_json::json!({"members":3,"failures":[]})
    );
}

#[test]
fn preserves_parser_locations_and_never_uses_generated_offsets() {
    let bad = "some.mod z\nfn helper(n i64)->i64{n}\nreturn 1";
    let row = &review(bad, false)["failures"][0];
    assert!(row["code"].as_str().unwrap().starts_with("SPX-P"), "{row}");
    let start = bad.find("i64").unwrap();
    assert_eq!(row["range"], serde_json::json!([start, start + 3]));
    let broken = "m x\nreturn 1 +";
    let row = &review(broken, false)["failures"][0];
    assert!(row["code"].as_str().unwrap().starts_with("SPX-P"));
    assert_eq!(row["range"], Value::Null);
    let mixed = review("m x\nreturn 42\n---\ninvalid\n---\nm core\nreturn 0", false);
    assert_eq!(
        mixed["failures"],
        serde_json::json!([
        {"member":2,"reason":"expected a final return expression"},
        {"member":3,"reason":"outside standalone creation profile"}])
    );
}

#[test]
fn review_is_atomic_at_byte_and_count_limits() {
    let input = ["m x\nreturn typo(1)"; 16].join("\n---\n");
    let first = invoke_args(&["sketch-review", "16384"], input.as_bytes());
    assert_eq!(first.status.code(), Some(1));
    let doc: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(doc["projection"]["failures"].as_array().unwrap().len(), 16);
    let size = first.stdout.len();
    let exact = invoke_args(&["sketch-review", &size.to_string()], input.as_bytes());
    assert_eq!(first.stdout, exact.stdout);
    let extra = format!("{input}\n---\nm x\nreturn 0");
    for (source, budget, code) in [
        (input.as_str(), size - 1, 1),
        (extra.as_str(), 16384, 1),
        (&input, 0, 2),
    ] {
        let out = invoke_args(&["sketch-review", &budget.to_string()], source.as_bytes());
        assert_eq!(out.status.code(), Some(code));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn concise_review_is_bounded_and_matches_the_json_diagnostic() {
    let source = "probe app\nfn clip(n:i64)->i64{n}\nreturn clop(22)\n---\ninvalid";
    let result = review(source, false);
    let offset = source.find("clop").unwrap();
    let row = &result["failures"][0];
    let expected = format!(
        "1@{offset}..{} {} {}\n2 expected a final return expression\n",
        offset + 8,
        row["code"].as_str().unwrap(),
        row["help"].as_str().unwrap().replace('\n', " ")
    );
    let run = |n: usize| {
        invoke_args(
            &["sketch-review", &n.to_string(), "--brief"],
            source.as_bytes(),
        )
    };
    let exact = run(expected.len());
    assert_eq!(exact.status.code(), Some(1));
    assert_eq!(exact.stdout, expected.as_bytes());
    assert!(exact.stderr.is_empty());
    let small = run(expected.len() - 1);
    assert_eq!(small.status.code(), Some(1));
    assert!(small.stdout.is_empty());
    let valid = invoke_args(&["sketch-review", "5", "--brief"], b"p app\nreturn 42");
    assert!(valid.status.success());
    assert_eq!(valid.stdout, b"ok 1\n");
    let unknown = invoke_args(&["sketch-review", "64", "--bogus"], b"p app\nreturn 42");
    assert_eq!(unknown.status.code(), Some(2));
    assert!(unknown.stdout.is_empty());
}
