//! Serial task calls move entire byte records at ordinary call commits.
use super::super::owned_record_outcomes::agrees;
use semaprax::{codegen, format, hir, parse};

fn source() -> String {
    let (records, _) =
        include_str!("../../../scripts/verification_audit/ownership/flat_helper.spx")
            .split_once("@id(\"audit.consume\")")
            .unwrap();
    format!(
        r#"{records}
@id("audit.score") fn score(leaf: own Leaf) -> i64 {{ leaf.marker }}
@id("audit.whole") fn whole(packet: own Envelope) -> i64 {{ packet.left.marker + packet.right.marker }}
@id("audit.fail") fn fail(leaf: own Leaf) -> i64 {{ 1 / (leaf.marker - 1) }}
@id("audit.add") fn add(a: i64, b: i64) -> i64 {{ a * 10 + b }}
@id("audit.peek") fn peek(view: borrow Slice<u8>) -> i64 {{ i64_from_usize(byte_len(view)) }}
@id("audit.parts") fn parts(packet: own Envelope) -> i64 {{
    tasks {{ let a = score(packet.left); let b = score(packet.right); let c = add(a, b); join c }}
}}
@id("audit.mixed") fn mixed(packet: own Envelope) -> i64 {{
    let view = bytes_as_slice(packet.right.payload);
    tasks {{ let a = peek(view); let b = score(packet.left); let c = add(a, b); join c }}
}}
@id("audit.both") fn both(first: own Envelope, second: own Envelope) -> i64 {{
    tasks {{ let a = whole(first); let b = whole(second); let c = add(a, b); join c }}
}}
@id("audit.failure") fn failure() -> i64 {{
    let packet = make();
    tasks {{ let a = fail(packet.left); let b = score(packet.right); let c = add(a, b); join c }}
}}
@id("app.main") fn main() -> i64 {{ parts(make()) + mixed(make()) + both(make(), make()) }}
"#
    )
}

#[test]
fn record_owners_are_settled_on_success_and_callee_failure() {
    let ast = parse(&source(), "captures.spx").unwrap();
    let canonical = format::canonical(&ast);
    let parsed = parse(&canonical, "captures.spx").unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    assert!(!codegen::emit_c(&parsed)
        .unwrap()
        .contains("spx_status = spx_task_dispatch("));
    agrees(&canonical, "audit", 12 + 21 + 33);
    let (prefix, _) = canonical.split_once("fn main()").unwrap();
    super::default_fails(
        &format!("{prefix}fn main() -> i64 {{ failure() }}\n"),
        super::ARITHMETIC,
        "semaprax.arithmetic.v1 4",
    );
}

#[test]
fn parent_and_child_capture_conflicts_name_both_sites() {
    for (first, second) in [
        ("whole(packet)", "score(packet.left)"),
        ("score(packet.left)", "score(packet.left)"),
        ("peek(view)", "score(packet.right)"),
        ("peek(view)", "whole(packet)"),
    ] {
        for (one, two) in [(first, second), (second, first)] {
            let input = source().replace(
                "let a = peek(view); let b = score(packet.left);",
                &format!("let a = {one};\nlet b = {two};"),
            );
            let parsed = parse(&input, "overlap.spx").unwrap();
            let errors = hir::resolve(&parsed).unwrap_err();
            let conflict = errors
                .iter()
                .find(|e| e.code == "SPX-T399")
                .unwrap_or_else(|| panic!("{one}, {two}: {errors:?}"));
            let previous = conflict.shown_related().next().unwrap();
            assert!(previous.span.start < conflict.span.unwrap().start);
        }
    }
}

#[test]
fn a_task_consumes_the_entire_subtree_at_its_call() {
    let source = source().replace(
        "tasks { let a = score(packet.left); let b = score(packet.right); let c = add(a, b); join c }",
        "let result = tasks { let a = score(packet.left); let b = score(packet.right); let c = add(a, b); join c }; result + score(packet.left)",
    );
    let errors = hir::resolve(&parse(&source, "reuse.spx").unwrap()).unwrap_err();
    assert!(
        errors.iter().any(|e| e.code.starts_with("SPX-O")),
        "{errors:?}"
    );
    assert!(errors.iter().all(|e| e.code != "SPX-T399"));
}
