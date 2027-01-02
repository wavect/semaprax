//! Exercise the authored module directly, without generating a core file.
use super::*;

const TAIL: &str = r#"// Select the second input.
@id("inline.tail") fn view_tail(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    byte_range(b, 1usize, 3usize)
}"#;

fn authored() -> String {
    program(
        PREFIX,
        TAIL,
        r#"
    let first = view_prefix(left_view);
    // Keep both descriptors live.
    let second = view_tail(left_view, right_view);
    let again = view_prefix(second);
    code(first) * 1000000 + code(second) * 10000 + code(again) * 100 + code(first)
"#,
    )
}

#[test]
fn simultaneous_and_chained_views_run_as_written() {
    let source = authored();
    semaprax::check(&source, "views.spx").unwrap();
    super::super::default_prints(&source, 12_898_912, "");
}

#[test]
fn formatting_preserves_the_authored_helpers_and_checked_provenance() {
    let source = authored();
    let path = Path::new("views.spx");
    let (parsed, commented) = semaprax::parse_canonical(&source, path).unwrap();
    let canonical = format::canonical(&parsed);
    assert_eq!(
        semaprax::parse_canonical(&commented, path).unwrap().1,
        commented
    );
    for comment in [
        "// Select the second input.",
        "// Keep both descriptors live.",
    ] {
        assert_eq!(commented.matches(comment).count(), 1);
    }
    let graph: Value = serde_json::from_str(&graph::to_json(&parsed).unwrap()).unwrap();
    let views = &graph["inline_views"];
    assert_eq!(views["views"][0]["id"], "inline.prefix");
    assert_eq!(views["views"][0]["arity"], 1);
    assert_eq!(views["views"][1]["id"], "inline.tail");
    assert_eq!(views["views"][1]["arity"], 2);
    let calls = views["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 3);
    for call in calls {
        assert_eq!(call["caller"], "app.main");
        assert!(call["result"].is_string() && call["root"].is_string());
        assert!(call.get("span").is_none());
    }
    assert_eq!(calls[1]["helper"], "inline.tail");
    assert_eq!(calls[1]["input"], 1);
    assert_eq!(calls[1]["argument"], "right_view");
    assert_eq!(calls[2]["helper"], "inline.prefix");
    assert_eq!(calls[2]["argument"], "second");
    assert_eq!(calls[2]["range_steps"], 2);
    assert_ne!(calls[0]["root"], calls[1]["root"]);
    assert_eq!(calls[1]["root"], calls[2]["root"]);
    assert_ne!(calls[1]["result"], calls[2]["result"]);

    for rendered in [&canonical, &commented] {
        for fragment in [
            r#"@id("inline.prefix")"#,
            r#"@id("inline.tail")"#,
            "fn view_prefix(",
            "fn view_tail(",
            "view_tail(left_view, right_view)",
            "view_prefix(second)",
        ] {
            assert!(rendered.contains(fragment), "{fragment}\n{rendered}");
        }
        let checked = semaprax::check(rendered, path).unwrap();
        assert_eq!(format::canonical(&checked), canonical);
        let round_trip: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
        assert_eq!(&round_trip["inline_views"], views);
    }
}

#[test]
fn range_checks_use_the_length_of_the_previous_result() {
    // The original owner has three bytes, but the selected tail has only two.
    let source = edited(&authored(), "0usize, 2usize", "0usize, 3usize");
    semaprax::check(&source, "views.spx").unwrap();
    super::super::default_fails(
        &source,
        ["semaprax.byte-range.v1/2", "semaprax.byte-range.v1"],
        "semaprax.byte-range.v1 2",
    );
}
