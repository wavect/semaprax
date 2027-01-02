//! Ownership control-flow regression battery v1.
//!
//! Pins the exact move-safety behavior across every admitted control-flow
//! shape: lazy boolean operands, match scrutinees, refutable-match guards,
//! branch-block joins, while-loop admission, explicit mutation boundaries,
//! and `?` propagation with live resources. Each diagnostic case names its
//! stable code; each success case must verify with zero errors.
//!
//! These regressions back the completion-matrix row "Unique ownership and
//! move safety" for the roadmap item "Complete ownership/lifetime/region
//! analysis across control flow": every route a moved resource could take
//! through an expression tree is either rejected with a stable compile-time
//! diagnostic or proven safe on both paths.

use std::path::Path;

use semaprax::{parse, verify};

fn diagnostics(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let program = parse(source, Path::new("ownership_control_flow_v1.spx")).unwrap();
    verify::verify(&program)
}

fn codes(source: &str) -> Vec<String> {
    diagnostics(source)
        .iter()
        .map(|item| item.code.to_owned())
        .collect()
}

const HEADER: &str = r#"
module test.ownership_flow;
@id("buffer.type")
resource Buffer {
    @id("buffer.type.drop")
    drop trivial;
}
@id("buffer.inspect")
fn inspect(buffer: borrow Buffer) -> i64 { 1 }
@id("buffer.consume")
fn consume(buffer: own Buffer) -> i64 { 1 }
"#;

const MAIN: &str = r#"
@id("app.main")
fn main() -> i64 { 42 }
"#;

#[test]
fn conditional_move_on_untaken_lazy_operand_without_use_is_admitted() {
    let source = format!(
        "{HEADER}\n@id(\"flow.lazy\")\nfn lazy(flag: bool, buffer: own Buffer) -> bool {{ flag || consume(buffer) == 1 }}\n{MAIN}"
    );
    let found = diagnostics(&source);
    assert!(
        found.iter().all(|item| !item.severity.is_error()),
        "a conditional move with no later use is admitted, got {found:?}"
    );
}

#[test]
fn move_in_lazy_boolean_lhs_is_definite_and_rhs_use_is_rejected() {
    let source = format!(
        "{HEADER}\n@id(\"flow.lazy_lhs\")\nfn lazy_lhs(buffer: own Buffer) -> bool {{ consume(buffer) == 1 && inspect(buffer) == 1 }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-O101"));
    assert!(!found.iter().any(|code| code == "SPX-O107"));
}

#[test]
fn sequential_lazy_moves_are_a_definite_use_after_move() {
    let source = format!(
        "{HEADER}\n@id(\"flow.lazy_seq\")\nfn lazy_seq(buffer: own Buffer) -> bool {{ consume(buffer) == 1 || consume(buffer) == 2 }}\n{MAIN}"
    );
    assert!(codes(&source).iter().any(|code| code == "SPX-O101"));
}

#[test]
fn conditionally_moved_operand_use_after_or_join_is_conditional() {
    let source = format!(
        "{HEADER}\n@id(\"flow.lazy_both\")\nfn lazy_both(flag: bool, buffer: own Buffer) -> bool {{ (flag && consume(buffer) == 1) || inspect(buffer) == 2 }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-O107"));
    assert!(!found.iter().any(|code| code == "SPX-O101"));
}

#[test]
fn move_as_match_scrutinee_invalidates_the_place() {
    let source = format!(
        "{HEADER}\n@id(\"flow.scrutinee\")\nfn scrutinee(buffer: own Buffer) -> i64 {{ let value = match consume(buffer) {{ 0 => 5, n => n, }}; inspect(buffer) + value }}\n{MAIN}"
    );
    assert!(codes(&source).iter().any(|code| code == "SPX-O101"));
}

#[test]
fn move_inside_refutable_match_guard_is_conditional() {
    let source = format!(
        "{HEADER}\n@id(\"flow.guard\")\nfn guarded(code: i64, buffer: own Buffer) -> i64 {{ let value = match code {{ n if n == consume(buffer) => 1, _ => 2, }}; inspect(buffer) + value }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-O107"));
    assert!(!found.iter().any(|code| code == "SPX-O101"));
}

#[test]
fn move_inside_branch_block_joins_conditionally() {
    let source = format!(
        "{HEADER}\n@id(\"flow.branch_block\")\nfn nested(flag: bool, buffer: own Buffer) -> i64 {{ let inner = if flag {{ let moved = consume(buffer); moved }} else {{ 0 }}; inspect(buffer) + inner }}\n{MAIN}"
    );
    assert!(codes(&source).iter().any(|code| code == "SPX-O107"));
}

#[test]
fn consuming_on_every_branch_then_using_after_join_is_definite() {
    let source = format!(
        "{HEADER}\n@id(\"flow.both_consume_then_use\")\nfn both(flag: bool, buffer: own Buffer) -> i64 {{ let value = if flag {{ consume(buffer) }} else {{ consume(buffer) }}; inspect(buffer) + value }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-O101"));
    assert!(!found.iter().any(|code| code == "SPX-O107"));
}

#[test]
fn consuming_on_exactly_one_branch_and_ending_there_is_valid() {
    let source = format!(
        "{HEADER}\n@id(\"flow.one_branch_ok\")\nfn one(flag: bool, buffer: own Buffer) -> i64 {{ if flag {{ consume(buffer) }} else {{ inspect(buffer) }} }}\n{MAIN}"
    );
    let found = diagnostics(&source);
    assert!(
        found.iter().all(|item| !item.severity.is_error()),
        "expected no ownership errors, got {found:?}"
    );
}

#[test]
fn alias_double_move_is_a_definite_error() {
    let source = format!(
        "{HEADER}\n@id(\"flow.alias\")\nfn alias(buffer: own Buffer) -> i64 {{ let first = buffer; let second = buffer; consume(first) + consume(second) }}\n{MAIN}"
    );
    let found = codes(&source);
    assert_eq!(
        found.iter().filter(|code| *code == "SPX-O101").count(),
        1,
        "exactly the second move is rejected"
    );
}

#[test]
fn while_loop_rejects_resource_ownership_changes_fail_closed() {
    let source = format!(
        "{HEADER}\n@id(\"flow.loop_move\")\nfn loop_move(flag: bool, buffer: own Buffer) -> i64 {{ let mut guard = flag; while guard && consume(buffer) == 1 {{ guard = false; guard }} 0 }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-T252"));
}

#[test]
fn resource_reassignment_stays_outside_explicit_mutation_v1() {
    let source = format!(
        "{HEADER}\n@id(\"flow.reassign\")\nfn reassign(other: own Buffer) -> i64 {{ let mut buffer = other; let first = consume(buffer); buffer = other; first + consume(buffer) }}\n{MAIN}"
    );
    let found = codes(&source);
    assert!(found.iter().any(|code| code == "SPX-U105"));
    assert!(found.iter().any(|code| code == "SPX-O101"));
}

#[test]
fn question_propagation_with_live_resource_binding_is_fail_closed() {
    let source = format!(
        "{HEADER}\n@id(\"flow.question\")\nfn question(buffer: own Buffer) -> Result<i64, i64> {{ let moved = buffer; let value = maybe()?; Ok(value + consume(moved)) }}\n@id(\"flow.maybe\")\nfn maybe() -> Result<i64, i64> {{ Ok(1) }}\n{MAIN}"
    );
    assert!(codes(&source).iter().any(|code| code == "SPX-T218"));
}

#[test]
fn borrowed_parameter_cannot_be_transferred_as_owned() {
    let source = format!(
        "{HEADER}\n@id(\"flow.borrow_transfer\")\nfn transfer(buffer: borrow Buffer) -> i64 {{ consume(buffer) }}\n{MAIN}"
    );
    assert!(codes(&source).iter().any(|code| code == "SPX-O102"));
}

const RECORDS: &str = r#"
@id("inner.type")
record Inner { @id("inner.payload") payload: Buffer, @id("inner.code") code: i64, }
@id("outer.type")
record Outer { @id("outer.left") left: Inner, @id("outer.right") right: Inner, }
@id("outer.inspect")
fn inspect_outer(value: borrow Outer) -> i64 { 1 }
"#;

/// The one refusal with `code` in a function with this signature and body, as
/// the source text at the refused use and at each related location.
fn located(code: &str, signature: &str, body: &str) -> (String, Vec<(String, String)>) {
    let source = format!(
        "{HEADER}{RECORDS}\n@id(\"flow.located\")\nfn located{signature}\n{{\n{body}\n}}\n{MAIN}"
    );
    let found = diagnostics(&source);
    let errors: Vec<_> = found
        .iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert_eq!(errors.len(), 1, "{found:?}");
    assert_eq!(errors[0].code, code, "{found:?}");
    let line = |line: usize| source.lines().nth(line - 1).unwrap().trim().to_owned();
    let related = errors[0]
        .shown_related()
        .map(|location| (line(location.span.line), location.label))
        .collect();
    (line(errors[0].span.unwrap().line), related)
}

fn rows(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(line, label)| ((*line).to_owned(), (*label).to_owned()))
        .collect()
}

/// #3986: a read of a Copy field and a borrow are not the transfer.
#[test]
fn a_nested_partial_move_names_the_field_transfer() {
    let (refused, related) = located(
        "SPX-O109",
        "(value: own Outer) -> i64",
        "let code = value.left.code;\nlet seen = inspect_outer(value);\n\
         let first = consume(value.left.payload);\nlet other = consume(value.right.payload);\n\
         let last = inspect_outer(value);\ncode + seen + first + other + last",
    );
    assert_eq!(refused, "let last = inspect_outer(value);");
    assert_eq!(
        related,
        rows(&[(
            "let first = consume(value.left.payload);",
            "`value.left.payload` was moved here"
        )])
    );
}

#[test]
fn a_join_names_the_transfer_of_each_alternative() {
    let (refused, related) = located(
        "SPX-O109",
        "(flag: bool, value: own Outer) -> i64",
        "let moved = if flag {\nconsume(value.left.payload)\n} else {\n\
         consume(value.right.payload)\n};\nmoved + inspect_outer(value)",
    );
    assert_eq!(refused, "moved + inspect_outer(value)");
    assert_eq!(
        related,
        rows(&[
            (
                "consume(value.left.payload)",
                "`value.left.payload` was moved here"
            ),
            (
                "consume(value.right.payload)",
                "`value.right.payload` was moved here"
            ),
        ])
    );
}

#[test]
fn conditional_moves_name_the_path_that_transfers() {
    let (_, field) = located(
        "SPX-O110",
        "(flag: bool, value: own Outer) -> i64",
        "let moved = if flag {\nconsume(value.left.payload)\n} else { 0 };\n\
         moved + consume(value.left.payload)",
    );
    assert_eq!(
        field,
        rows(&[(
            "consume(value.left.payload)",
            "`value.left.payload` is moved here on one path"
        )])
    );
    let (_, whole) = located(
        "SPX-O107",
        "(flag: bool, buffer: own Buffer) -> i64",
        "let moved = if flag {\nconsume(buffer)\n} else {\ninspect(buffer)\n};\n\
         moved + inspect(buffer)",
    );
    assert_eq!(
        whole,
        rows(&[("consume(buffer)", "`buffer` is moved here on one path")])
    );
}

/// The borrow after the move is refused, and it is not what took the value.
#[test]
fn a_whole_move_names_the_transfer_and_not_an_earlier_borrow() {
    let (refused, related) = located(
        "SPX-O101",
        "(buffer: own Buffer) -> i64",
        "let taken = buffer;\nlet size = inspect(taken);\nlet late = inspect(buffer);\n\
         size + late",
    );
    assert_eq!(refused, "let late = inspect(buffer);");
    assert_eq!(
        related,
        rows(&[("let taken = buffer;", "`buffer` was moved here")])
    );
}

/// #3986: a `let` without an annotation takes the type of the moved parameter.
#[test]
fn inferred_place_of_a_parameter_names_the_nested_transfer() {
    let (refused, related) = located(
        "SPX-O109",
        "(value: own Outer) -> i64",
        "let held = value;\nlet taken = held.left;\nlet first = consume(taken.payload);\n\
         let last = inspect_outer(held);\nfirst + last",
    );
    assert_eq!(refused, "let last = inspect_outer(held);");
    assert_eq!(
        related,
        rows(&[("let taken = held.left;", "`held.left` was moved here")])
    );
}

#[test]
fn inferred_place_names_the_branch_that_transfers() {
    let (refused, related) = located(
        "SPX-O110",
        "(flag: bool, value: own Outer) -> i64",
        "let held = value;\nlet moved = if flag {\nconsume(held.left.payload)\n} else { 0 };\n\
         moved + consume(held.left.payload)",
    );
    assert_eq!(refused, "moved + consume(held.left.payload)");
    assert_eq!(
        related,
        rows(&[(
            "consume(held.left.payload)",
            "`held.left.payload` is moved here on one path"
        )])
    );
}

#[test]
fn inferred_place_of_a_parameter_field_names_the_transfer() {
    let (refused, related) = located(
        "SPX-O109",
        "(value: own Outer) -> i64",
        "let held = value.left;\nlet first = consume(held.payload);\n\
         let second = consume(held.payload);\nfirst + second",
    );
    assert_eq!(refused, "let second = consume(held.payload);");
    assert_eq!(
        related,
        rows(&[(
            "let first = consume(held.payload);",
            "`held.payload` was moved here"
        )])
    );
}

/// The Copy field is read into a `let` first, and that read moves nothing.
#[test]
fn inferred_place_skips_a_copy_field_before_the_transfer() {
    let (refused, related) = located(
        "SPX-O109",
        "(value: own Outer) -> i64",
        "let held = value;\nlet code = held.left.code;\n\
         let first = consume(held.left.payload);\nlet last = inspect_outer(held);\n\
         code + first + last",
    );
    assert_eq!(refused, "let last = inspect_outer(held);");
    assert_eq!(
        related,
        rows(&[(
            "let first = consume(held.left.payload);",
            "`held.left.payload` was moved here"
        )])
    );
}

/// Two bindings of the alias name, or a second binding of the parameter name,
/// leave the type of the alias unproven.
#[test]
fn inferred_place_stays_silent_when_a_name_is_ambiguous() {
    let (refused, related) = located(
        "SPX-O109",
        "(flag: bool, value: own Outer) -> i64",
        "let early = if flag {\nlet held = value.left;\nconsume(held.payload)\n} else { 0 };\n\
         let held = value.right;\nlet first = consume(held.payload);\n\
         let second = consume(held.payload);\nearly + first + second",
    );
    assert_eq!(refused, "let second = consume(held.payload);");
    assert_eq!(related, rows(&[]));

    let source = format!(
        "{HEADER}{RECORDS}\n@id(\"flow.shadowed\")\nfn shadowed(value: own Outer) -> i64\n{{\n\
         let value = 1;\nlet held = value;\nlet first = consume(held.left.payload);\n\
         let last = inspect_outer(held);\nfirst + last\n}}\n{MAIN}"
    );
    let found = diagnostics(&source);
    assert!(
        found.iter().any(|item| item.code == "SPX-T209"),
        "{found:?}"
    );
    let partial = found
        .iter()
        .find(|item| item.code == "SPX-O109")
        .unwrap_or_else(|| panic!("{found:?}"));
    assert_eq!(partial.shown_related().count(), 0, "{partial}");
}

/// The refusal of a use after a move names the transfer before it (#3036).
#[test]
fn a_use_after_a_move_names_the_use_before_it() {
    let source = format!(
        "{HEADER}\n@id(\"flow.twice\")\nfn twice(buffer: own Buffer) -> i64\n{{\n    \
         let first = consume(buffer);\n    let second = consume(buffer);\n    \
         first + second\n}}\n{MAIN}"
    );
    let found = diagnostics(&source);
    let moved = found
        .iter()
        .find(|item| item.code == "SPX-O101")
        .unwrap_or_else(|| panic!("{found:?}"));
    let refused = moved.span.unwrap().line;
    let related: Vec<_> = moved.shown_related().collect();
    assert_eq!(related.len(), 1, "{moved}");
    assert_eq!(related[0].span.line + 1, refused, "{moved}");
    assert!(
        related[0].label.contains("`buffer` was moved here"),
        "{moved}"
    );
}
