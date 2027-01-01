use std::path::Path;

use semaprax::{parse, verify};

fn diagnostics(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let program = parse(source, Path::new("shared-loan-source-v1.spx")).unwrap();
    verify::verify(&program)
}

const HEADER: &str = r#"
module test.shared_loan_source_v1;
@id("bytes.take") fn take(value: own Bytes) -> i64 { 1 }
"#;

#[test]
fn owner_can_move_after_the_last_use_of_a_same_block_view() {
    let source = format!(
        r#"{HEADER}
@id("loan.after-last-use")
fn after_last_use(input: borrow Slice<u8>) -> i64 {{
    let owned = bytes_copy(input);
    let view = bytes_as_slice(owned);
    let observed = byte_len(view);
    take(owned)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source).is_empty());
}

#[test]
fn a_view_used_after_the_transfer_keeps_its_exact_loan_live() {
    let source = format!(
        r#"{HEADER}
@id("loan.live-after-transfer")
fn live_after_transfer(input: borrow Slice<u8>) -> usize {{
    let owned = bytes_copy(input);
    let view = bytes_as_slice(owned);
    let moved = take(owned);
    byte_len(view)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn sibling_loans_release_independently_at_their_last_uses() {
    let accepted = format!(
        r#"{HEADER}
@id("loan.siblings-settle")
fn siblings_settle(input: borrow Slice<u8>) -> i64 {{
    let owned = bytes_copy(input);
    let left = bytes_as_slice(owned);
    let right = bytes_as_slice(owned);
    let left_len = byte_len(left);
    let right_len = byte_len(right);
    take(owned)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&accepted).is_empty());

    let rejected = format!(
        r#"{HEADER}
@id("loan.sibling-remains")
fn sibling_remains(input: borrow Slice<u8>) -> usize {{
    let owned = bytes_copy(input);
    let left = bytes_as_slice(owned);
    let right = bytes_as_slice(owned);
    let left_len = byte_len(left);
    let moved = take(owned);
    byte_len(right)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&rejected)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn child_alias_settlement_does_not_release_a_still_used_parent() {
    let source = format!(
        r#"{HEADER}
@id("loan.parent-child")
fn parent_child(input: borrow Slice<u8>) -> usize {{
    let owned = bytes_copy(input);
    let parent = bytes_as_slice(owned);
    let child = parent;
    let child_len = byte_len(child);
    let moved = take(owned);
    byte_len(parent)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn child_alias_keeps_the_ultimate_owner_live_after_the_parents_last_use() {
    let source = format!(
        r#"{HEADER}
@id("loan.child-outlives-parent-use")
fn child_outlives_parent_use(input: borrow Slice<u8>) -> usize {{
    let owned = bytes_copy(input);
    let parent = bytes_as_slice(owned);
    let child = parent;
    let parent_len = byte_len(parent);
    let moved = take(owned);
    byte_len(child)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn structured_if_last_use_releases_before_the_following_transfer() {
    let source = format!(
        r#"{HEADER}
@id("loan.if-last-use")
fn if_last_use(input: borrow Slice<u8>, inspect: bool) -> i64 {{
    let owned = bytes_copy(input);
    let view = bytes_as_slice(owned);
    let observed = if inspect {{ byte_len(view) }} else {{ 0usize }};
    take(owned)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source).is_empty());
}

#[test]
fn lazy_expression_last_use_releases_before_the_following_transfer() {
    let source = format!(
        r#"{HEADER}
@id("loan.lazy-last-use")
fn lazy_last_use(input: borrow Slice<u8>, inspect: bool) -> i64 {{
    let owned = bytes_copy(input);
    let view = bytes_as_slice(owned);
    let observed = inspect && byte_len(view) > 0usize;
    take(owned)
}}
@id("app.main") fn main() -> i64 {{ 0 }}
"#
    );
    assert!(diagnostics(&source).is_empty());
}

#[test]
fn nested_match_borrow_cannot_release_the_outer_match_loan() {
    let source = r#"
module test.shared_loan_nested_match;
record Packet { payload: Bytes, }
@id("packet.take") fn take(packet: own Packet) -> i64 { 1 }
@id("packet.invalid") fn invalid(packet: own Packet) -> i64 {
    match borrow packet {
        Packet { payload } => match borrow packet {
            Packet { payload: inner } => take(packet),
        },
    }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(source)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn direct_owned_byte_field_view_is_admitted_and_keeps_siblings_independent() {
    let source = r#"
module test.shared_loan_projected_view;
@id("packet") record Packet {
    @id("packet.payload") payload: Bytes,
    @id("packet.sibling") sibling: Bytes,
}
@id("bytes.take") fn take(value: own Bytes) -> i64 { 1 }
@id("packet.accepted") fn accepted(packet: own Packet) -> usize {
    let projected = bytes_as_slice(packet.payload);
    let moved = take(packet.sibling);
    byte_len(projected)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(source).is_empty());
}

#[test]
fn projected_view_blocks_its_field_and_parent_until_its_last_use() {
    let same_field = r#"
module test.shared_loan_projected_same_field;
@id("packet") record Packet { @id("packet.payload") payload: Bytes, }
@id("bytes.take") fn take(value: own Bytes) -> i64 { 1 }
@id("packet.invalid") fn invalid(packet: own Packet) -> usize {
    let projected = bytes_as_slice(packet.payload);
    let alias = projected;
    let range = byte_range(alias, 0usize, byte_len(alias));
    let moved = take(packet.payload);
    byte_len(range)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(same_field)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));

    let parent = r#"
module test.shared_loan_projected_parent;
@id("packet") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.take") fn take(value: own Packet) -> i64 { 1 }
@id("packet.invalid") fn invalid(packet: own Packet) -> usize {
    let projected = bytes_as_slice(packet.payload);
    let moved = take(packet);
    byte_len(projected)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(parent)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn projected_view_blocks_overlapping_assignment_update_and_match_own() {
    let assignment = r#"
module test.shared_loan_projected_assignment;
@id("packet") record Packet {
    @id("packet.left") left: Bytes,
    @id("packet.right") right: Bytes,
    @id("packet.marker") marker: i64,
}
@id("packet.invalid") fn invalid(input: borrow Slice<u8>) -> usize {
    let mut packet = Packet {
        left: bytes_copy(input),
        right: bytes_copy(input),
        marker: 0,
    };
    let view = bytes_as_slice(packet.left);
    packet.left = bytes_copy(input);
    byte_len(view)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(assignment)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));

    let sibling_assignment =
        assignment.replace("packet.left = bytes_copy(input);", "packet.marker = 1;");
    // The sibling does not overlap the loan. The separate field-mutation
    // rule forbids any direct store into an owning record (SPX-U109).
    let sibling_diagnostics = diagnostics(&sibling_assignment);
    assert_eq!(
        sibling_diagnostics
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>(),
        ["SPX-U109"],
        "{sibling_diagnostics:?}"
    );
    let sibling_read =
        sibling_assignment.replace("packet.marker = 1;", "let marker = packet.marker;");
    assert!(diagnostics(&sibling_read).is_empty());

    let update = r#"
module test.shared_loan_projected_update;
@id("packet") record Packet { @id("packet.left") left: Bytes, }
@id("packet.invalid") fn invalid(packet: own Packet, input: borrow Slice<u8>) -> usize {
    let view = bytes_as_slice(packet.left);
    let replacement = packet with { left: bytes_copy(input) };
    byte_len(view)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(update)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));

    let match_own = r#"
module test.shared_loan_projected_match;
@id("packet") record Packet {
    @id("packet.left") left: Bytes,
    @id("packet.marker") marker: i64,
}
@id("packet.invalid") fn invalid(packet: own Packet) -> usize {
    let view = bytes_as_slice(packet.left);
    let observed = match own packet { Packet { left: _, marker } => marker, };
    byte_len(view)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(match_own)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T265"));
}

#[test]
fn projected_view_releases_before_a_later_parent_move() {
    let source = r#"
module test.shared_loan_projected_release;
@id("packet") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.take") fn take(value: own Packet) -> i64 { 1 }
@id("packet.accepted") fn accepted(packet: own Packet) -> i64 {
    let projected = bytes_as_slice(packet.payload);
    let observed = byte_len(projected);
    take(packet)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(source).is_empty());
}

#[test]
fn projected_owned_byte_view_rejects_non_places_and_admits_nested_paths() {
    let borrowed_root = r#"
module test.shared_loan_projected_borrowed_root;
@id("packet") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.invalid") fn invalid(packet: borrow Packet) -> usize {
    let projected = bytes_as_slice(packet.payload);
    byte_len(projected)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(borrowed_root)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T266"));

    let temporary = r#"
module test.shared_loan_projected_temporary;
@id("packet") record Packet { @id("packet.payload") payload: Bytes, }
@id("packet.make") fn make(value: own Bytes) -> Packet { Packet { payload: value } }
@id("packet.invalid") fn invalid(value: own Bytes) -> usize {
    let projected = bytes_as_slice(make(value).payload);
    byte_len(projected)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(temporary)
        .iter()
        .any(|diagnostic| diagnostic.code == "SPX-T266"));

    let deeper = r#"
module test.shared_loan_projected_deeper;
@id("inner") record Inner { @id("inner.payload") payload: Bytes, }
@id("outer") record Outer { @id("outer.inner") inner: Inner, }
@id("outer.invalid") fn invalid(outer: own Outer) -> usize {
    let projected = bytes_as_slice(outer.inner.payload);
    byte_len(projected)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    assert!(diagnostics(deeper).is_empty());
}

/// The refusal of a function that returns a view: its code, and the line text
/// and label of each location it shows.
fn returned_view_refusal(function: &str) -> (&'static str, Vec<(String, String)>) {
    let source = format!(
        "module test.returned_view;\n@id(\"view.f\")\n{function}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let found = diagnostics(&source);
    let refusals = found
        .iter()
        .filter(|row| row.message.contains("cannot return borrowed"))
        .collect::<Vec<_>>();
    let [refusal] = refusals[..] else {
        panic!("{function}: {found:?}");
    };
    let shown = refusal
        .shown_related()
        .map(|location| {
            let line = source.lines().nth(location.span.line - 1).unwrap().trim();
            (line.to_owned(), location.label)
        })
        .collect();
    (refusal.code, shown)
}

fn located(line: &str, label: &str) -> (String, String) {
    (line.to_owned(), label.to_owned())
}

#[test]
fn a_returned_view_names_the_owner_that_ends_with_the_function() {
    // Through two reborrows, to the local that owns the bytes.
    assert_eq!(
        returned_view_refusal(
            "fn f(input: borrow Slice<u8>) -> Slice<u8> {\nlet copy = bytes_copy(input);\nlet view = bytes_as_slice(copy);\nlet part = byte_range(view, 0usize, 1usize);\npart\n}"
        ),
        (
            "SPX-T264",
            vec![
                located(
                    "part",
                    "this result borrows `copy`, which ends when the function returns"
                ),
                located("let copy = bytes_copy(input);", "`copy` is declared here"),
            ]
        )
    );
    // An owning parameter ends as a local does.
    assert_eq!(
        returned_view_refusal("fn f(\ntext: string\n) -> str {\nstring_as_str(text)\n}"),
        (
            "SPX-O116",
            vec![
                located(
                    "string_as_str(text)",
                    "this result borrows `text`, which ends when the function returns"
                ),
                located("text: string", "`text` is declared here"),
            ]
        )
    );
}

#[test]
fn a_returned_view_of_a_borrowed_parameter_is_told_from_a_dangling_one() {
    let (code, shown) = returned_view_refusal(
        "fn f(\ntext: borrow str\n) -> Slice<u8> {\nlet bytes = str_as_bytes(text);\nbytes\n}",
    );
    assert_eq!(code, "SPX-T264");
    assert_eq!(
        shown,
        [
            located(
                "bytes",
                "this result borrows parameter `text`, which outlives the call"
            ),
            located("text: borrow str", "`text` is declared here"),
        ]
    );
}

#[test]
fn branches_of_a_returned_view_show_the_dangling_owner_first() {
    let (code, shown) = returned_view_refusal(
        "fn f(input: borrow Slice<u8>, pick: bool) -> Slice<u8> {\nlet copy = bytes_copy(input);\nif pick {\ninput\n} else {\nbytes_as_slice(copy)\n}\n}",
    );
    assert_eq!(code, "SPX-T264");
    assert_eq!(
        shown,
        [
            located(
                "bytes_as_slice(copy)",
                "this result borrows `copy`, which ends when the function returns"
            ),
            located(
                "input",
                "this result borrows parameter `input`, which outlives the call"
            ),
        ]
    );
}

/// A literal has no owner in the program, so the refusal names none.
#[test]
fn a_returned_view_without_a_known_owner_adds_no_location() {
    let source = "module test.returned_view;\n@id(\"view.f\")\nfn f() -> str {\nstr\"a\"\n}\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let found = diagnostics(source);
    let refusal = found.iter().find(|row| row.code == "SPX-O116").unwrap();
    assert_eq!(refusal.shown_related().count(), 0, "{refusal:?}");
}

#[test]
fn returned_view_with_ambiguous_same_scope_shadow_has_no_attribution() {
    let (code, shown) = returned_view_refusal(
        "fn f(input: borrow Slice<u8>) -> Slice<u8> {\nlet view = input;\nlet view = input;\nview\n}",
    );
    assert_eq!(code, "SPX-T264");
    assert!(shown.is_empty());
}

/// The admitted form: the view stays in the function and an owner is returned.
#[test]
fn returning_an_owned_copy_of_a_reborrowed_view_is_admitted() {
    let source = r#"
module test.returned_copy;
@id("view.copied") fn copied(input: borrow Slice<u8>) -> Bytes {
    let owned = bytes_copy(input);
    let view = bytes_as_slice(owned);
    let part = byte_range(view, 0usize, byte_len(view));
    bytes_copy(part)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let report = diagnostics(source);
    assert!(report.is_empty(), "{report:?}");
}

#[test]
fn legacy_owned_bytes_and_borrowed_slice_and_string_calls_remain_admitted() {
    let source = r#"
module test.shared_loan_legacy_borrow_calls;
@id("borrow.slice") fn borrow_slice(value: borrow Slice<u8>) -> usize { byte_len(value) }
@id("borrow.string") fn borrow_string(value: borrow str) -> i64 { 1 }
@id("own.bytes") fn own_bytes(value: own Bytes) -> i64 { 1 }
@id("borrow.forward")
fn forward(slice: borrow Slice<u8>, text: borrow str) -> i64 {
    let length = borrow_slice(slice);
    let owned = bytes_copy(slice);
    own_bytes(owned) + borrow_string(text)
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let report = diagnostics(source);
    assert!(report.is_empty(), "{report:?}");
}

#[test]
fn flat_helper_graph_replays_the_actual_owner_and_rejects_relabeling() {
    use semaprax::{graph, hir};
    let checked = semaprax::check(
        include_str!("../../scripts/verification_audit/ownership/flat_helper.spx"),
        "flat_helper.spx",
    )
    .unwrap();
    let json = graph::to_json(&checked).unwrap();
    assert!(json.starts_with(r#"{"schema":"semaprax.graph.v87""#));
    graph::verify_json(&checked, &json).unwrap();
    assert_eq!(
        graph::reject_evidence_schema("semaprax.graph.v87")
            .unwrap_err()
            .code,
        "SPX-G410"
    );
    assert_eq!(
        graph::to_legacy_json(&checked).unwrap_err()[0].code,
        "SPX-G410"
    );
    let mut bad_cleanup = hir::resolve(&checked).unwrap();
    let discard = bad_cleanup
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "audit.discard")
        .unwrap();
    discard.cleanup_plan.exits[0].finalize_in_order.reverse();
    assert!(hir::validate(&bad_cleanup).is_err());
    let mut resolved = hir::resolve(&checked).unwrap();
    let helper = resolved
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "audit.consume")
        .unwrap();
    let loan = &mut helper.loan_plan.loans[0];
    assert!(loan.origin.projections.is_empty());
    let root = format!(r#""root":"{}""#, loan.origin.root.as_str());
    for forged in [
        json.replacen("semaprax.graph.v87", "semaprax.graph.v27", 1),
        json.replacen(&root, r#""root":"foreign""#, 1),
        json.replacen("core.bytes.drop", "forged.drop", 1),
    ] {
        assert_ne!(json, forged);
        assert_eq!(
            graph::verify_json(&checked, &forged).unwrap_err()[0].code,
            "SPX-G411"
        );
    }
    loan.origin.root = helper.result_id.clone();
    assert!(hir::validate(&resolved).is_err());
    let projected = semaprax::check(
        include_str!("../../scripts/verification_audit/ownership/valid.spx"),
        "projected.spx",
    )
    .unwrap();
    assert!(graph::to_json(&projected)
        .unwrap()
        .starts_with(r#"{"schema":"semaprax.graph.v27""#));
}

#[test]
fn flat_helper_graph_refuses_unrelated_or_projected_loan_shapes() {
    let source = include_str!("../../scripts/verification_audit/ownership/flat_helper.spx");
    for extra in [
        r#"@id("other.measure") fn measure(value: own Bytes) -> usize {
            byte_len(bytes_as_slice(value))
        }"#,
        r#"@id("other.projected") fn projected(packet: own Envelope) -> usize {
            byte_len(bytes_as_slice(packet.left.payload))
        }"#,
    ] {
        let input = format!("{source}\n{extra}\n");
        let ast = semaprax::check(&input, "outside-profile.spx").unwrap();
        assert_eq!(
            semaprax::graph::to_json(&ast).unwrap_err()[0].code,
            "SPX-G410"
        );
    }
}

const SIZED: &str = include_str!("../../scripts/verification_audit/ownership/sized.spx");
const SIZED_READ: &str = "if byte == 7u8 { 7 }";
const SIZED_OVERFLOW: &str = "if byte == 7u8 { i64_from_u8(byte) + 9223372036854775807 }";

fn sized_ranges<'a>(value: &'a serde_json::Value, found: &mut Vec<&'a serde_json::Value>) {
    if value["kind"] == "byte_range" {
        found.push(value);
    }
    match value {
        serde_json::Value::Array(items) => items.iter().for_each(|v| sized_ranges(v, found)),
        serde_json::Value::Object(map) => map.values().for_each(|v| sized_ranges(v, found)),
        _ => {}
    }
}

#[test]
fn sized_graph_round_trips_exact_ranges_and_cleanup_in_both_variants() {
    use semaprax::{format::canonical, graph};
    for source in [SIZED.to_owned(), SIZED.replace(SIZED_READ, SIZED_OVERFLOW)] {
        let checked = semaprax::check(&source, "sized.spx").unwrap();
        let text = canonical(&checked);
        let again = semaprax::check(&text, "sized.spx").unwrap();
        assert_eq!(canonical(&again), text);
        for program in [&checked, &again] {
            let json = graph::to_json(program).unwrap();
            assert!(json.starts_with(r#"{"schema":"semaprax.graph.v88""#));
            graph::verify_json(program, &json).unwrap();
            let legacy = graph::to_legacy_json(program).unwrap_err();
            assert_eq!(legacy[0].code, "SPX-G410");
            let wire: serde_json::Value = serde_json::from_str(&json).unwrap();
            let node = |id: &str| {
                let mut nodes = wire["nodes"].as_array().unwrap().iter();
                nodes.find(|node| node["id"] == id).unwrap()
            };
            let make = node("audit.make");
            let sources = make["cleanup"]["status_sources"].as_array().unwrap();
            let views = &wire["portable_indexed_byte_data"]["byte_slice_provenance"];
            let mut ranges = Vec::new();
            sized_ranges(&make["body"], &mut ranges);
            let mut ends = Vec::new();
            let mut roots = std::collections::BTreeSet::new();
            for range in ranges {
                let place = &range["source"]["place"];
                let mut views = views.as_array().unwrap().iter();
                let view = views.find(|view| view["value"] == place["root"]).unwrap();
                assert_eq!(view["root_kind"], "fixed_array");
                assert_eq!(view["length"]["value"], 5000);
                assert_eq!(place["projections"], serde_json::json!([]));
                assert_eq!(view["projections"], serde_json::json!([]));
                assert!(sources.iter().any(|source| {
                    source["id"]["expression"] == range["id"]
                        && source["producer"]["callee"] == "core.bytes.range"
                }));
                assert_eq!(range["start"]["value"], "0");
                ends.push(range["end"]["value"].as_str().unwrap());
                roots.insert(view["root"].as_str().unwrap());
            }
            ends.sort_unstable();
            assert_eq!((ends, roots.len()), (vec!["4017", "4329", "4665"], 3));
            let exits = &node("audit.discard")["cleanup"]["exits"];
            let actions = exits[0]["finalize_in_order"].as_array().unwrap();
            let expected = [
                serde_json::json!(["audit.envelope.trailing"]),
                serde_json::json!(["audit.envelope.right", "audit.leaf.payload"]),
                serde_json::json!(["audit.envelope.left", "audit.leaf.payload"]),
            ];
            let paths = actions.iter().map(|a| &a["source"]["projections"]);
            assert!(paths.eq(expected.iter()), "{actions:?}");
        }
    }
    assert!(graph::reject_evidence_schema("semaprax.graph.v88").is_err());
}

#[test]
fn sized_graph_rejects_stale_forged_and_unrelated_ranges() {
    use semaprax::{graph, hir};
    let check = |source: &str| semaprax::check(source, "sized.spx").unwrap();
    let checked = check(SIZED);
    let json = graph::to_json(&checked).unwrap();
    for (from, to) in [
        ("semaprax.graph.v88", "semaprax.graph.v87"),
        (r#""value":"4017""#, r#""value":"4016""#),
        (
            r#""root_kind":"fixed_array""#,
            r#""root_kind":"owned_bytes""#,
        ),
        (
            r#""cause":{"kind":"slice_view""#,
            r#""cause":{"kind":"str_view""#,
        ),
        ("core.bytes.drop", "forged.drop"),
    ] {
        let forged = json.replacen(from, to, 1);
        assert_ne!(json, forged, "{from}");
        let error = graph::verify_json(&checked, &forged).unwrap_err();
        assert_eq!(error[0].code, "SPX-G411");
    }
    let stale = check(&SIZED.replace("4017usize", "4016usize"));
    let error = graph::verify_json(&stale, &json).unwrap_err();
    assert_eq!(error[0].code, "SPX-G411");

    let resolved = hir::resolve(&checked).unwrap();
    let position = |id: &str| resolved.functions.iter().position(|f| f.id.as_str() == id);
    let (consume, discard) = (position("audit.consume"), position("audit.discard"));
    let mut loan = resolved.clone();
    let helper = &mut loan.functions[consume.unwrap()];
    helper.loan_plan.loans[1].origin.root = helper.result_id.clone();
    assert!(hir::validate(&loan).is_err());
    let mut cleanup = resolved.clone();
    let plan = &mut cleanup.functions[discard.unwrap()].cleanup_plan;
    plan.exits[0].finalize_in_order.reverse();
    assert!(hir::validate(&cleanup).is_err());

    let left = "byte_range(left_view, 0usize, 4017usize)";
    let view = "let left_view = array_as_slice(left);";
    let named = format!("{view} let part = {left};");
    let helper = r#"@id("other.measure") fn measure(value: own Bytes) -> usize {
        byte_len(bytes_as_slice(value))
    }"#;
    for refused in [
        SIZED.replace(left, "byte_range(left_view, 0usize, 5001usize)"),
        SIZED.replace(left, "byte_range(left_view, 0usize, byte_len(left_view))"),
        SIZED.replace(left, "part").replace(view, &named),
        format!("{SIZED}\n{helper}\n"),
        // The conversion belongs to v88 only, so v87 keeps its refusal.
        include_str!("../../scripts/verification_audit/ownership/flat_helper.spx")
            .replace(SIZED_READ, SIZED_OVERFLOW),
    ] {
        let error = graph::to_json(&check(&refused)).unwrap_err();
        assert_eq!(error[0].code, "SPX-G410");
    }
}
