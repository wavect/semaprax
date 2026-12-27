//! Issue #102: `std.core`, `std.num`, `std.num.overflow`, `std.random`,
//! `std.time`, and `std.test` each claim `interpreter`, `native-c11`, and
//! `core-wasm` in `std/packages.json`, but none of them has ever had a
//! dedicated test that exercises `run_examples_and_conformance` for its
//! module the way `std.format`, `std.log`, `std.io`, and the other
//! `*_execute_on_all_three_backends` tests do. Absent such a test, the only
//! thing that would ever run these six packages' conformance (tests.spx)
//! closures on native C11 and Core Wasm is the single ~39-package
//! `examples_and_conformance_return_zero_on_interpreter_native_and_wasm`
//! sweep, which this host cannot run (see `AGENTS.md`/`CLAUDE.md`: it needs
//! well over 10 GB). So today their per-backend claim is unverified in
//! practice, exactly like `std.db`/`std.jobs` were before
//! `db_jobs_backend_audit.rs`.
//!
//! This test reuses the same `run_examples_and_conformance` machinery,
//! filtered to these six packages, so it is cheap enough to run standalone.
use super::*;

#[test]
fn core_num_random_time_test_execute_on_all_three_backends() {
    if cfg!(windows) {
        return;
    }
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|p| {
                matches!(
                    p.module.as_str(),
                    "std.core"
                        | "std.num"
                        | "std.num.overflow"
                        | "std.random"
                        | "std.time"
                        | "std.test"
                )
            })
            .collect(),
    );
}

// Import just the conversion. The calendar validator is a transitive
// dependency through its first precondition, even with no other time API.
#[test]
fn utc_consumer_keeps_both_calendar_and_second_guards() {
    let dir = temporary("utc-guards");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let manifest = dir.join("semaprax.toml");
    std::fs::write(
        &manifest,
        r#"schema = "semaprax.manifest.v1"

[package]
name = "utc-consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
std.time = "=0.1.0"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("src/app.spx"),
        "module consumer.app;\n\n@id(\"consumer.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    for (args, expected) in [
        ("2000, 2, 29, 0", Some(951782400)),
        ("1900, 2, 29, 0", None),
        ("1970, 1, 1, 86400", None),
        ("1970, 1, 1, -1", None),
    ] {
        let snippet = format!(
            r#"module consumer.tests;
use function @id("std.time.unix_seconds") from std.time as unix_seconds;
@id("consumer.tests.main") fn main() -> i64 {{ unix_seconds({args}) }}"#
        );
        let ast = semaprax::parse(&snippet, "tests.spx").unwrap();
        std::fs::write(dir.join("src/tests.spx"), format::canonical(&ast)).unwrap();
        project::with_authenticated_project(&manifest, |snapshot| {
            let result = snapshot.execute_test(&project::ProjectExecutionOptions::default())?;
            match (expected, result.outcome()) {
                (Some(value), project::ProjectExecutionOutcome::Returned(actual)) => {
                    assert_eq!(value, *actual)
                }
                (None, project::ProjectExecutionOutcome::LanguageFailure(status)) => {
                    assert_eq!(
                        status.domain_id(),
                        semaprax::conformance::CONTRACT_STATUS_DOMAIN_V1
                    );
                    assert_eq!(
                        status.code(),
                        semaprax::conformance::CONTRACT_REQUIRES_FALSE_CODE
                    );
                }
                (_, actual) => panic!("unix_seconds({args}): {actual:?}"),
            }
            Ok(())
        })
        .unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_day_index_consumer_refuses_offsets_of_a_whole_day() {
    let dir = temporary("local-day-guards");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let manifest = dir.join("semaprax.toml");
    std::fs::write(
        &manifest,
        r#"schema = "semaprax.manifest.v1"

[package]
name = "local-day-consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
std.time = "=0.1.0"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("src/app.spx"),
        "module consumer.app;\n\n@id(\"consumer.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    for offset in [-1440, 1440] {
        let snippet = format!(
            r#"module consumer.tests;
use function @id("std.time.local_day_index") from std.time as local_day_index;
@id("consumer.tests.main") fn main() -> i64 {{ local_day_index(0, {offset}) }}"#
        );
        let ast = semaprax::parse(&snippet, "tests.spx").unwrap();
        std::fs::write(dir.join("src/tests.spx"), format::canonical(&ast)).unwrap();
        project::with_authenticated_project(&manifest, |snapshot| {
            let result = snapshot.execute_test(&project::ProjectExecutionOptions::default())?;
            let project::ProjectExecutionOutcome::LanguageFailure(status) = result.outcome() else {
                panic!("local_day_index(0, {offset}): {:?}", result.outcome());
            };
            assert_eq!(
                status.domain_id(),
                semaprax::conformance::CONTRACT_STATUS_DOMAIN_V1
            );
            assert_eq!(
                status.code(),
                semaprax::conformance::CONTRACT_REQUIRES_FALSE_CODE
            );
            Ok(())
        })
        .unwrap();
    }
    std::fs::remove_dir_all(dir).unwrap();
}
