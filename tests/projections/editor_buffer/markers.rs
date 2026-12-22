use super::{invoke_args, projection, site_digest};
use serde_json::json;

const SUGGEST: &[&str] = &["suggest-markers", "65536"];
const MAIN: &str = "@id(\"app.main\") fn main() -> i64 { 42 }\n";

fn source(n: usize) -> String {
    format!("module demo;\n{}{MAIN}", "# prose\n".repeat(n))
}

#[test]
fn markers_keep_the_general_edit_limit_and_compress_regular_runs() {
    for n in [1, 128, 129, 4096, 4097, 24000] {
        let input = source(n);
        let plan = projection(SUGGEST, &input);
        assert_eq!(plan["outcome"], "checked");
        assert_eq!(plan["count"], n);
        assert_eq!(plan["runs"], json!([[13, if n == 1 { 0 } else { 8 }, n]]));
        let result = input.replace("# prose", "// prose");
        assert_eq!(plan["candidate_sha256"], site_digest(&result));
        assert_eq!(
            projection(
                &[
                    "preview-markers",
                    &site_digest(&input),
                    &site_digest(&result)
                ],
                &input
            )["source"],
            result
        );
    }
    assert_eq!(
        projection(&["suggest", "65536"], &source(128))["edits"]
            .as_array()
            .unwrap()
            .len(),
        128
    );
    assert_eq!(
        projection(&["suggest", "65536"], &source(129))["outcome"],
        "limit"
    );
}

#[test]
fn markers_bound_the_complete_candidate_including_expansion() {
    // Alternating pitches force two edits per run.
    let mut input = format!("module demo;\n{}{MAIN}", "# a\n# bb\n".repeat(9000));
    input.push_str(&" ".repeat(262144 - 18000 - input.len()));
    let plan = projection(&["suggest-markers", "1048576"], &input);
    assert_eq!(plan["count"], 18000);
    assert_eq!(plan["runs"].as_array().unwrap().len(), 9000);
    assert_eq!(
        plan["candidate_sha256"],
        site_digest(&input.replace('#', "//"))
    );
    input.push(' ');
    assert_eq!(
        projection(SUGGEST, &input),
        json!({"status":"rejected","outcome":"unrepresentable","runs":[]})
    );
}

#[test]
fn markers_bind_unicode_tabs_and_crlf_to_original_byte_offsets() {
    let input =
        format!("module demo;\r\n// café 🙂\r\n\t# first\r\n# deuxième\r\n    # end\r\n{MAIN}");
    let starts: Vec<_> = input.match_indices('#').map(|(i, _)| i).collect();
    let plan = projection(SUGGEST, &input);
    assert_eq!(
        plan["runs"],
        json!([[starts[0], starts[1] - starts[0], 2], [starts[2], 0, 1]])
    );
    assert_eq!(
        plan["candidate_sha256"],
        site_digest(&input.replace('#', "//"))
    );
    let out = invoke_args(SUGGEST, input.as_bytes());
    let budget = out.stdout.len();
    assert_eq!(
        invoke_args(&["suggest-markers", &budget.to_string()], input.as_bytes()).stdout,
        out.stdout
    );
    let small = invoke_args(
        &["suggest-markers", &(budget - 1).to_string()],
        input.as_bytes(),
    );
    assert_eq!(small.status.code(), Some(1));
    assert!(small.stdout.is_empty());
}

#[test]
fn markers_refuse_inert_or_unrelated_changes_without_emitting_a_prefix() {
    let literal="module demo;\n@id(\"app.main\") fn main() -> i64 { let s = \"first\n# literal\nlast\"; 0 }\n";
    assert_eq!(projection(SUGGEST, literal)["outcome"], "unchanged");
    for bad in [
        literal.replace("module demo;", "module demo;\n# prose"),
        source(4).replace("42", "false"),
        source(4).replace("42", "decodeI32LE()"),
        source(4).replace("42", "let v: u8 = 2; 42"),
        source(4).replace("42", "42 # inline"),
        source(4).replace("# prose", "# let a = 1;"),
        source(4).replace("# prose", "# @id"),
    ] {
        let result = projection(SUGGEST, &bad);
        assert_eq!(
            result,
            json!({"status":"rejected","outcome":"unsupported","runs":[]}),
            "{bad}"
        );
        let stale = invoke_args(
            &["preview-markers", &site_digest(&bad), &site_digest("")],
            bad.as_bytes(),
        );
        assert_eq!(stale.status.code(), Some(1));
        assert!(stale.stdout.is_empty());
    }
}

#[test]
fn markers_refuse_stale_preview_and_invalid_wire_arguments() {
    let input = source(7);
    let before = site_digest(&input);
    let after = site_digest(&input.replace('#', "//"));
    for (a, b) in [(&before, &before), (&after, &after)] {
        let o = invoke_args(&["preview-markers", a, b], input.as_bytes());
        assert_eq!(o.status.code(), Some(1));
        assert!(o.stdout.is_empty());
    }
    for args in [
        &["preview-markers", "bad", "bad"][..],
        &["suggest-markers", "0"],
        &["suggest-markers", "1", "file"],
    ] {
        let o = invoke_args(args, input.as_bytes());
        assert_eq!(o.status.code(), Some(2));
        assert!(o.stdout.is_empty());
    }
    let too_large = invoke_args(SUGGEST, &vec![b' '; 262145]);
    assert_eq!(too_large.status.code(), Some(1));
    assert!(too_large.stdout.is_empty());
    let invalid = invoke_args(SUGGEST, &[0xff]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(invalid.stdout.is_empty());
}
