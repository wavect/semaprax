use super::*;

fn write_temp(source: &str) -> crate::test_source::TempSource {
    crate::test_source::TempSource::write(source, "property-tests")
}

const VALID_SOURCE: &str = r#"
module test.probe;

@id("probe.ok")
fn ok(value: i64) -> bool
    ensures result == true
{
    true
}

@id("app.main")
fn main() -> i64
    ensures result == 1
{
    if ok(3) { 1 } else { 0 }
}
"#;

#[test]
fn options_reject_out_of_bounds_values() {
    assert!(PropertyTestOptions::new(0, 8, DEFAULT_MAX_BYTES, 1).is_err());
    assert!(PropertyTestOptions::new(MAX_CASES_LIMIT + 1, 8, DEFAULT_MAX_BYTES, 1).is_err());
    assert!(PropertyTestOptions::new(8, 0, DEFAULT_MAX_BYTES, 1).is_err());
    assert!(PropertyTestOptions::new(8, MAX_FUNCTIONS_LIMIT + 1, DEFAULT_MAX_BYTES, 1).is_err());
    assert!(PropertyTestOptions::new(8, 8, 512, 1).is_err());
    assert!(PropertyTestOptions::new(8, 8, graph::MAX_AGENT_CONTEXT_BYTES + 1, 1).is_err());
    assert!(PropertyTestOptions::new(1, 1, graph::MIN_AGENT_CONTEXT_BYTES, u64::MAX).is_ok());
}

#[test]
fn defaults_are_stable() {
    let options = PropertyTestOptions::default();
    assert_eq!(options.max_cases, 64);
    assert_eq!(options.max_functions, 64);
    assert_eq!(options.max_bytes, 64 * 1024);
    assert_eq!(options.seed, DEFAULT_SEED);
}

#[test]
fn lattice_covers_boundaries_before_sampling() {
    let mut state = parameter_stream_seed(DEFAULT_SEED, 0, 0);
    assert_eq!(input_value(InputKind::Int, &mut state, 0), Value::Int(0));
    assert_eq!(
        input_value(InputKind::Int, &mut state, 7),
        Value::Int(i64::MIN)
    );
    assert_eq!(
        input_value(InputKind::Bool, &mut state, 0),
        Value::Bool(true)
    );
    assert_eq!(
        input_value(InputKind::Bool, &mut state, 1),
        Value::Bool(false)
    );
}

#[test]
fn parse_errors_surface_as_diagnostics() {
    let path = write_temp("this is not semaprax");
    let outcome = generate(&path, &PropertyTestOptions::default());
    assert!(outcome.is_err());
}

#[test]
fn verification_errors_fail_closed() {
    let source = r#"
module test.probe;

@id("probe.bad")
fn bad(value: i64) -> i64
    ensures result == missing
{
    value
}
"#;
    let path = write_temp(source);
    let outcome = generate(&path, &PropertyTestOptions::default());
    let errors = outcome.expect_err("verification errors must fail closed");
    assert!(errors.iter().any(|item| item.severity.is_error()));
}

#[test]
fn drift_after_parse_fails_closed() {
    let path = write_temp(VALID_SOURCE);
    let mut mutate = |_phase: HookPhase, canonical: &Path| {
        let mut current = std::fs::read_to_string(canonical)?;
        current.push('\n');
        std::fs::write(canonical, current)
    };
    let outcome = generate_with_hook(&path, &PropertyTestOptions::default(), None, &mut mutate);
    assert!(outcome.is_err(), "drift after parse must reject the report");
}

#[test]
fn clean_hooks_preserve_success() {
    let path = write_temp(VALID_SOURCE);
    let mut noop = |_phase, _canonical: &Path| Ok(());
    let outcome = generate_with_hook(&path, &PropertyTestOptions::default(), None, &mut noop);
    let report = outcome.expect("clean hooks must not interfere");
    assert!(report.contains(SCHEMA));
}
