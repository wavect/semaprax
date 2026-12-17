//! Process assertions shared by the physical fixture tests.

use std::process::Output;

/// Require that a fixture tool succeeded, reporting both streams otherwise.
pub(crate) fn success(output: Output) -> Output {
    assert!(
        output.status.success(),
        "{}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}
