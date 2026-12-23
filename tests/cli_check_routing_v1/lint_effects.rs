//! SPX-LINT019: a declared effect of the host that nothing needs.
use super::*;

const EFFECTS: &str = r#"module p.n019;
permit { audit.write, process.environment.read, process.stdout.write }
@id("w") fn w(b: borrow Bytes) -> usize uses { process.stdout.write } { stdout_append(bytes_as_slice(b)) }
@id("n") fn n(b: borrow Bytes) -> usize uses { process.environment.read, process.stdout.write } { w(b) } //!
@id("s") fn s(v: i64) -> i64 uses { process.stdout.write } { v + 1 } //!
@id("e") fn e() -> usize uses { process.environment.read } { env_len() }
@id("c") fn c() -> usize uses { process.environment.read } { e() }
@id("a") fn a(v: i64) -> i64 uses { audit.write } { v + 1 }
@id("app.main") fn main() -> i64 uses { process.stdout.write } { 0 }
"#;

#[test]
fn lint_reports_only_effects_that_nothing_needs() {
    marked_findings(
        EFFECTS,
        "SPX-LINT019",
        &["process.environment.read", "process.stdout.write"],
        &["unneeded effect process.stdout.write"],
    );
}
