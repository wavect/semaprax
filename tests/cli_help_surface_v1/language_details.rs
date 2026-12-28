//! Actual CLI projection keeps each complete old subsection and fails exact misses.
use super::*;
const ORIGINAL: &[(&str, &str)] = &[
    (
        "records",
        include_str!("language_details/records-current.md"),
    ),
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
    (
        "commands",
        include_str!("language_details/commands-current.md"),
    ),
    (
        "test-inputs",
        include_str!("language_details/test-inputs-current.md"),
    ),
    ("exits", include_str!("language_details/exits.md")),
    ("outcomes", include_str!("language_details/outcomes.md")),
    (
        "value-examples",
        include_str!("language_details/value-examples.md"),
    ),
    (
        "command-checks",
        include_str!("language_details/command-checks.md"),
    ),
    (
        "record-operations",
        include_str!("language_details/record-operations.md"),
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
        ("module", &["exits"][..]),
        ("control-flow", &["loops"][..]),
        ("records", &["records", "imports", "outcomes"][..]),
        ("strings", &["io"][..]),
        ("builtins", &["boxes", "numeric", "value-examples"][..]),
        ("cli", &["commands", "test-inputs", "command-checks"][..]),
        ("lists", &["record-traversal"][..]),
        ("projects", &["field-views", "record-operations"][..]),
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
    // Current detail cards appear verbatim too, with their links inline.
    for (slug, expected) in ORIGINAL {
        assert!(
            std::str::from_utf8(&output.stdout)
                .unwrap()
                .contains(expected),
            "{slug}"
        );
    }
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

#[test]
fn current_details_preserve_the_frozen_sections_except_for_exact_profile_corrections() {
    for (prior, current, old, new) in [
        (include_str!("language_details/records.md"), include_str!("language_details/records-current.md"), "resource/view/class and invariant-bearing String records are `SPX-T309`;", "resource/view/class and most invariant-bearing String records are `SPX-T309`;"),
        (include_str!("language_details/commands.md"), include_str!("language_details/commands-current.md"), "Web/Wasm/npm and interpretation refuse; test with `semaprax test . --target\nnative`.", "V26 also builds Web, Wasm and npm packages with\n`matrix = [\"native64\", \"wasm32\"]`. Test with `semaprax test . --target native`.\nFor cases with declared inputs see `help language detail:test-inputs`."),
        (include_str!("language_details/test-inputs.md"), include_str!("language_details/test-inputs-current.md"), "texts are more answers, one run each. Interpreter only:", "answers run in combinations, up to 64 per test.\nFor a single-file test using `clock.read`, add `@given_clock(\"123\")` for one\nfixed Unix time in milliseconds. Use the interpreter or native target.\nInterpreter only:"),
    ] {
        assert_eq!(prior.matches(old).count(), 1);
        assert_eq!(current.matches(new).count(), 1);
        assert_eq!(current.replacen(new, old, 1), prior);
    }
}
