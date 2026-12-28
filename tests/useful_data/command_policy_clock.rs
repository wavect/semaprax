//! `clock_read` (`docs/TEXT-TOOLKIT-V1.md`, "Read the clock"): the time is an
//! input that the host samples or fixes once per run, on every engine.
use crate::{piped_command, temp_dir::TempDir};
use semaprax::hir;
use semaprax::hosted_interpreter::{execute_source_command_at, system_time_ms};
use semaprax::interpreter::ResolvedEvaluationOutcome;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

/// Copies as many bytes of stdin as the last digit of the time says.
const DIGIT: &str = r#"
module test.policy_clock;
permit { clock.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.digit")
fn digit() -> usize uses { clock.read } { usize_from_i64(clock_read() % 10) }
@id("line.run")
fn run() -> bool uses { clock.read, process.stdin.read, process.stdout.write } {
    let start = clock_read();
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, digit());
    stdout_append(view) == byte_len(view) && clock_read() == start
}
@id("main") fn main() -> i64 { 0 }
"#;
const CAPS: &str = "process.stdin.read,process.stdout.write,clock.read";
/// 2023-11-14T22:13:20.123Z.
const TIME: i64 = 1_700_000_000_123;

fn policy(clock: Option<Value>, framed: bool) -> Value {
    let mut policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run"});
    if let Some(clock) = clock {
        policy["clock"] = clock;
    }
    if framed {
        policy["calls"] = json!([{"function":"line.digit","limits":{"stdout":{"max":0}}}]);
    }
    policy
}

fn run(dir: &Path, policy: &Value, caps: &str, flags: &[&str]) -> Output {
    std::fs::write(dir.join("policy.json"), policy.to_string()).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command
        .current_dir(dir)
        .args(["run", "app.spx", "--caps", caps, "--policy", "policy.json"])
        .args(flags);
    piped_command::run(&mut command, b"0123456789").0
}

fn workspace() -> TempDir {
    let dir = TempDir::new("policy-clock");
    std::fs::write(dir.join("app.spx"), DIGIT).unwrap();
    dir
}

fn refused(output: &Output, message: &str) {
    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(message), "{stderr}");
}

#[test]
fn command_policy_clock_is_equal_on_every_engine() {
    let dir = workspace();
    for flags in [&[][..], &["--native"], &["--wasm"]] {
        for framed in [false, true] {
            let fixed = policy(Some(json!({"fixed_ms":TIME})), framed);
            let output = run(&dir, &fixed, CAPS, flags);
            assert_eq!(output.status.code(), Some(0), "{flags:?}: {output:?}");
            assert_eq!(output.stdout, b"012", "{flags:?}");
        }
        // The host's own time is sampled once: a compiled run agrees with its
        // interpreter check, and the program sees one value throughout.
        let output = run(&dir, &policy(None, true), CAPS, flags);
        assert_eq!(output.status.code(), Some(0), "{flags:?}: {output:?}");
        assert!(b"0123456789".starts_with(&output.stdout), "{output:?}");
    }
    for (clock, shown) in [
        (json!({}), Value::Null),
        (json!({"fixed_ms":TIME}), json!(TIME)),
    ] {
        let output = run(
            &dir,
            &policy(Some(clock), false),
            CAPS,
            &["--policy-preview"],
        );
        let preview: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(preview["clock"]["fixed_ms"], shown, "{preview}");
    }
    let last = policy(Some(json!({"fixed_ms":253_402_300_799_999_i64})), false);
    let output = run(&dir, &last, CAPS, &["--native"]);
    assert_eq!(output.stdout, b"012345678", "{output:?}");
}

/// Work between the reads does not move the program's clock.
#[test]
fn command_policy_clock_reads_of_one_run_are_equal() {
    let dir = workspace();
    let two_reads = DIGIT.replace(
        "    let start = clock_read();\n",
        "    let start = clock_read();\n    let mut work = 0;\n    for i in 0..100000 { work = work + i % 7; }\n",
    );
    assert_ne!(two_reads, DIGIT);
    // The last digit of the time is not printed, so equality is the result.
    let two_reads = two_reads.replace(
        "stdout_append(view) == byte_len(view) && clock_read() == start",
        "stdout_append(view) == byte_len(view) && work > 0 && clock_read() == start",
    );
    std::fs::write(dir.join("app.spx"), two_reads).unwrap();
    for (flags, ends) in [
        (&["--json", "--max-steps", "5000000"][..], "\"true\""),
        (&["--native"], ""),
        (&["--wasm"], ""),
    ] {
        let before = system_time_ms().unwrap();
        let output = run(&dir, &policy(None, false), CAPS, flags);
        let after = system_time_ms().unwrap();
        assert!(after > before, "the host clock did not move");
        // A command that returns `false` exits 1.
        assert_eq!(output.status.code(), Some(0), "{flags:?}: {output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains(ends), "{flags:?}: {text}");
    }
}

#[test]
fn command_policy_clock_is_denied_without_a_grant() {
    let dir = workspace();
    let plain = "process.stdin.read,process.stdout.write";
    for flags in [&[][..], &["--native"], &["--wasm"], &["--json"]] {
        for framed in [false, true] {
            let output = run(&dir, &policy(None, framed), plain, flags);
            refused(&output, "clock.read, which is not granted");
        }
    }
    let fixed = policy(Some(json!({"fixed_ms":TIME})), false);
    refused(
        &run(&dir, &fixed, plain, &[]),
        "requires a clock.read grant",
    );
    for clock in [
        json!({"fixed_ms":null}),
        json!({"fixed_ms":"now"}),
        json!({"offset":1}),
    ] {
        refused(
            &run(&dir, &policy(Some(clock), false), CAPS, &[]),
            "invalid policy",
        );
    }
    for time in [-1, 253_402_300_800_000_i64] {
        let clock = policy(Some(json!({"fixed_ms":time})), false);
        refused(&run(&dir, &clock, CAPS, &["--native"]), "outside the years");
    }
}

#[cfg(unix)]
#[test]
fn command_policy_clock_is_recorded_and_replayed() {
    let dir = workspace();
    let live = policy(None, false);
    let recorded = run(&dir, &live, CAPS, &["--record", "run.json"]);
    assert_eq!(recorded.status.code(), Some(0), "{recorded:?}");
    let recording: Value =
        serde_json::from_slice(&std::fs::read(dir.join("run.json")).unwrap()).unwrap();
    let time = &recording["calls"][0]["clock_read"]["ms"];
    assert_eq!(time.as_i64().unwrap() % 10, recorded.stdout.len() as i64);
    // The replay does not see the present time.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let replayed = run(&dir, &live, CAPS, &["--replay", "run.json"]);
    assert_eq!(replayed.status.code(), Some(0), "{replayed:?}");
    assert_eq!(replayed.stdout, recorded.stdout);
    // `--replay` runs in the interpreter; the recorded time gives the compiled
    // engines the same run.
    let stored = policy(Some(json!({"fixed_ms":time})), false);
    for flags in [&[][..], &["--native"], &["--wasm"]] {
        let output = run(&dir, &stored, CAPS, flags);
        assert_eq!(output.status.code(), Some(0), "{flags:?}: {output:?}");
        assert_eq!(output.stdout, recorded.stdout, "{flags:?}");
    }
    // The time comes from the file: another digit prints another prefix.
    let digit = (time.as_i64().unwrap() + 1) % 10;
    let other = time.as_i64().unwrap() / 10 * 10 + digit;
    let mut edited = recording.clone();
    for call in edited["calls"].as_array_mut().unwrap() {
        if call["clock_read"].is_object() {
            call["clock_read"]["ms"] = json!(other);
        }
    }
    std::fs::write(dir.join("other.json"), edited.to_string()).unwrap();
    let output = run(&dir, &live, CAPS, &["--replay", "other.json"]);
    refused(&output, "command replay differs at call");
    std::fs::write(
        dir.join("app.spx"),
        DIGIT.replace("let start = clock_read();", "let start = 0;"),
    )
    .unwrap();
    refused(
        &run(&dir, &live, CAPS, &["--replay", "run.json"]),
        "command replay differs at call 0: recorded clock_read, program stdin_read",
    );
}

const SHOW: &str = "module clock.show;\npermit { clock.read, process.stdout.write }\n@id(\"clock.now\") fn now() -> i64 uses { clock.read } { clock_read() }\n@id(\"app.main\") fn main() -> i64 uses { clock.read, process.stdout.write } { let mut seen = 0; for _ in 0..3 { seen = now(); } println(string_from_i64(seen)); 0 }\n";

#[test]
fn a_single_file_program_reads_the_time_its_host_supplies() {
    let program = semaprax::parse(SHOW, Path::new("show.spx")).unwrap();
    let program = hir::resolve(&program).unwrap();
    let at = |time| execute_source_command_at(&program, "app.main", &[], None, time, 10_000);
    let fixed = at(Some(TIME)).unwrap();
    assert!(matches!(
        fixed.evaluation.outcome,
        ResolvedEvaluationOutcome::ReturnedI64(0)
    ));
    assert_eq!(fixed.stdout, format!("{TIME}\n").as_bytes());
    for (time, message) in [
        (None, "supplies no clock"),
        (Some(-1), "must be between 0 and"),
    ] {
        let errors = at(time).unwrap_err();
        assert!(errors[0].message.contains(message), "{errors:?}");
    }

    let dir = TempDir::new("source-clock");
    std::fs::write(dir.join("show.spx"), SHOW).unwrap();
    for flags in [&["run", "show.spx"][..], &["run", "show.spx", "--native"]] {
        let before = system_time_ms().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*dir)
            .args(flags)
            .output()
            .unwrap();
        let after = system_time_ms().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let shown: i64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap();
        assert!(
            (before..=after).contains(&shown),
            "{before} {shown} {after}"
        );
    }
}

#[test]
fn the_clock_needs_its_effect_and_never_reaches_checking() {
    let dir = TempDir::new("refused-clock");
    let refuse = |source: &str, code: &str| {
        std::fs::write(dir.join("no.spx"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&*dir)
            .args(["check", "no.spx"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!output.status.success(), "{source}");
        assert!(stderr.contains(code), "{stderr}");
    };
    // A module permit is required. An explicit effect list is never widened.
    refuse(
        "module no;\n@id(\"app.main\") fn main() -> i64 { clock_read() }\n",
        "clock.read",
    );
    let inferred =
        "module no;\npermit { clock.read }\n@id(\"app.main\") fn main() -> i64 { clock_read() }\n";
    let checked = semaprax::check(inferred, "inferred.spx").unwrap();
    assert!(semaprax::format::canonical(&checked).contains("uses { clock.read }"));
    refuse(
        "module no;\npermit { clock.read, process.args.read }\n@id(\"app.main\") fn main() -> i64 uses { process.args.read } { clock_read() }\n",
        "clock.read",
    );
    // Contracts and constants are evaluated without a host.
    refuse(
        "module no;\npermit { clock.read }\n@id(\"no.f\") fn f(n: i64) -> i64 uses { clock.read } requires n < clock_read() { n }\n@id(\"app.main\") fn main() -> i64 uses { clock.read } { f(1) }\n",
        "SPX-T270",
    );
    refuse(
        "module no;\npermit { clock.read }\nconst START: i64 = clock_read();\n@id(\"app.main\") fn main() -> i64 uses { clock.read } { START }\n",
        "cannot call `clock_read`",
    );
}
