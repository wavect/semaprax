//! Wrappers that range over another helper's result keep every step (#4195).
use super::*;
use serde_json::json;

/// `view_top` selects its second input through two swaps and three ranges.
const HELPERS: &str = r#"
@id("inline.top")
fn view_top(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    byte_range(view_middle(b, a), 1usize, 2usize)
}
@id("inline.middle")
fn view_middle(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    byte_range(view_inner(y, x), 1usize, 3usize)
}
@id("inline.inner")
fn view_inner(first: borrow Slice<u8>, last: borrow Slice<u8>) -> Slice<u8> {
    byte_range(last, 0usize, 3usize)
}
@id("inline.forward")
fn view_forward(z: borrow Slice<u8>) -> Slice<u8> {
    view_top(z, z)
}
@id("inline.alias")
fn view_alias(v: borrow Slice<u8>) -> Slice<u8> {
    v
}
@id("inline.over_alias")
fn view_over_alias(w: borrow Slice<u8>) -> Slice<u8> {
    byte_range(view_alias(w), 1usize, 3usize)
}"#;
const CALL: &str = "let part = view_top(left_view, right_view);";

#[test]
fn nested_ranges_keep_their_order_and_origin_in_the_graph_and_on_each_engine() {
    let source = program(
        HELPERS,
        "",
        r#"
    let top = view_top(left_view, right_view);
    let middle = view_middle(left_view, right_view);
    let forward = view_forward(left_view);
    let aliased = view_over_alias(right_view);
    let sized = byte_len(top) == 1usize && byte_len(middle) == 2usize;
    let seen = code(middle) * 1000 + digit(forward, 0usize) * 100;
    let moved = take(left);
    let total = digit(top, 0usize) * 100000 + seen + code(aliased);
    if sized { total + moved } else { 0 }
"#,
    );
    let path = Path::new("ranges.spx");
    let checked = semaprax::check(&source, path).unwrap();
    let canonical = format::canonical(&checked);
    for tail in [
        "byte_range(view_middle(b, a), 1usize, 2usize)",
        "byte_range(view_inner(y, x), 1usize, 3usize)",
        "byte_range(view_alias(w), 1usize, 3usize)",
    ] {
        assert!(canonical.contains(tail), "{canonical}");
    }
    let round_trip = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&round_trip), canonical);
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    let reformatted: Value = serde_json::from_str(&graph::to_json(&round_trip).unwrap()).unwrap();
    let views = &graph["inline_views"];
    assert_eq!(reformatted["inline_views"], *views);

    // Whole rows, so `ranges` replaces `range` only beyond one step.
    let rows = views["views"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for (name, arity, input, key, steps) in [
        ("top", 2, 1, "ranges", json!([[0, 3], [1, 3], [1, 2]])),
        ("middle", 2, 0, "ranges", json!([[0, 3], [1, 3]])),
        ("inner", 2, 1, "range", json!([0, 3])),
        ("forward", 1, 0, "ranges", json!([[0, 3], [1, 3], [1, 2]])),
        ("alias", 1, 0, "range", Value::Null),
        ("over_alias", 1, 0, "range", json!([1, 3])),
    ] {
        let mut expected = json!({
            "id": format!("inline.{name}"), "name": format!("view_{name}"),
            "arity": arity, "input": input
        });
        expected[key] = steps;
        assert!(rows.contains(&expected), "{expected}\n{views}");
    }

    let calls = views["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 4);
    for (call, (argument, steps)) in calls.iter().zip([
        ("right_view", 3),
        ("left_view", 2),
        ("left_view", 3),
        ("right_view", 1),
    ]) {
        assert_eq!(call["argument"], argument, "{call}");
        assert_eq!(call["range_steps"], steps, "{call}");
    }
    assert_eq!(calls[0]["root"], calls[3]["root"]);
    assert_eq!(calls[1]["root"], calls[2]["root"]);
    assert_ne!(calls[0]["root"], calls[1]["root"]);

    // The executable core performs all nine checks instead of merging them.
    let expansion = expand(&source, path).unwrap();
    let report: Value = serde_json::from_str(&expansion.report).unwrap();
    assert_eq!(report["views"], views["views"]);
    assert_eq!(
        expansion.source.matches("byte_range(").count(),
        9,
        "{}",
        expansion.source
    );
    super::super::default_prints(&source, 923_389, "");
}

fn bounded(inner: (usize, usize), outer: (usize, usize)) -> String {
    let helpers = format!(
        r#"@id("inline.inner") fn view_inner(a: borrow Slice<u8>) -> Slice<u8> {{
    byte_range(a, {}usize, {}usize)
}}
@id("inline.outer") fn view_outer(b: borrow Slice<u8>) -> Slice<u8> {{
    byte_range(view_inner(b), {}usize, {}usize)
}}"#,
        inner.0, inner.1, outer.0, outer.1
    );
    program(
        &helpers,
        "",
        "let part = view_outer(right_view); i64_from_usize(byte_len(part)) + 7",
    )
}

#[test]
fn each_bound_is_checked_against_the_preceding_view_in_order() {
    for (inner, outer, code) in [
        // The combined range 1..3 fits the three-byte owner. The inner does not.
        ((0, 4), (1, 3), 2),
        // The outer end fits the owner but not the two-byte inner view.
        ((1, 3), (1, 3), 2),
        // Both steps are invalid in different ways, so the inner one decides.
        ((2, 1), (0, 9), 1),
        ((0, 4), (2, 1), 2),
    ] {
        let source = bounded(inner, outer);
        semaprax::check(&source, "ranges.spx").unwrap();
        super::super::default_fails(
            &source,
            [
                &format!("semaprax.byte-range.v1/{code}"),
                "semaprax.byte-range.v1",
            ],
            &format!("semaprax.byte-range.v1 {code}"),
        );
    }
    // An empty view at the end of its parent is valid at either step.
    super::super::default_prints(&bounded((3, 3), (0, 0)), 7, "");
}

/// Sixteen steps and a facade that forwards all of them without adding one.
fn sixteen_steps() -> String {
    let mut helpers = String::new();
    for step in 1..=16 {
        let input = if step == 1 {
            "v".to_owned()
        } else {
            format!("view_s{}(v)", step - 1)
        };
        helpers.push_str(&format!(
            "@id(\"inline.s{step}\") fn view_s{step}(v: borrow Slice<u8>) -> Slice<u8> {{ byte_range({input}, 0usize, 3usize) }}\n"
        ));
    }
    helpers.push_str(
        "@id(\"inline.facade\") fn view_facade(v: borrow Slice<u8>) -> Slice<u8> { view_s16(v) }\n",
    );
    helpers
}

#[test]
fn a_helper_has_at_most_sixteen_steps_including_forwarded_ones() {
    let body = "let part = view_facade(right_view); code(part)";
    let source = program(&sixteen_steps(), "", body);
    let checked = semaprax::check(&source, "ranges.spx").unwrap();
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    assert_eq!(graph["inline_views"]["calls"][0]["range_steps"], 16);
    super::super::default_prints(&source, 78, "");

    // Neither new helper is called. `view_after` sorts first and has 18 steps,
    // but the diagnostic belongs to the helper that adds the seventeenth.
    let excess = "@id(\"inline.excess\") fn view_excess(v: borrow Slice<u8>) -> Slice<u8> { byte_range(view_facade(v), 0usize, 3usize) }";
    let after = "@id(\"inline.after\") fn view_after(v: borrow Slice<u8>) -> Slice<u8> { byte_range(view_excess(v), 0usize, 3usize) }";
    let source = program(&sixteen_steps(), &format!("{after}\n{excess}"), body);
    assert_eq!(refused(&source), ["SPX-Y107"]);
    let Err(errors) = semaprax::check(&source, "ranges.spx") else {
        panic!("accepted seventeen steps in {source}");
    };
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].code, "SPX-Y107");
    let span = errors[0].span.expect("primary span");
    let start = source.find(excess).unwrap();
    assert!(
        start <= span.start && span.end <= start + excess.len(),
        "{errors:?}"
    );
}

#[test]
fn a_range_admits_only_a_helper_call_on_named_inputs_even_when_unused() {
    let source = program(
        HELPERS,
        "",
        "let part = view_over_alias(right_view); code(part)",
    );
    semaprax::check(&source, "ranges.spx").unwrap();
    for (from, to) in [
        ("view_inner(y, x)", "view_top(y, x)"),
        ("view_inner(y, x)", "view_unknown(y, x)"),
        ("view_inner(y, x)", "view_inner(y)"),
        ("view_inner(y, x)", "view_inner(unknown, x)"),
        ("view_inner(y, x)", "byte_range(x, 0usize, 3usize)"),
        (
            "view_inner(y, x)",
            "view_inner(byte_range(y, 0usize, 1usize), x)",
        ),
        ("view_inner(y, x)", "view_inner(view_alias(y), x)"),
        ("1usize, 2usize", "1usize, byte_len(b)"),
    ] {
        let invalid = edited(&source, from, to);
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{to}");
    }
}

#[test]
fn nested_ranges_hold_only_the_selected_loan_until_the_last_read() {
    let admitted = format!("{CALL}\nlet moved = take(left);\nmoved + digit(part, 0usize)");
    semaprax::check(&program(HELPERS, "", &admitted), "ranges.spx").unwrap();

    // The discarded input must still be live at the call.
    let expired = format!("let moved = take(left);\n{CALL}\nmoved + digit(part, 0usize)");
    let codes = refused(&program(HELPERS, "", &expired));
    assert!(codes.contains(&"SPX-T265"), "{codes:?}");

    let stale = format!("{CALL}\nlet moved = take(right);\nmoved + digit(part, 0usize)");
    let source = program(HELPERS, "", &stale);
    let Err(errors) = semaprax::check(&source, "ranges.spx") else {
        panic!("accepted a stale loan in {source}");
    };
    let call = source.find(CALL).unwrap();
    let conflicts: Vec<_> = errors.iter().filter(|e| e.code == "SPX-T265").collect();
    assert!(!conflicts.is_empty(), "{errors:?}");
    for error in conflicts {
        let mut related = 0;
        for live in error.shown_related() {
            assert!(
                call <= live.span.start && live.span.end <= call + CALL.len(),
                "{error:?}"
            );
            related += 1;
        }
        assert!(related > 0, "{error:?}");
    }
}

#[test]
fn cumulative_depth_survives_aliases_and_points_at_the_first_excess() {
    // At 64 the next alias is free, while another application is not.
    for composed in [false, true] {
        let helpers = if composed {
            sixteen_steps()
        } else {
            String::new()
        };
        let calls = if composed { 4 } else { 64 };
        let mut body = String::new();
        let mut previous = "right_view".to_owned();
        for index in 0..calls {
            let advance = if composed {
                format!("view_facade({previous})")
            } else {
                format!("byte_range({previous}, 0usize, 3usize)")
            };
            body.push_str(&format!("    let step_{index} = {advance};\n"));
            previous = format!("step_{index}");
        }
        body.push_str(&format!("    let alias = {previous};\n"));
        // Use a parameter root. An owning caller has an independent limit
        // on the cleanup work of many successive fallible operations.
        let module = |tail: &str| {
            format!(
                r#"module test.depth;
{helpers}
@id("depth.probe") fn probe(right_view: borrow Slice<u8>) -> usize {{
{body}
    {tail}
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
            )
        };
        let accepted = module("byte_len(alias)");
        let checked = semaprax::check(&accepted, "depth.spx").unwrap();
        let resolved = semaprax::hir::resolve(&checked).unwrap();
        semaprax::hir::validate(&resolved).unwrap();
        for change in 0..3 {
            let mut forged = resolved.clone();
            let plan = &mut forged
                .functions
                .iter_mut()
                .find(|f| f.id.as_str() == "depth.probe")
                .unwrap()
                .cleanup_plan;
            assert_eq!(plan.status_sources.len(), 64);
            match change {
                0 => plan.status_sources.swap(12, 13),
                1 => plan.edges[24].to = plan.edges[25].to,
                _ => plan.exits[12].continuation = plan.exits[13].continuation.clone(),
            }
            assert!(
                semaprax::hir::validate(&forged).is_err(),
                "accepted change {change}"
            );
        }

        let excess = if composed {
            "view_s1(alias)"
        } else {
            "byte_range(alias, 0usize, 3usize)"
        };
        let invalid = module(&format!("let extra = {excess};\n    byte_len(extra)"));
        // The source-only API resolves projected helpers immediately.
        // For ordinary named ranges the shared limit belongs to HIR.
        let parsed = parse(&invalid, Path::new("depth.spx")).unwrap();
        let Err(errors) = semaprax::hir::resolve(&parsed) else {
            panic!("resolved 65 range steps (composed={composed})");
        };
        if composed {
            let Err(source_errors) = semaprax::check(&invalid, "depth.spx") else {
                panic!("projected a helper exceeding the limit");
            };
            assert_eq!(source_errors[0].span, errors[0].span);
            assert_eq!(source_errors[0].code, errors[0].code);
        }
        assert_eq!(errors.len(), 1, "{errors:?}");
        let error = &errors[0];
        assert_eq!(error.code, "SPX-H006");
        assert!(error.message.contains("64 range steps"), "{error:?}");
        assert!(!error.message.contains("spx_view_"));
        let span = error
            .span
            .expect("the first excess range has an authored span");
        assert_eq!(&invalid[span.start..span.end], excess);
    }
}
