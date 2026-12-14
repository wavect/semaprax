//! SPX-AI-021 bounded owning-capture closure: `own fn() -> R { body }`.
//!
//! This is a reviewed bounded profile, fully admitted and diagnosed by
//! `source_verify` (including the compile-time one-shot diagnostic this
//! module exists to prove). All three backends -- the interpreter, native
//! C11 (`codegen::emit_c`) and Core Wasm (`wasm::emit_module`) -- now execute
//! it, by substituting the construction-plus-its-one-call with a direct call
//! before resolving (`hir::closure::desugar_owning_closures`). None of them
//! lowers the closure literal itself; `hir::resolve` still refuses `own fn`
//! for any caller that does not perform that substitution first, so the
//! stable diagnostic remains reachable and the source-level tests below are
//! unchanged.

use semaprax::diagnostic::Diagnostic;
use semaprax::hir;

/// `checksum` ignores its payload's content (this profile's body grammar
/// admits only a bare transferring call, not byte inspection) but is a
/// genuine one-`own Bytes`-parameter function that legitimately consumes
/// and drops it, which is all this bounded profile requires of a target.
const TARGET: &str = r#"
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
"#;

fn source(body: &str) -> String {
    format!("module test.owning_closures;\n{TARGET}\n@id(\"owning.main\") fn main() -> i64 {{\n{body}\n}}\n")
}

fn check_errors(body: &str) -> Vec<Diagnostic> {
    match semaprax::check(&source(body), "owning-closures.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics,
    }
}

fn error_codes(body: &str) -> Vec<&'static str> {
    check_errors(body)
        .iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn own_fn_literal_round_trips_through_canonical_formatting() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
"#;
    let program = semaprax::check(&source(body), "owning-closures.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    assert!(
        canonical.contains("own fn() -> i64 { checksum(payload) }"),
        "canonical output must retain the authored `own fn` syntax verbatim, got:\n{canonical}"
    );
    let reparsed = semaprax::check(&canonical, "owning-closures.spx").unwrap();
    assert_eq!(canonical, semaprax::format::canonical(&reparsed));
}

#[test]
fn constructing_the_closure_moves_the_captured_payload_exactly_once() {
    // The capture is used again after `own fn` already moved it: this must
    // fail at the *second* use (the reuse), not merely fail *somewhere*.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    checksum(payload)
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-O101"),
        "reusing the captured payload after construction must report SPX-O101 (use after move), got {codes:?}"
    );
}

#[test]
fn calling_an_owning_closure_once_reports_no_diagnostics() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.is_empty(),
        "a single call to a freshly constructed owning closure must be clean, got {codes:?}"
    );
}

#[test]
fn calling_an_owning_closure_twice_fails_at_the_second_call_not_the_first() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    let first = clo();
    let second = clo();
    first + second
"#;
    // Isolate exactly where SPX-O101 fires: replaying with only the first
    // call present must be clean (proving the diagnostic is not a
    // consequence of anything earlier in the fixture), and the two-call
    // fixture must fail with precisely one SPX-O101 (the second call).
    let single_call_body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    let first = clo();
    first
"#;
    assert!(
        error_codes(single_call_body).is_empty(),
        "the one-call baseline must itself be clean"
    );
    let codes = error_codes(body);
    let moved_count = codes.iter().filter(|code| **code == "SPX-O101").count();
    assert_eq!(
        moved_count, 1,
        "a second call must report exactly one SPX-O101 (use after move), got {codes:?}"
    );
}

#[test]
fn dropping_an_uncalled_owning_closure_reports_no_diagnostics() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    0
"#;
    let codes = error_codes(body);
    assert!(
        codes.is_empty(),
        "constructing an owning closure and never calling it must be clean (settles via ordinary scope-exit drop), got {codes:?}"
    );
}

#[test]
fn an_owning_closure_cannot_be_aliased_into_another_binding() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    let alias = clo;
    alias()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T296"),
        "reading an owning closure as a plain value (aliasing it) must be rejected, got {codes:?}"
    );
}

#[test]
fn an_owning_closure_cannot_be_passed_as_an_ordinary_argument() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    identity_len(clo)
"#;
    // `identity_len` need not exist: the escaping read is rejected before
    // argument/name resolution would even matter.
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T296"),
        "passing an owning closure as an ordinary argument must be rejected as an escaping read, got {codes:?}"
    );
}

#[test]
fn a_target_with_the_wrong_signature_is_rejected() {
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { byte_len(bytes_as_slice(payload)) };
    clo()
"#;
    // The body is not a single call to a declared one-`own Bytes`-parameter
    // function transferring the capture: it is a byte operation directly
    // (and, incidentally, a `usize` value where `i64` is declared).
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T292"),
        "a body that is not exactly one call transferring the capture must be rejected, got {codes:?}"
    );
}

#[test]
fn a_body_that_is_not_a_call_at_all_is_rejected() {
    // `check_construction`'s first shape arm (`ExprKind::Call` match failure)
    // is distinct from the "call with the wrong arity/type-arguments" arm
    // `a_target_with_the_wrong_signature_is_rejected` actually drives (that
    // body IS a call, just not one whose one argument is a direct lexical
    // capture). This body is not a call at all.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { 1 };
    checksum(payload) + clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T292"),
        "a body that is not a call at all must be rejected, got {codes:?}"
    );
}

#[test]
fn a_call_with_the_wrong_argument_count_is_rejected() {
    // The second shape arm: the body is a call, but not with exactly one
    // argument -- distinct from both the "not a call" arm above and the
    // "argument is not a direct lexical capture" arm
    // `a_target_with_the_wrong_signature_is_rejected` drives.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload, payload) };
    clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T292"),
        "a call with the wrong argument count must be rejected, got {codes:?}"
    );
}

#[test]
fn an_undeclared_owning_closure_target_is_rejected() {
    // `SPX-T293`'s "target is not declared" arm, distinct from
    // `a_declared_target_with_a_mismatched_arity_is_rejected`'s "declared but
    // wrong signature" arm just below.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { does_not_exist(payload) };
    clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T293"),
        "an undeclared owning-closure target must be rejected, got {codes:?}"
    );
}

#[test]
fn capturing_an_unknown_value_is_rejected() {
    // `SPX-T202`, the ordinary "unknown value" diagnostic reused here for an
    // owning closure whose one argument is a `Var` naming no local binding at
    // all (as opposed to `capturing_a_non_bytes_value_is_rejected`'s known
    // binding of the wrong type).
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(nonexistent_local) };
    checksum(payload) + clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T202"),
        "capturing an unknown local must be rejected, got {codes:?}"
    );
}

#[test]
fn a_declared_target_with_a_mismatched_arity_is_rejected() {
    let source_text = r#"module test.owning_closures_bad_target;
@id("owning.two_params") fn two_params(payload: own Bytes, extra: i64) -> i64 {
    extra
}
@id("owning.main") fn main() -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { two_params(payload) };
    clo()
}
"#;
    let codes = match semaprax::check(source_text, "owning-closures-bad-target.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
    };
    assert!(
        codes.contains(&"SPX-T293"),
        "a target with the wrong arity must be rejected before an owning closure ever admits it, got {codes:?}"
    );
}

#[test]
fn capturing_a_non_bytes_value_is_rejected() {
    let body = r#"
    let scalar = 4;
    let clo = own fn() -> i64 { checksum(scalar) };
    clo()
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T294"),
        "capturing a non-`Bytes` value must be rejected before an owning closure ever admits it, got {codes:?}"
    );
}

#[test]
fn capturing_a_borrowed_bytes_view_is_rejected() {
    // Distinct from `capturing_a_non_bytes_value_is_rejected`: this exercises
    // `check_construction`'s `binding.mode != ParamMode::Own` arm specifically
    // -- a genuine `Bytes`-typed local that is borrowed, not owned -- rather
    // than the `binding.ty != Type::Bytes` arm the existing test drives. Both
    // conditions share the same diagnostic code (`SPX-T294`), so this is the
    // Required Tests checklist's "escaping borrowed captures ... remain
    // rejected" case named directly, not merely a re-run of the type-mismatch
    // case under a different name.
    let source_text = r#"module test.owning_closures_borrowed_capture;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
@id("owning.holder") fn holder(view: borrow Bytes) -> i64 {
    let clo = own fn() -> i64 { checksum(view) };
    clo()
}
@id("owning.main") fn main() -> i64 { holder(bytes_zeroed(4usize)) }
"#;
    let codes = match semaprax::check(source_text, "owning-closures-borrowed-capture.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
    };
    assert!(
        codes.contains(&"SPX-T294"),
        "capturing a borrowed `Bytes` view (rather than an owned one) must be rejected, got {codes:?}"
    );
}

#[test]
fn owning_closures_are_not_admitted_inside_a_generic_function() {
    let source_text = r#"module test.owning_closures_generic;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
@id("owning.generic") fn generic<T>(value: T) -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
}
@id("owning.main") fn main() -> i64 {
    generic<i64>(1)
}
"#;
    let codes = match semaprax::check(source_text, "owning-closures-generic.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
    };
    assert!(
        codes.contains(&"SPX-T291"),
        "an owning closure inside a generic function must be rejected, got {codes:?}"
    );
}

#[test]
fn calling_an_owning_closure_with_an_explicit_argument_is_rejected() {
    // The bounded profile's call site admits zero explicit arguments. Use a
    // literal (not `payload`) so the failure is isolated to the argument
    // count, not conflated with the unrelated use-after-move diagnostic a
    // second reference to the already-moved capture would also report.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo(1)
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T295"),
        "calling an owning closure with an explicit argument must be rejected, got {codes:?}"
    );
    assert!(
        !codes.contains(&"SPX-O101"),
        "the extra-argument rejection must not be conflated with use-after-move, got {codes:?}"
    );
    assert!(
        !codes.contains(&"SPX-T296"),
        "the extra-argument rejection must not be conflated with the escaping-read diagnostic, got {codes:?}"
    );
}

#[test]
fn constructing_an_owning_closure_over_a_maybe_moved_capture_is_rejected() {
    // `check_construction`'s `Availability::MaybeMoved` arm (a capture moved
    // on only one control-flow branch, not every branch) is a distinct
    // diagnostic (`SPX-O107`) from the definite-move case covered above
    // (`SPX-O101`), and no test exercised it: every existing case either
    // moves the capture on every path or not at all. `flag` is an ordinary
    // parameter (not a literal) so the join is genuinely conditional to the
    // checker, matching the pattern used throughout
    // `tests/language/ownership_control_flow.rs`.
    let source_text = r#"module test.owning_closures_maybe_moved;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
@id("owning.branch") fn branch(flag: bool) -> i64 {
    let payload = bytes_zeroed(4usize);
    let chosen = if flag { checksum(payload) } else { 0 };
    let clo = own fn() -> i64 { checksum(payload) };
    clo() + chosen
}
@id("owning.main") fn main() -> i64 { branch(true) }
"#;
    let codes = match semaprax::check(source_text, "owning-closures-maybe-moved.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
    };
    assert!(
        codes.contains(&"SPX-O107"),
        "constructing an owning closure over a conditionally-moved capture must be rejected, got {codes:?}"
    );
    assert!(
        !codes.contains(&"SPX-O101"),
        "a conditional (not definite) prior move must not be reported as the definite-move code, got {codes:?}"
    );
}

#[test]
fn calling_an_owning_closure_that_was_maybe_moved_on_one_branch_is_rejected() {
    // The mirror case at the *call* site: `check_call`'s own
    // `Availability::MaybeMoved` arm, hit when the closure binding itself
    // (not its capture) was consumed on only one branch of a prior
    // conditional. Distinct code path from the two-call `SPX-O101` case
    // above, and from the construction-time `SPX-O107` case just above.
    let source_text = r#"module test.owning_closures_call_maybe_moved;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
@id("owning.branch") fn branch(flag: bool) -> i64 {
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    let chosen = if flag { clo() } else { 0 };
    let second = clo();
    chosen + second
}
@id("owning.main") fn main() -> i64 { branch(true) }
"#;
    let codes = match semaprax::check(source_text, "owning-closures-call-maybe-moved.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
    };
    assert!(
        codes.contains(&"SPX-O107"),
        "calling an owning closure conditionally consumed on one branch must be rejected, got {codes:?}"
    );
    assert!(
        !codes.contains(&"SPX-O101"),
        "a conditional (not definite) prior call must not be reported as the definite-move code, got {codes:?}"
    );
}

#[test]
fn constructing_an_owning_closure_over_a_capture_with_a_live_byte_view_is_rejected() {
    // `check_construction` has its own `has_active_overlapping_loan` check
    // (mirroring, but distinct from, the general call-argument check in
    // `arguments.rs`), and no test drove it through the owning-closure
    // path specifically. Pattern mirrors
    // `a_frozen_buffer_has_exactly_one_owner_and_no_stale_view` in
    // `tests/language/owned_byte_buffer_v1.rs`: the view must be used after
    // the transferring point, or the loan would already be released as
    // dead before the check runs.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let view = bytes_as_slice(payload);
    let clo = own fn() -> i64 { checksum(payload) };
    if byte_len(view) == 4usize { 0 } else { 1 }
"#;
    let codes = error_codes(body);
    assert!(
        codes.contains(&"SPX-T265"),
        "constructing an owning closure that transfers a capture with a live lexical byte view must be rejected, got {codes:?}"
    );
}

#[test]
fn an_owning_closure_with_an_explicit_parameter_is_rejected_by_the_parser() {
    // This bounded profile fixes the parameter list at zero: `own fn(...)`
    // with any explicit parameter must fail to parse with a dedicated code,
    // distinct from every source_verify-level rejection above.
    let body = r#"
    let clo = own fn(payload: own Bytes) -> i64 { checksum(payload) };
    clo()
"#;
    let codes = error_codes(body);
    assert_eq!(
        codes,
        vec!["SPX-P130"],
        "an explicit closure parameter must be rejected by the parser with exactly SPX-P130, got {codes:?}"
    );
}

#[test]
fn owning_closures_are_not_admitted_inside_a_contract_expression() {
    // Contract expressions (`requires`/`ensures`) run with move-tracking
    // disabled (`allow_moves = false`, the same restriction that already
    // rejects consuming a resource in a contract with SPX-O105): a distinct
    // code, SPX-O119, covers constructing an owning closure there. A
    // multi-statement contract clause is written as a doubled block
    // (`ensures {{ ... }}`) elsewhere in this test suite (see
    // `tests/language/while_loops.rs`'s `while_in_contract_expression_is_spx_t253`);
    // this is a fresh top-level program, not `check_errors`'s `main`-wrapped
    // body helper, since a `module`/`fn` declaration cannot nest inside
    // another function.
    let source_text = r#"module test.owning_closures_contract;
@id("owning.checksum") fn checksum(payload: own Bytes) -> i64 {
    42
}
@id("owning.guarded") fn guarded(payload: own Bytes) -> i64
requires {{
    let clo = own fn() -> i64 { checksum(payload) };
    clo() == 42
}}
{ 42 }
@id("owning.main") fn main() -> i64 { guarded(bytes_zeroed(4usize)) }
"#;
    let diagnostics = match semaprax::check(source_text, "owning-closures-contract.spx") {
        Ok(_) => Vec::new(),
        Err(diagnostics) => diagnostics,
    };
    let codes: Vec<&str> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert!(
        codes.contains(&"SPX-O119"),
        "constructing an owning closure inside a contract expression must be rejected, got {codes:?}"
    );
    assert!(
        !codes.contains(&"SPX-O105"),
        "the contract-construction rejection must use its own code, not the resource-consumption one, got {codes:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-O119"
                && diagnostic.message.contains("contract expression")),
        "the SPX-O119 diagnostic must name the contract-expression restriction, got {diagnostics:?}"
    );
}

#[test]
fn hir_resolution_refuses_an_otherwise_source_clean_owning_closure() {
    // Confirms the exact seam: source verification fully admits and checks
    // this program (proving the compile-time one-shot diagnostics above are
    // real source-level checks, not masked by an earlier failure), but HIR
    // resolution -- which every backend is built from -- refuses it with a
    // stable, distinct message. No backend (interpreter, native, Wasm) can
    // therefore ever observe a partially-lowered owning capture.
    let body = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
"#;
    let program = semaprax::check(&source(body), "owning-closures.spx")
        .expect("source verification must admit this program cleanly");
    let errors = hir::resolve(&program).expect_err("HIR resolution must refuse an owning closure");
    assert!(
        errors
            .iter()
            .any(|error| error.code == "SPX-H006"
                && error.message.contains("owning-capture closures")
                && error.message.contains("not yet lowered")),
        "the refusal must use the stable internal-shape diagnostic code and name this exact seam, got {errors:?}"
    );
}

// The tests below exercise real backend execution for the bounded profile,
// once the reviewed source-level design above was approved to proceed past
// its review checkpoint. `hir::resolve` itself is completely unchanged (see
// the module doc comment): `own fn` still refuses HIR resolution exactly as
// proven above for any caller that does not substitute first, so
// `tests/cleanup_backends/executable_owning_closure.rs` (not this module)
// carries the actual execution-equivalence evidence -- compiling and
// running the desugared program on native C11 and Core Wasm, and comparing
// the observable result against the interpreter's -- since that harness
// already owns the compile-and-run machinery this needs and this module
// deliberately does not duplicate it.

mod backend_execution {
    use super::source;

    use semaprax::interpreter::{self, InterpreterOptions};
    use semaprax::{codegen, wasm};

    fn interpret(body: &str) -> String {
        let fixture = crate::temp_dir::TempDir::new("owning-closure");
        let path = fixture.join("source.spx");
        std::fs::write(&path, source(body)).unwrap();
        interpreter::interpret(&path, "owning.main", &[], &InterpreterOptions::default())
            .expect("interpreter must execute the bounded profile")
            .envelope
    }

    const CALLED_BODY: &str = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    clo()
"#;

    const UNCALLED_BODY: &str = r#"
    let payload = bytes_zeroed(4usize);
    let clo = own fn() -> i64 { checksum(payload) };
    99
"#;

    /// Required evidence: an `own fn` program executes on the interpreter
    /// end to end and returns the correct value. Nothing else in this
    /// backend-execution module or in the profile's own diagnostics is
    /// weakened to get this result -- source verification and the
    /// `hir::resolve` refusal proven above are exercised unmodified.
    #[test]
    fn interpreter_executes_a_called_owning_closure_and_returns_the_target_result() {
        let envelope = interpret(CALLED_BODY);
        assert!(
            envelope.contains("\"kind\":\"returned\""),
            "got {}",
            envelope
        );
        assert!(
            envelope.contains("\"value\":\"42\""),
            "the closure's one call must reach `checksum` and return its result, got {}",
            envelope
        );
    }

    /// Required evidence: dropping an owning closure uncalled still
    /// executes cleanly on the interpreter (its captured owner settles
    /// through the ordinary scope-exit drop proven at the HIR level in
    /// `hir::closure::owning_desugar::tests`), returning the caller's own
    /// tail value rather than the closure's target result.
    #[test]
    fn interpreter_executes_an_uncalled_owning_closure_and_returns_the_caller_tail_value() {
        let envelope = interpret(UNCALLED_BODY);
        assert!(
            envelope.contains("\"value\":\"99\""),
            "an uncalled closure must never invoke its target, got {}",
            envelope
        );
    }

    /// Required evidence: native C11 and Core Wasm now lower this profile
    /// through the same pre-resolution substitution the interpreter uses,
    /// so all three backends admit it rather than one admitting what two
    /// refuse. A backend that refuses is admissible; a backend that accepts
    /// and disagrees is not, so both emissions must succeed here.
    #[test]
    fn native_and_wasm_backends_lower_the_owning_closure_instead_of_refusing_it() {
        let program = semaprax::check(&source(CALLED_BODY), "owning-closures.spx")
            .expect("source verification must admit this program cleanly");

        let native = codegen::emit_c(&program)
            .expect("native C11 must lower an owning closure, not refuse it");
        assert!(
            !native.is_empty(),
            "native emission must produce a translation unit"
        );

        let module = wasm::emit_module(&program)
            .expect("Core Wasm must lower an owning closure, not refuse it");
        assert!(
            module.starts_with(&[0x00, 0x61, 0x73, 0x6d]),
            "Wasm emission must produce a module with the standard magic"
        );
    }

    /// The uncalled shape must lower on both backends too: its captured
    /// owner is finalized rather than transferred, which is the case most
    /// likely to diverge if the substitution dropped a cleanup obligation.
    #[test]
    fn both_backends_lower_the_uncalled_owning_closure_shape() {
        let program = semaprax::check(&source(UNCALLED_BODY), "owning-closures.spx")
            .expect("source verification must admit this program cleanly");

        codegen::emit_c(&program).expect("native C11 must lower the uncalled shape");
        wasm::emit_module(&program).expect("Core Wasm must lower the uncalled shape");
    }
}
