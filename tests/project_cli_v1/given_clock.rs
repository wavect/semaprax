//! Single-file authored clock witnesses and the Project authority boundary.
use super::*;

const CLOCKS: &str = r#"module app.main;
permit { clock.read, process.stdout.write }
@id("app.main") fn main() -> i64 { 0 }
@id("app.sample") fn sample() -> i64 uses { clock.read, process.stdout.write } {
    let first = clock_read();
    println(string_from_i64(first));
    if first == clock_read() { 0 } else { 1 }
}
@id("app.test_epoch")
@given_clock("0")
fn test_epoch() -> i64 uses { clock.read, process.stdout.write } { sample() }
@id("app.test_last")
@given_clock("253402300799999")
fn test_last() -> i64 uses { clock.read, process.stdout.write } { sample() }
"#;

#[test]
fn declared_inputs_given_clock_is_per_test_and_stable_across_reads() {
    let fixture = temp_dir::TempDir::new_canonical("given-clock");
    let program = semaprax::check(CLOCKS, "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    let graph = semaprax::graph::to_json(&program).unwrap();
    assert_eq!(semaprax::graph::to_json(&again).unwrap(), graph);
    let json: Value = serde_json::from_str(&graph).unwrap();
    assert_eq!(json["test_inputs"]["authority"], "none");
    let inputs = json["test_inputs"]["tests"].as_array().unwrap();
    assert_eq!(inputs.len(), 2);

    let (code, mut report, shown) = run(&fixture, &canonical, &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(report["target"], "interpreter");
    let rows = report["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (i, (name, time)) in [("epoch", "0"), ("last", "253402300799999")]
        .iter()
        .enumerate()
    {
        let id = format!("app.test_{name}");
        assert!(
            canonical.contains(&format!(
                "@id(\"{id}\")\n@given_clock(\"{time}\")\nfn test_{name}("
            )),
            "{canonical}"
        );
        assert_eq!(inputs[i]["function"], id);
        assert_eq!(
            inputs[i]["attributes"],
            serde_json::json!([{"attribute":"given_clock","values":[time]}])
        );
        assert_eq!(rows[i]["stable_id"], id);
        assert_eq!(rows[i]["passed"], true, "{report}");
        assert_eq!(rows[i]["stdout"], format!("{time}\n"));
    }
    if cfg!(unix) {
        let (code, compiled, shown) = run(&fixture, &canonical, &["--target", "native"]);
        assert_eq!(code, Some(0), "{shown}");
        report["target"] = "native".into();
        assert_eq!(compiled, report);
    }
    let (code, _, shown) = run(&fixture, &canonical, &["--target", "wasm"]);
    assert_eq!(code, Some(1), "{shown}");
    assert!(
        shown.contains("SPX-F118") && shown.contains("clock_read"),
        "{shown}"
    );
}

#[test]
fn declared_inputs_given_clock_requires_one_unambiguous_bounded_time() {
    let epoch = r#"@given_clock("0")"#;
    for args in [
        "",
        "0",
        "\"\"",
        "\"00\"",
        "\"+1\"",
        "\"-1\"",
        "\" 1\"",
        "\"1.5\"",
        "\"１\"",
        "\"253402300800000\"",
        "\"9223372036854775808\"",
        "\"0\", \"1\"",
    ] {
        let text = CLOCKS.replace(epoch, &format!("@given_clock({args})"));
        let error = semaprax::parse(&text, "case.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P131", "{args}: {error:?}");
    }
    let duplicate = CLOCKS.replace(epoch, &format!("{epoch}\n{epoch}"));
    let error = semaprax::parse(&duplicate, "case.spx").unwrap_err();
    assert_eq!(error.code, "SPX-P131");
    assert!(error.message.contains("only once"), "{error:?}");
    let unused = CLOCKS.replace(
        "test_epoch() -> i64 uses { clock.read, process.stdout.write } { sample() }",
        "test_epoch() -> i64 { 0 }",
    );
    let error = semaprax::parse(&unused, "case.spx").unwrap_err();
    assert_eq!(error.code, "SPX-P131");
    assert!(error.message.contains("clock.read"), "{error:?}");

    let fixture = temp_dir::TempDir::new_canonical("given-clock-missing");
    let (code, _, shown) = run(&fixture, &CLOCKS.replace(epoch, ""), &[]);
    assert_eq!(code, Some(1), "{shown}");
    assert!(
        shown.contains("SPX-P131")
            && shown.contains("clock.read")
            && shown.contains("@given_clock"),
        "{shown}"
    );

    let program = semaprax::check(CLOCKS, "case.spx").unwrap();
    // Even agreement on the first value cannot silently choose an authority.
    let errors = semaprax::declared_inputs::tests_at(&program, false, 0).unwrap_err();
    assert_eq!(errors.len(), 2);
    for error in errors {
        assert_eq!(error.code, "SPX-P131");
        assert!(
            error.message.contains("conflicts with the runner"),
            "{error:?}"
        );
    }
}

#[test]
fn declared_inputs_given_clock_does_not_grant_project_authority() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write } { 0 }
"#;
    let tests = r#"module decimal.tests;
permit { clock.read }
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_epoch")
@given_clock("0")
fn test_epoch() -> i64 uses { clock.read } { clock_read() }
"#;
    let project = NativeFixture::with_project("given-clock", &manifest, app, tests);
    let output = project.cli(&["test", "--json"]);
    let shown = format!("{}{}", stdout(&output), stderr(&output));
    assert_eq!(output.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("SPX-G172") && shown.contains("decimal.tests"),
        "{shown}"
    );

    // A profile-free Project can link a clock-using program. It still cannot
    // adopt single-file clock witnesses when selecting its test cases.
    let plain = r#"schema = "semaprax.manifest.v1"

[package]
name = "decimal-command"
version = "0.1.0"

[modules]
entry = "decimal.command"
sources = ["app.spx", "tests.spx"]
tests = ["decimal.tests"]

[exports]
web = ["decimal.command.main"]
"#;
    let project = NativeFixture::with_project("given-clock-program", plain, app, tests);
    let joined =
        semaprax::project::ProjectProgram::load(&project.root.join("semaprax.toml")).unwrap();
    let errors = joined.tests().unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, "SPX-P131", "{errors:?}");
    assert!(errors[0].message.contains("given_clock"), "{errors:?}");
}
