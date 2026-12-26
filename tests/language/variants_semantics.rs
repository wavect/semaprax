use std::path::Path;

use semaprax::{format, graph, parse, verify};

const VARIANTS: &str = r#"
module test.variants;

@id("test.choice")
variant Choice {
    @id("test.choice.none")
    None,
    @id("test.choice.number")
    Number {
        @id("test.choice.number.value")
        value: i64,
    },
    @id("test.choice.flag")
    Flag {
        @id("test.choice.flag.value")
        value: bool,
    },
}

@id("test.choose")
fn choose(choice: Choice) -> i64 {
    match choice {
        Choice::Number { value: number } => number,
        Choice::Flag { value } => if value { 1 } else { 0 },
        Choice::None {} => 0,
    }
}

@id("app.main")
fn main() -> i64 {
    choose(Choice::Number { value: 42 })
}
"#;

fn codes(source: &str) -> Vec<&'static str> {
    let program = parse(source, Path::new("variants-semantics.spx")).unwrap();
    verify::verify(&program)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn variants_and_exhaustive_match_have_a_canonical_human_projection() {
    let program = parse(VARIANTS, Path::new("variants.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("variants-canonical.spx")).unwrap();
    assert!(verify::verify(&reparsed).is_empty());
    assert_eq!(canonical, format::canonical(&reparsed));
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    assert!(canonical.contains("variant Choice {"));
    assert!(canonical.contains("Choice::Number { value: 42 }"));
    assert!(canonical.contains("Choice::Number { value: number } => number,"));
    assert!(canonical.contains("Choice::None {} => 0,"));
}

#[test]
fn wildcard_is_an_explicit_final_exhaustive_fallback() {
    let source = VARIANTS.replace(
        "Choice::Flag { value } => if value { 1 } else { 0 },\n        Choice::None {} => 0,",
        "_ => 0,",
    );
    assert!(codes(&source).is_empty());
}

#[test]
fn construction_diagnostics_preserve_authored_then_declaration_order() {
    let source = r#"
module test.variant_constructor_errors;
@id("test.payload")
variant Payload {
    @id("test.payload.item")
    Item {
        @id("test.payload.item.value") value: i64,
        @id("test.payload.item.flag") flag: bool,
    },
}
@id("app.main")
fn main() -> i64 {
    let value = Payload::Item { missing: 1, value: true, value: 2 };
    match value { _ => 0, }
}
"#;
    assert_eq!(
        codes(source),
        ["SPX-T212", "SPX-T215", "SPX-T212", "SPX-T213"]
    );
}

#[test]
fn empty_variants_and_non_scalar_payloads_are_rejected() {
    // `Record` here carries an owned `string`, so it is outside Copy
    // Aggregate Variant Payload v1 (`is_admitted_copy_aggregate_variant_field`
    // requires the referenced record need no drop at all); it stays a
    // negative control distinct from `copy_aggregate_variant_payload_...`
    // below, which admits the all-Copy-scalar shape this test used to reject.
    let source = r#"
module test.variant_shape_errors;
@id("test.record")
record Record { @id("test.record.value") value: string, }
@id("test.empty")
variant Empty {}
@id("test.invalid")
variant Invalid {
    @id("test.invalid.record") RecordCase {
        @id("test.invalid.record.value") value: Record,
    },
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    assert_eq!(codes(source), ["SPX-T215", "SPX-T215"]);
}

#[test]
fn direct_monomorphic_string_variant_payload_is_admitted() {
    // Pass both cases to an owned parameter so the graph contains the
    // conditional liveness inventory and its actual cleanup action.
    let source = r#"
module test.variant_string_payload;
@id("test.payload")
variant Payload {
    @id("test.payload.text")
    Text { @id("test.payload.text.value") value: string, },
    @id("test.payload.empty") Empty,
}
@id("test.consume")
fn consume(value: own Payload) -> i64 { 7 }
@id("app.main")
fn main() -> i64 {
    consume(Payload::Text { value: "text" }) + consume(Payload::Empty {})
}
"#;
    let program = parse(source, Path::new("variant-string-payload.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let graph: serde_json::Value =
        serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let consume = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "test.consume")
        .unwrap();
    let plan = &consume["cleanup"];
    let entries = plan["entry_state"]["conditional_owned_parameters"].as_array();
    let Some([entry]) = entries.map(Vec::as_slice) else {
        panic!("expected one owned variant parameter");
    };
    assert_eq!(entry["variant"], "test.payload");
    let storage = serde_json::json!({"kind": "value", "value": consume["params"][0]["id"]});
    assert_eq!(entry["storage"], storage);
    let cases = entry["cases"].as_array().unwrap();
    let text = cases
        .iter()
        .find(|case| case["case"] == "test.payload.text")
        .unwrap();
    let [leaf] = text["live_places"].as_array().unwrap().as_slice() else {
        panic!("expected one live String payload");
    };
    assert_eq!(leaf["storage"], storage);
    assert_eq!(
        leaf["projections"],
        serde_json::json!(["test.payload.text", "test.payload.text.value"])
    );
    let empty = cases
        .iter()
        .find(|case| case["case"] == "test.payload.empty")
        .unwrap();
    assert!(empty["live_places"].as_array().unwrap().is_empty());

    let finalizers = plan["exits"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|exit| exit["finalize_in_order"].as_array().unwrap())
        .collect::<Vec<_>>();
    let [action] = finalizers.as_slice() else {
        panic!("expected one guarded String finalizer");
    };
    assert_eq!(action["lifecycle_id"], "core.string.drop");
    assert_eq!(&action["source"], leaf);
    assert_eq!(action["active_case"]["storage"], storage);
    assert_eq!(action["active_case"]["variant"], "test.payload");
    assert_eq!(action["active_case"]["case"], "test.payload.text");
}

#[test]
fn copy_aggregate_variant_payload_is_admitted_and_round_trips_canonically() {
    // Copy Aggregate Variant Payload v1: a direct, monomorphic, drop-free
    // nested `record` widens Copy Variants v1 (`SPX-T215`) alongside the
    // pre-existing admitted Copy scalar and in-scope type parameter. The
    // record has only Copy-scalar fields, so the variant stays Copy end to
    // end: no cleanup-plan leaf, no `own`/`borrow` match mode.
    let source = r#"
module test.variant_copy_aggregate;
@id("test.inner")
record Inner {
    @id("test.inner.x") x: i64,
    @id("test.inner.flag") flag: bool,
}
@id("test.payload")
variant Payload {
    @id("test.payload.wrapped")
    Wrapped {
        @id("test.payload.wrapped.value") value: Inner,
    },
    @id("test.payload.plain")
    Plain {
        @id("test.payload.plain.value") value: i64,
    },
}
@id("app.main")
fn main() -> i64 {
    match Payload::Wrapped { value: Inner { x: 7, flag: true } } {
        Payload::Wrapped { value } => if value.flag { value.x } else { 0 },
        Payload::Plain { value } => value,
    }
}
"#;
    assert!(codes(source).is_empty());
    let program = parse(source, Path::new("variant-copy-aggregate.spx")).unwrap();
    let canonical = format::canonical(&program);
    let reparsed = parse(
        &canonical,
        Path::new("variant-copy-aggregate-canonical.spx"),
    )
    .unwrap();
    assert!(verify::verify(&reparsed).is_empty());
    assert_eq!(canonical, format::canonical(&reparsed));
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
    assert!(canonical.contains("value: Inner,"));
}

#[test]
fn copy_aggregate_variant_payload_rejects_a_nested_owned_leaf() {
    // A nested record that itself reaches an owned `Bytes` field stays
    // outside Copy Aggregate Variant Payload v1 (it needs drop), so the
    // pre-existing nested-owned-Bytes guard (`SPX-T268`) and `SPX-T215` both
    // still fire, distinguishing "drop-free nested record" from "any nested
    // record".
    let source = r#"
module test.variant_copy_aggregate_owned_leaf;
@id("test.inner")
record Inner {
    @id("test.inner.data") data: Bytes,
}
@id("test.payload")
variant Payload {
    @id("test.payload.wrapped")
    Wrapped {
        @id("test.payload.wrapped.value") value: Inner,
    },
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let program = parse(source, Path::new("variant-copy-aggregate-owned-leaf.spx")).unwrap();
    let codes = verify::verify(&program)
        .into_iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| diagnostic.code)
        .collect::<Vec<_>>();
    assert!(codes.contains(&"SPX-T215"), "{codes:?}");
    assert!(codes.contains(&"SPX-T268"), "{codes:?}");
}

#[test]
fn copy_aggregate_variant_payload_rejects_a_class_and_a_generic_instance() {
    // Class Inheritance v1 upcast slicing has no meaning inside a Copy tagged
    // union, and a generic-argument instance is outside the monomorphic
    // profile this widening deliberately keeps narrow.
    let class_source = r#"
module test.variant_copy_aggregate_class;
@id("test.inner")
class Inner { @id("test.inner.x") x: i64, }
@id("test.payload")
variant Payload {
    @id("test.payload.wrapped")
    Wrapped { @id("test.payload.wrapped.value") value: Inner, },
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    assert_eq!(codes(class_source), ["SPX-T215"]);

    let generic_source = r#"
module test.variant_copy_aggregate_generic;
@id("test.inner")
record Inner<T> { @id("test.inner.x") x: T, }
@id("test.payload")
variant Payload {
    @id("test.payload.wrapped")
    Wrapped { @id("test.payload.wrapped.value") value: Inner<i64>, },
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    assert_eq!(codes(generic_source), ["SPX-T215"]);
}

#[test]
fn match_reports_a_deterministic_first_missing_witness() {
    let source = VARIANTS.replace(
        "        Choice::Flag { value } => if value { 1 } else { 0 },\n        Choice::None {} => 0,\n",
        "",
    );
    let program = parse(&source, Path::new("missing-case.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    let missing = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "SPX-M101")
        .unwrap();
    assert_eq!(
        missing.message,
        "non-exhaustive match; missing case `Choice::None {}`"
    );
    let help = missing.help.as_deref().unwrap();
    assert_eq!(
        help,
        "missing patterns: `Choice::None {}`, `Choice::Flag { value: arg1 }`"
    );
    let patterns = help.split('`').skip(1).step_by(2).collect::<Vec<_>>();
    let repaired = source.replace(
        "=> number,",
        &format!(
            "=> number, {} => 0, {} => if arg1 {{ 1 }} else {{ 0 }},",
            patterns[0], patterns[1]
        ),
    );
    let program = parse(&repaired, Path::new("repaired.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("canonical.spx")).unwrap();
    assert!(verify::verify(&reparsed).is_empty());
    assert_eq!(canonical, format::canonical(&reparsed));
    assert_eq!(graph::revision(&program), graph::revision(&reparsed));
}

#[test]
fn duplicate_and_post_wildcard_arms_are_unreachable() {
    let duplicate = VARIANTS.replace(
        "        Choice::Flag { value } => if value { 1 } else { 0 },",
        "        Choice::Number { value } => value,\n        Choice::Flag { value } => if value { 1 } else { 0 },",
    );
    assert_eq!(codes(&duplicate), ["SPX-M102"]);

    let post_wildcard = VARIANTS.replace(
        "        Choice::Number { value: number } => number,",
        "        _ => 0,\n        Choice::Number { value: number } => number,",
    );
    assert_eq!(codes(&post_wildcard), ["SPX-M102", "SPX-M102", "SPX-M102"]);
}

#[test]
fn patterns_and_arm_results_are_checked_independently() {
    let incompatible = VARIANTS.replace(
        "        Choice::Number { value: number } => number,",
        "        Other::Number { value: number } => number,",
    );
    // The refused arm supplies no payload binding; its independent missing
    // case remains an exhaustiveness error. The complete prior verdict is
    // retained by source_verify::recovery_tests against the saved receiver.
    assert_eq!(codes(&incompatible), ["SPX-M103", "SPX-M101"]);

    let fields = VARIANTS.replace(
        "Choice::Number { value: number } => number,",
        "Choice::Number { missing, value: number } => number,",
    );
    assert_eq!(codes(&fields), ["SPX-M104"]);

    let arm_type = VARIANTS.replace("Choice::None {} => 0,", "Choice::None {} => false,");
    assert_eq!(codes(&arm_type), ["SPX-T216"]);
}

#[test]
fn malformed_qualification_and_match_arrows_are_parser_errors() {
    let bad_constructor = VARIANTS.replace(
        "Choice::Number { value: 42 }",
        "Choice:Number { value: 42 }",
    );
    assert_eq!(
        parse(&bad_constructor, Path::new("bad-constructor.spx"))
            .unwrap_err()
            .code,
        "SPX-P106"
    );

    let bad_arrow = VARIANTS.replacen("=> number", "-> number", 1);
    assert_eq!(
        parse(&bad_arrow, Path::new("bad-arrow.spx"))
            .unwrap_err()
            .code,
        "SPX-P106"
    );
}

fn pattern_help(source: &str) -> String {
    let program = parse(source, Path::new("missing-patterns.spx")).unwrap();
    let mut diagnostics = verify::verify(&program);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let missing = diagnostics.pop().unwrap();
    assert_eq!(missing.code, "SPX-M101");
    assert!(missing.span.is_some());
    missing.help.unwrap()
}

#[test]
fn guarded_patterns_still_need_a_fallback_with_fresh_bindings() {
    for (value, covered, guarded, expected) in [
        (
            "Option<i64>::Some { value: 5 }",
            "Option::None {}",
            "Option::Some { value: n }",
            "Option::Some { value: arg2 }",
        ),
        (
            "Result<i64, i64>::Err { error: 5 }",
            "Result::Ok { value: v }",
            "Result::Err { error: n }",
            "Result::Err { error: arg2 }",
        ),
    ] {
        let source = format!(
            r#"module t;
@id("t.main") fn main() -> i64 {{
    let arg1 = 1;
    let x = {value};
    match x {{
        {covered} => 0,
        {guarded} if n > 8 => n,
    }}
}}"#
        );
        let help = pattern_help(&source);
        assert_eq!(help, format!("missing patterns: `{expected}`"));
        let head = help.split('`').nth(1).unwrap();
        let repaired = source.replace("=> n,", &format!("=> n, {head} => arg1 + arg2,"));
        assert_eq!(codes(&repaired), Vec::<&str>::new());
    }
}

#[test]
fn missing_patterns_stop_at_three_or_the_byte_limit_without_partial_fields() {
    let source = r#"module t;
@id("t.shape") variant Shape {
    @id("s.a") A, @id("s.b") B, @id("s.c") C,
    @id("s.d") D { @id("s.dx") x: i64, @id("s.dy") y: i64, },
    @id("s.e") E, @id("s.f") F, @id("s.g") G,
}
@id("t.main") fn main() -> i64 {
    let shape = Shape::A {};
    match shape { Shape::A {} | Shape::C {} => 0, }
}"#;
    assert_eq!(pattern_help(source),
        "missing patterns: `Shape::B {}`, `Shape::D { x: arg1, y: arg2 }`, `Shape::E {}` (2 omitted)");
    let wide = source.replace("y: i64", &format!("{}: i64", "y".repeat(512)));
    assert_eq!(
        pattern_help(&wide),
        "missing patterns: `Shape::B {}` (4 omitted)"
    );
    let wide_first = wide.replace("Shape::A {} |", "Shape::A {} | Shape::B {} |");
    assert_eq!(pattern_help(&wide_first), "missing patterns (4 omitted)");
}

#[test]
fn missing_pattern_binders_do_not_expand_module_constants() {
    let source = r#"module t;
@id("t.arg1") const arg1: i64 = 1;
@id("t.main") fn main() -> i64 {
    let x = Option<i64>::Some { value: 5 };
    match x { Option::None {} => 0, }
}"#;
    let help = pattern_help(source);
    assert_eq!(help, "missing patterns: `Option::Some { value: arg2 }`");
    let head = help.split('`').nth(1).unwrap();
    let repaired = source.replace("=> 0,", &format!("=> 0, {head} => arg1 + arg2,"));
    assert!(codes(&repaired).is_empty());
}
