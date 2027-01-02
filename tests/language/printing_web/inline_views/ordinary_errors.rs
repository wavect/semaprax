//! Refusals of view helpers by the ordinary entry points, without `expand`.
use super::*;
use semaprax::diagnostic::Diagnostic;
use semaprax::hir;

const SELECT: &str = r#"@id("inline.select")
fn view_select(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8> {
    byte_range(payload, 0usize, 2usize)
}"#;
const CALL: &str = "let part = view_select(left_view, right_view);";

/// The unedited program passes, so a refusal below is due to its edit.
fn admitted(source: &str) {
    let path = Path::new("ordinary-views.spx");
    if let Err(errors) = semaprax::check(source, path) {
        panic!("check: {errors:?}\n{source}");
    }
    let parsed = parse(source, path).unwrap();
    if let Err(errors) = hir::resolve(&parsed) {
        panic!("resolve: {errors:?}\n{source}");
    }
    if let Err(errors) = graph::to_json(&parsed) {
        panic!("graph: {errors:?}\n{source}");
    }
}

/// What each ordinary entry point reports for well-formed but invalid `source`.
fn rejected(source: &str) -> [(&'static str, Vec<Diagnostic>); 4] {
    let path = Path::new("ordinary-views.spx");
    let parsed = match parse(source, path) {
        Ok(parsed) => parsed,
        Err(error) => panic!("the case must reach admission: {error:?}\n{source}"),
    };
    let Err(check) = semaprax::check(source, path) else {
        panic!("check admitted:\n{source}");
    };
    let Err(resolve) = hir::resolve(&parsed) else {
        panic!("resolve admitted:\n{source}");
    };
    let Err(graph) = graph::to_json(&parsed) else {
        panic!("graph admitted:\n{source}");
    };
    let analysis = hir::analyze(&parsed);
    assert!(
        analysis.resolved.is_none(),
        "resolved HIR leaked:\n{source}"
    );
    let reports = [
        ("check", check),
        ("resolve", resolve),
        ("graph", graph),
        ("analyze", analysis.diagnostics),
    ];
    for (entry, errors) in &reports {
        assert!(
            errors.iter().any(|error| error.severity.is_error()),
            "{entry}: {errors:?}\n{source}"
        );
    }
    reports
}

/// The byte range of `needle`, which occurs once in `source`.
fn only(source: &str, needle: &str) -> std::ops::Range<usize> {
    assert_eq!(source.matches(needle).count(), 1, "{needle}\n{source}");
    let start = source.find(needle).unwrap();
    start..start + needle.len()
}

/// Every entry point reports `SPX-T265` on the argument of `take(owner)` and
/// relates it to one live loan formed in `borrow`, both in authored source.
fn conflict(source: &str, owner: &str, borrow: &str) {
    let call = only(source, &format!("take({owner})"));
    let moved = call.start + "take(".len()..call.end - ")".len();
    let borrow = only(source, borrow);
    for (entry, errors) in rejected(source) {
        let mut conflicts = 0;
        for error in errors.iter().filter(|error| error.code == "SPX-T265") {
            conflicts += 1;
            let span = error.span.expect("primary span");
            assert_eq!(span.start..span.end, moved, "{entry}: {error:?}\n{source}");
            let mut related = 0;
            for live in error.shown_related() {
                related += 1;
                assert!(
                    live.span.start < live.span.end
                        && borrow.start <= live.span.start
                        && live.span.end <= borrow.end,
                    "{entry}: loan outside {borrow:?}: {error:?}\n{source}"
                );
            }
            assert_eq!(related, 1, "{entry}: {error:?}\n{source}");
        }
        assert!(conflicts > 0, "{entry}: {errors:?}\n{source}");
    }
}

#[test]
fn early_moves_point_at_the_authored_transfer_and_live_loan() {
    for call in [
        "let part = view_identity(left_view);",
        "let part = view_prefix(left_view);",
        "let whole = view_identity(left_view);\nlet part = view_prefix(whole);",
    ] {
        admitted(&program(
            IDENTITY,
            PREFIX,
            &format!("{call}\nlet seen = code(part);\nlet moved = take(left);\nseen + moved"),
        ));
        conflict(
            &program(
                IDENTITY,
                PREFIX,
                &format!("{call}\nlet moved = take(left);\nmoved + code(part)"),
            ),
            "left",
            call,
        );
    }

    // The unselected owner may move after the call, but not before it.
    admitted(&program(
        SELECT,
        "",
        &format!("{CALL}\nlet moved = take(left);\nmoved + code(part)"),
    ));
    conflict(
        &program(
            SELECT,
            "",
            &format!("{CALL}\nlet moved = take(right);\nmoved + code(part)"),
        ),
        "right",
        CALL,
    );
    conflict(
        &program(
            SELECT,
            "",
            &format!("let moved = take(left);\n{CALL}\nmoved + code(part)"),
        ),
        "left",
        "let left_view = bytes_as_slice(left);",
    );
}

#[test]
fn an_unused_input_must_still_be_a_live_byte_view() {
    let source = program(SELECT, "", &format!("let scalar = 7;\n{CALL}\ncode(part)"));
    admitted(&source);
    for args in [
        "missing, right_view",
        "scalar, right_view",
        "left, right_view",
        "bytes_as_slice(left), right_view",
        "right_view",
        "left_view, right_view, left_view",
    ] {
        rejected(&edited(&source, "left_view, right_view", args));
    }
}

#[test]
fn malformed_view_declarations_are_refused() {
    let source = program(
        IDENTITY,
        "",
        "let part = view_identity(left_view);\ncode(part)",
    );
    admitted(&source);
    for (from, to) in [
        // The result dangles, is computed or has no single input as its origin.
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> { let local = [1u8, 2u8]; array_as_slice(local) }",
        ),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> { byte_range(view, 0usize, byte_len(view) + 1usize) }",
        ),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> { if true { view } else { view } }",
        ),
        ("-> Slice<u8> { view }", "-> Slice<u8> { missing }"),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> { let view = view; view }",
        ),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> requires true { view }",
        ),
        (
            "(view: borrow Slice<u8>) -> Slice",
            "(view: own Bytes) -> Slice",
        ),
        ("@id(\"inline.identity\") ", ""),
    ] {
        rejected(&edited(&source, from, to));
    }
    // The length of the ranged parameter itself is a checked end (#4212).
    admitted(&edited(
        &source,
        "-> Slice<u8> { view }",
        "-> Slice<u8> { byte_range(view, 0usize, byte_len(view)) }",
    ));

    for id in ["core.bytes.range", "core.list.len"] {
        for (entry, errors) in rejected(&edited(&source, "inline.identity", id)) {
            assert!(
                errors.iter().any(|e| e.code == "SPX-Y107"),
                "{entry}: {errors:?}"
            );
        }
    }
    let deep = edited(
        &source,
        "code(part)",
        &format!("{}code(part)", "1 + ".repeat(70)),
    );
    for (entry, errors) in rejected(&deep) {
        assert!(
            errors.iter().any(|e| e.code == "SPX-Y107"),
            "{entry}: {errors:?}"
        );
    }
    let two = program(SELECT, "", &format!("{CALL}\ncode(part)"));
    admitted(&two);
    rejected(&edited(&two, "header: borrow", "payload: borrow"));
    rejected(&edited(
        &two,
        "header: borrow Slice<u8>",
        "header: borrow str",
    ));
}

#[test]
fn shadowed_and_escaping_views_are_refused() {
    for body in [
        "let view_prefix = 1;\nlet part = view_prefix(left_view);\ncode(part)",
        "let part = view_prefix(left_view);\nlet part = view_prefix(right_view);\ncode(part)",
        "let mut part = view_prefix(left_view);\ncode(part)",
        "code(view_prefix(left_view))",
        "let part = view_prefix(view_identity(left_view));\ncode(part)",
        "let part = { let inner = view_prefix(left_view); inner };\ncode(part)",
        "let seen = { let part = view_prefix(left_view); code(part) };\nseen",
        "let part = view_prefix(left_view);\npart",
    ] {
        rejected(&program(IDENTITY, PREFIX, body));
    }

    // A caller cannot pass the view on as its own result.
    let leak = "@id(\"inline.leak\") fn leak(view: borrow Slice<u8>) -> Slice<u8> { let part = view_prefix(view); part }";
    rejected(&program(leak, PREFIX, "0"));
}

#[test]
fn ordinary_borrowed_result_signatures_keep_their_diagnostic() {
    for name in ["identity", "select_view"] {
        let helper = edited(IDENTITY, "view_identity", name);
        let body = format!("let part = {name}(left_view);\ncode(part)");
        for (entry, errors) in rejected(&program(&helper, "", &body)) {
            assert!(
                errors.iter().any(|error| error.code == "SPX-T264"),
                "{entry}: {errors:?}"
            );
        }
    }
}

#[test]
fn conditional_applications_check_inactive_arms_and_lexical_scope() {
    // The branch is never executed, but its helper argument must still resolve.
    let inactive = program(
        IDENTITY,
        PREFIX,
        "if false { let part = view_prefix(missing); code(part) } else { 0 }",
    );
    rejected(&inactive);

    let branch_only = program(
        IDENTITY,
        PREFIX,
        "let seen = if true { let part = view_prefix(left_view); code(part) } else { 0 }; seen + code(part)",
    );
    rejected(&branch_only);

    let moved = program(
        IDENTITY,
        PREFIX,
        "if true { let part = view_prefix(left_view); let moved = take(left); code(part) + moved } else { 0 }",
    );
    conflict(&moved, "left", "let part = view_prefix(left_view);");
}

#[test]
fn conditional_applications_keep_shadow_and_control_flow_refusals() {
    for body in [
        "if true { let view_prefix = 1; let part = view_prefix(left_view); code(part) } else { 0 }",
        "if false { let mut part = view_prefix(left_view); code(part) } else { 0 }",
        "if true { code(view_prefix(left_view)) } else { 0 }",
        "let mut n = 0; while n < 1 { let part = view_prefix(left_view); n = n + 1; code(part) } n",
        "let seen = { let part = view_prefix(left_view); code(part) }; seen",
    ] {
        rejected(&program(IDENTITY, PREFIX, body));
    }
}
