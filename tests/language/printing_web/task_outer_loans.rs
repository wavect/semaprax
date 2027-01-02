//! Outer byte loans remain live across nested task scopes and ordinary blocks.
use semaprax::{parse, verify};

fn program(body: &str) -> String {
    format!(
        r#"module outer_loans;
@id("outer.pair") record Pair {{
    @id("outer.left") left: Bytes,
    @id("outer.right") right: Bytes,
}}
@id("outer.sum") fn sum(view: borrow Slice<u8>) -> i64 {{
    i64_from_usize(byte_len(view))
}}
@id("outer.size") fn size(input: own Bytes) -> i64 {{
    let view = bytes_as_slice(input);
    i64_from_usize(byte_len(view))
}}
@id("outer.add") fn add(a: i64, b: i64) -> i64 {{ a + b }}
@id("outer.exercise") fn exercise(first: own Bytes, packet: own Pair) -> i64 {{
    {body}
}}
@id("outer.main") fn main() -> i64 {{
    let first = bytes_zeroed(4usize);
    let packet = Pair {{ left: bytes_zeroed(3usize), right: bytes_zeroed(2usize) }};
    exercise(first, packet)
}}
"#
    )
}

fn diagnostics(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let ast = parse(source, "outer-loans.spx").unwrap();
    verify::verify(&ast)
}

fn conflict(body: &str, moved: &str, borrow_start: &str, borrow_end: &str) {
    // Keep the earlier loan on a separate line for this multiline regression.
    let split = body.find(borrow_end).unwrap() + 1;
    let source = program(&format!("{}\n    {}", &body[..split], &body[split..]));
    let errors = diagnostics(&source);
    let error = errors
        .iter()
        .find(|error| error.code == "SPX-T265")
        .unwrap_or_else(|| panic!("missing source loan diagnostic: {errors:?}\n{source}"));
    let call = format!("size({moved})");
    assert_eq!(source.matches(&call).count(), 1);
    let start = source.find(&call).unwrap() + "size(".len();
    let primary = error.span.expect("move location");
    assert_eq!(
        primary.start..primary.end,
        start..start + moved.len(),
        "{error:?}"
    );
    let lo = source.find(borrow_start).unwrap();
    let hi = source[lo..].find('\n').unwrap() + lo;
    assert!(
        error.shown_related().any(|related| {
            lo <= related.span.start
                && related.span.start < related.span.end
                && related.span.end <= hi
                && &source[related.span.start..related.span.end] == "view"
        }),
        "missing authored loan location: {error:?}\n{source}"
    );
}

#[test]
fn outer_loan_survives_either_task_row_order() {
    for rows in [
        "let a = add(1, 2); let b = size(first);",
        "let b = size(first); let a = add(1, 2);",
    ] {
        let body = format!("let view = bytes_as_slice(first); let count = tasks {{ {rows} let c = add(a, b); join c }}; count + sum(view)");
        conflict(
            &body,
            "first",
            "let view = bytes_as_slice(first)",
            "; let count",
        );
    }
}

#[test]
fn alias_and_range_keep_the_outer_owner_borrowed() {
    let body = "let original = bytes_as_slice(first); let alias = original; let view = byte_range(alias, 1usize, 3usize); let count = tasks { let a = add(1, 2); let b = size(first); let c = add(a, b); join c }; count + sum(view)";
    conflict(
        body,
        "first",
        "let original = bytes_as_slice(first)",
        "; let count",
    );
}

#[test]
fn nested_block_and_later_operand_preserve_the_outer_loan() {
    let block = "let view = bytes_as_slice(first); let count = { let unrelated = add(1, 2); size(first) }; count + sum(view)";
    conflict(
        block,
        "first",
        "let view = bytes_as_slice(first)",
        "; let count",
    );
    let expression = "let view = bytes_as_slice(first); add((tasks { let a = add(1, 2); let b = size(first); let c = add(a, b); join c }), sum(view))";
    conflict(
        expression,
        "first",
        "let view = bytes_as_slice(first)",
        "; add(",
    );
}

#[test]
fn projected_overlap_is_rejected_but_sibling_and_last_use_are_allowed() {
    let overlap = "let view = bytes_as_slice(packet.left); let count = tasks { let a = add(1, 2); let b = size(packet.left); let c = add(a, b); join c }; count + sum(view)";
    conflict(
        overlap,
        "packet.left",
        "let view = bytes_as_slice(packet.left)",
        "; let count",
    );
    let sibling = "let view = bytes_as_slice(packet.left); let count = tasks { let a = add(1, 2); let b = size(packet.right); let c = add(a, b); join c }; count + sum(view)";
    let last_use = "let view = bytes_as_slice(first); let prior = sum(view); let count = tasks { let a = add(1, 2); let b = size(first); let c = add(a, b); join c }; prior + count";
    for body in [sibling, last_use] {
        let source = program(body);
        let errors = diagnostics(&source);
        assert!(errors.is_empty(), "{errors:?}\n{source}");
    }
}
