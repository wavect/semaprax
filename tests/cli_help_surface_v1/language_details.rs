//! Actual CLI projection keeps each complete old subsection and fails exact misses.
use super::*;
const ORIGINAL: &[(&str, &str)] = &[
    ("records", include_str!("language_details/records.md")),
    ("io", include_str!("language_details/io.md")),
    ("boxes", include_str!("language_details/boxes.md")),
    (
        "record-traversal",
        include_str!("language_details/record-traversal.md"),
    ),
    (
        "field-views",
        include_str!("language_details/field-views.md"),
    ),
    ("imports", include_str!("language_details/imports.md")),
    ("loops", include_str!("language_details/loops.md")),
    ("numeric", include_str!("language_details/numeric.md")),
    ("commands", include_str!("language_details/commands.md")),
    (
        "test-inputs",
        include_str!("language_details/test-inputs.md"),
    ),
];
#[test]
fn exact_language_details_preserve_all_complete_original_cli_sections() {
    for (slug, expected) in ORIGINAL {
        let query = format!("detail:{slug}");
        let output = help_output(&["help", "language", &query]);
        assert!(output.status.success(), "{query}: {output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout, expected.as_bytes());
        assert!(output.stdout.len() <= 2_048);
    }
    for query in [
        "detail:",
        "detail:Records",
        "detail:record",
        "detail:records:0",
        "detail:all",
        "detail:topics",
    ] {
        let output = help_output(&["help", "language", query]);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}
#[test]
fn bounded_topics_name_exact_single_detail_queries_and_keep_full_reference() {
    for (topic, slugs) in [
        ("control-flow", &["loops"][..]),
        ("records", &["records", "imports"][..]),
        ("strings", &["io"][..]),
        ("builtins", &["boxes", "numeric"][..]),
        ("cli", &["commands", "test-inputs"][..]),
        ("lists", &["record-traversal"][..]),
        ("projects", &["field-views"][..]),
    ] {
        let output = help_output(&["help", "language", topic]);
        assert!(output.status.success() && output.stderr.is_empty());
        let source = String::from_utf8(output.stdout).unwrap();
        assert!(source.len() <= 5_000);
        for slug in slugs {
            assert!(source.contains(&format!("help language detail:{slug}")));
        }
    }
    let output = help_output(&["help", "language", "all"]);
    assert!(output.status.success() && output.stderr.is_empty());
    let reference = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/AGENT-QUICK-REFERENCE.md"),
    )
    .unwrap();
    assert_eq!(output.stdout, reference);
    // The full reference shares link definitions between sections. Expand
    // the three command links before matching the standalone detail bytes.
    let mut expanded = String::from_utf8(reference).unwrap();
    for label in ["v26", "v28", "native-tests"] {
        let prefix = format!("[{label}]: ");
        let mut urls = expanded
            .lines()
            .filter_map(|line| line.strip_prefix(&prefix));
        let url = urls.next().unwrap();
        assert!(urls.next().is_none());
        expanded = expanded.replace(&format!("][{label}]"), &format!("]({url})"));
    }
    for (slug, expected) in ORIGINAL {
        assert!(expanded.contains(expected), "{slug}");
    }
}
