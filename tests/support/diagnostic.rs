//! Diagnostic membership checks shared by integration harnesses.
use semaprax::diagnostic::Diagnostic;

/// Use only where the contract permits additional diagnostics in any order.
#[track_caller]
pub(crate) fn assert_code<T>(result: Result<T, Vec<Diagnostic>>, expected: &str) {
    let Err(errors) = result else {
        panic!("expected {expected}, operation succeeded");
    };
    assert!(
        errors.iter().any(|error| error.code == expected),
        "expected {expected}, got {errors:?}"
    );
}
