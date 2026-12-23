//! Fused editor lint must agree with the standalone verdict and advisory routes.
use super::{check_input, edit_hash, json, TempDir, Value};
use serde_json::json;

const EDITOR: &[&str] = &["--session-json", "--editor-json"];
const VALID: &str = "// 🌿\r\nmodule advice;\r\n@id(\"advice.f\") fn f(x:i64)->i64\n    ensures true\n    ensures true\n{ 2 }\n@id(\"app.main\") fn main()->i64 { let _hint = 8; _hint + _hint }\n";

fn frame(source: &str) -> String {
    format!("{}\n", json!({"lintReview":source}))
}

fn session(input: &str, status: i32) -> Vec<Value> {
    let output = check_input(EDITOR, input.as_bytes());
    assert_eq!(output.status.code(), Some(status), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    assert!(output.stdout.ends_with(b"\n"));
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn check_batch_session_editor_lint_matches_both_projections_and_recovers() {
    let root = TempDir::new("editor-lint-parity");
    let file = root.join("probe.spx");
    let inputs = [
        VALID,
        "module ?",
        "module advice; @id(\"app.main\") fn main()->i64 { missing }",
        "module advice; fn f()->i64 { 2 } fn main()->i64 { f() }",
        VALID,
    ];
    let mut wire = String::new();
    for source in inputs {
        wire.push_str(&frame(source));
        wire.push_str(&format!("{}\n", json!([source])));
    }
    let frames = session(&wire, 1);
    assert_eq!(frames.len(), 2 * inputs.len());
    for (i, source) in inputs.iter().enumerate() {
        let fused = &frames[i * 2];
        let verdict = &frames[i * 2 + 1];
        assert_eq!(fused.as_object().unwrap().len(), 4);
        assert_eq!(fused["schema"], "semaprax.editor-lint.v1");
        assert_eq!(
            fused["request"],
            edit_hash(frame(source).trim_end_matches('\n'))
        );
        assert_eq!(verdict["schema"], "semaprax.check-verdict.v1");
        assert_eq!(fused["items"], verdict["items"]);
        if matches!(i, 1 | 2) {
            assert_eq!(fused["items"][0][0], 1);
            assert!(fused["review"].is_null());
        } else {
            assert_eq!(fused["items"][0][0], 0);
            std::fs::write(&file, source).unwrap();
            let review = json(
                &[
                    "check",
                    file.to_str().unwrap(),
                    "--lint",
                    "--review",
                    "--json",
                ],
                0,
            );
            assert_eq!(fused["review"], review);
            assert_eq!(review["source"], edit_hash(source));
            assert_eq!(review["complete"], i != 3);
            assert_eq!(
                review["compiler_warnings"],
                fused["items"][0].as_array().unwrap().len() - 1
            );
        }
    }
    assert_eq!(frames[0], frames[8]);
    assert_eq!(frames[0]["review"]["counts"]["SPX-LINT009"], 2);
}

#[test]
fn check_batch_session_editor_lint_binds_exact_json_and_exact_source() {
    let normal = frame(VALID);
    let spaced = format!("  {}  \n", normal.trim_end());
    let escaped = normal.replace('🌿', r"\ud83c\udf3f");
    let moved = frame(&format!("// moved\n{VALID}"));
    let frames = session(&format!("{normal}{spaced}{escaped}{moved}"), 0);
    assert_eq!(frames.len(), 4);
    for (row, request) in frames.iter().zip([normal, spaced, escaped, moved]) {
        assert_eq!(
            row["request"],
            edit_hash(request.strip_suffix('\n').unwrap())
        );
    }
    for i in [1, 2] {
        assert_ne!(frames[0]["request"], frames[i]["request"]);
        assert_eq!(frames[0]["review"], frames[i]["review"]);
    }
    assert_ne!(frames[0]["review"]["source"], frames[3]["review"]["source"]);
    assert_eq!(frames[0]["review"]["counts"], frames[3]["review"]["counts"]);
}

#[test]
fn check_batch_session_editor_lint_advisory_limit_is_not_a_source_error() {
    let repeated = |n| {
        frame(&format!(
            "module advice; @id(\"app.main\") fn main()->i64 {{\n{}0\n}}\n",
            "    1;\n".repeat(n)
        ))
    };
    let frames = session(&(repeated(256) + &repeated(257) + &frame(VALID)), 0);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["review"]["total"], 256);
    assert_eq!(frames[1]["items"][0][0], 0);
    assert!(frames[1].get("review").unwrap().is_null());
    assert!(frames[2]["review"].is_object());
}

#[test]
fn check_batch_session_editor_lint_rejects_bad_envelopes_and_excess_input() {
    for flags in [
        &["--session-json"][..],
        &["--session-json", "--verdict-json"][..],
    ] {
        let output = check_input(flags, frame(VALID).as_bytes());
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    for bad in [
        r#"{"lintReview":"x","lintReview":"x"}"#,
        r#"{"lintReview":"x","symbols":"x"}"#,
        r#"{"lintReview":["x"]}"#,
        r#"{"lintReview":null}"#,
    ] {
        let output = check_input(EDITOR, format!("{bad}\n").as_bytes());
        assert_eq!(output.status.code(), Some(2), "{bad}");
        assert!(output.stdout.is_empty());
    }
    let excess = frame(&" ".repeat((256 << 10) + 1));
    let out = check_input(EDITOR, excess.as_bytes());
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());

    let single = frame("module ?");
    let out = check_input(EDITOR, single.repeat(65).as_bytes());
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        out.stdout,
        check_input(EDITOR, single.as_bytes()).stdout.repeat(64)
    );
    let source = "module a; @id(\"app.main\") fn main()->i64 {0}";
    let batch = format!("{}\n", json!(vec![source; 32]));
    let out = check_input(EDITOR, (batch.repeat(4) + &single).as_bytes());
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        out.stdout,
        check_input(EDITOR, batch.as_bytes()).stdout.repeat(4)
    );
}
