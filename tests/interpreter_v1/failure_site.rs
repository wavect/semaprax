use super::{cli, write_temp};
use serde_json::{json, Value};
use std::path::Path;

const SOURCE: &str = r#"module trace;
@id("trace.inner")
fn inner(x: i64, valid: bool) -> i64
    requires '😀' == '😀' requires x > 0
    ensures valid
    ensures result ==
        x + 1
{ x }
@id("trace.outer")
fn outer(n: i64) -> i64
    ensures result > 0
{ inner(n + 1, true) }
@id("trace.divide")
fn divide(n: i64) -> i64 { 10 / n }
@id("app.main")
fn main() -> i64 { outer(7) }
"#;

fn invoke(path: &Path, id: &str, flags: &[&str]) -> (i32, String, String) {
    let mut args = vec![
        "interpret",
        path.to_str().unwrap(),
        "--function",
        id,
        "--failure-site",
    ];
    args.extend_from_slice(flags);
    cli(&args)
}

fn receipt(path: &Path, id: &str, flags: &[&str], exit: i32) -> Value {
    let (rc, raw, err) = invoke(path, id, flags);
    assert_eq!(rc, exit, "{err}");
    assert!(err.is_empty(), "{err}");
    let row: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(row["schema"], "semaprax.failure-site.v1");
    assert_eq!(row["authority"], "none");
    assert_eq!(row["function"], id);
    assert_eq!(raw, format!("{row}\n"));
    row
}

#[test]
fn nested_postcondition_retains_the_failing_frame_and_multiline_span() {
    let path = write_temp(SOURCE);
    let value = receipt(&path, "trace.outer", &["--arg", "7"], 1);
    let (_, raw, err) = cli(&[
        "interpret",
        path.to_str().unwrap(),
        "--function",
        "trace.outer",
        "--arg",
        "7",
    ]);
    let ordinary: Value = serde_json::from_str(&raw).unwrap_or_else(|_| panic!("{err}"));
    assert_eq!(value["outcome"], ordinary["payload"]["outcome"]);
    assert_eq!(value["outcome"]["status"]["code"], 2);
    assert_eq!(
        value["arguments"],
        json!([{"name":"n","type":"i64","value":"7"}])
    );
    let site = &value["site"];
    assert_eq!(site["function"], "trace.inner");
    assert_eq!(site["phase"], "ensures");
    assert_eq!(site["index"], 1);
    assert!(site["clause"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(
        site["arguments"],
        json!([{"name":"x","type":"i64","value":"8"},{"name":"valid","type":"bool","value":"true"}])
    );
    let text = "result ==\n        x + 1";
    let offset = SOURCE.find(text).unwrap();
    assert_eq!(site["text"], text);
    assert_eq!(site["start"], offset);
    assert_eq!(site["end"], offset + text.len());
    assert_eq!(
        site["range"],
        json!({"start":{"line":5,"character":12},"end":{"line":6,"character":13}})
    );
    let zero = receipt(&path, "app.main", &[], 1);
    assert_eq!(zero["site"], *site);
    assert_eq!(zero["arguments"], json!([]));
}

#[test]
fn requires_positions_count_utf16_with_astral_characters_and_crlf() {
    let source = SOURCE.replace('\n', "\r\n");
    let path = write_temp(&source);
    let row = receipt(&path, "trace.outer", &["--arg", "-2"], 1);
    let site = &row["site"];
    assert_eq!(row["outcome"]["status"]["code"], 1);
    assert_eq!(site["phase"], "requires");
    assert_eq!(site["index"], 1);
    assert_eq!(site["arguments"][0]["value"], "-1");
    let offset = source.find("x > 0").unwrap();
    let prefix = source[..offset].rsplit_once('\n').unwrap().1;
    let col = prefix.encode_utf16().count();
    assert_ne!(prefix.len(), col);
    assert_ne!(prefix.chars().count(), col);
    assert_eq!(site["start"], offset);
    assert_eq!(site["end"], offset + 5);
    assert_eq!(site["text"], "x > 0");
    assert_eq!(
        site["range"],
        json!({"start":{"line":3,"character":col},"end":{"line":3,"character":col+5}})
    );
}

#[test]
fn duplicate_text_points_at_the_first_failing_clause() {
    let source = SOURCE.replace("requires x > 0", "requires x > 0 requires x > 0");
    let path = write_temp(&source);
    let row = receipt(&path, "trace.inner", &["--arg", "0", "--arg", "false"], 1);
    assert_eq!(row["site"]["start"], source.find("x > 0").unwrap());
    assert_eq!(row["site"]["index"], 1);
}

#[test]
fn returns_arithmetic_and_fuel_exhaustion_do_not_invent_a_contract_frame() {
    let path = write_temp(SOURCE);
    let pass = receipt(&path, "trace.divide", &["--arg", "2"], 0);
    assert_eq!(
        pass["outcome"],
        json!({"kind":"returned","type":"i64","value":"5"})
    );
    assert_eq!(pass["site"], Value::Null);
    let bad = receipt(&path, "trace.divide", &["--arg", "0"], 1);
    assert_eq!(
        bad["outcome"]["status"]["domain_id"],
        "semaprax.arithmetic.v1"
    );
    assert_eq!(bad["site"], Value::Null);
    let stopped = receipt(&path, "app.main", &["--max-steps", "1"], 1);
    assert_eq!(stopped["outcome"]["kind"], "fuel_exhausted");
    assert_eq!(stopped["site"], Value::Null);
}

#[test]
fn replay_authenticates_the_entire_receipt_including_limits_and_source() {
    let path = write_temp(SOURCE);
    let args = ["--arg", "7"];
    let (_, raw, err) = invoke(&path, "trace.outer", &args);
    assert!(err.is_empty() && !raw.is_empty(), "{err}");
    let prior = write_temp(&raw);
    let verify = prior.to_str().unwrap();
    let replay = ["--arg", "7", "--verify", verify];
    let (rc, verified, err) = invoke(&path, "trace.outer", &replay);
    assert_eq!(rc, 1, "{err}");
    assert_eq!(verified, raw);
    for flags in [
        vec!["--arg", "8", "--verify", verify],
        vec!["--arg", "7", "--max-bytes", "4096", "--verify", verify],
        vec!["--arg", "7", "--max-steps", "1000", "--verify", verify],
    ] {
        let (rc, out, err) = invoke(&path, "trace.outer", &flags);
        assert!(
            rc == 1 && out.is_empty() && err.contains("receipt mismatch"),
            "{err}"
        );
    }
    for forged in [
        raw.trim_end().to_owned(),
        raw.replace("trace.inner", "trace.other"),
    ] {
        std::fs::write(&prior, forged).unwrap();
        let (rc, out, err) = invoke(&path, "trace.outer", &replay);
        assert!(
            rc == 1 && out.is_empty() && err.contains("receipt mismatch"),
            "{err}"
        );
    }
    std::fs::write(&prior, &raw).unwrap();
    std::fs::write(&path, format!("// edited\n{SOURCE}")).unwrap();
    let (rc, out, err) = invoke(&path, "trace.outer", &replay);
    assert!(
        rc == 1 && out.is_empty() && err.contains("receipt mismatch"),
        "{err}"
    );
}

#[test]
fn malformed_or_over_budget_inputs_never_publish_partial_evidence() {
    let source = SOURCE.replace("result ==", &format!("result{}==", " ".repeat(2300)));
    let path = write_temp(&source);
    for (id, args, expected, needle) in [
        (
            "trace.outer",
            vec!["--arg", "1", "--max-bytes", "2048"],
            1,
            "SPX-F104",
        ),
        ("outer", vec!["--arg", "1"], 1, "SPX-F102"),
        (
            "trace.outer",
            vec!["--arg", "--failure-site"],
            1,
            "SPX-F103",
        ),
        ("trace.outer", vec!["--arg", "true"], 1, "SPX-F103"),
        ("trace.outer", vec!["--failure-site"], 2, "interpret"),
        (
            "trace.outer",
            vec!["--arg", "1", "--max-steps", "0"],
            2,
            "SPX-F101",
        ),
        (
            "trace.outer",
            vec!["--arg", "1", "--verify"],
            2,
            "interpret",
        ),
        ("app.main", vec!["--contract-trace"], 2, "interpret"),
    ] {
        let (rc, out, err) = invoke(&path, id, &args);
        assert!(
            out.is_empty() && rc == expected && err.contains(needle),
            "{args:?} {rc}: {out} {err}"
        );
    }
}

/// `run` names the clause, function, arguments and position on standard error;
/// standard output, exit codes and `--json` envelopes stay as they were.
#[test]
fn single_file_run_reports_the_failed_clause_and_arguments() {
    let status = |code| {
        format!("single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/{code}")
    };
    let path = write_temp(&SOURCE.replace("outer(7)", "outer(-1)"));
    let shown = path.to_str().unwrap();
    let (code, output, error) = cli(&["run", shown]);
    assert_eq!((code, output.as_str()), (1, ""));
    assert_eq!(
        error,
        format!(
            "{} (a `requires` precondition was false)\n  contract: requires x > 0 in trace.inner\n  arguments: x = 0, valid = true\n  source: {shown}:4:34\n",
            status(1)
        )
    );
    let (code, output, error) = cli(&["run", shown, "--json"]);
    assert_eq!((code, error.as_str()), (1, ""));
    let envelope: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(envelope["payload"]["outcome"]["kind"], "failed");

    // A clause written over several lines is reported on one.
    let path = write_temp(SOURCE);
    let (_, _, error) = cli(&["run", path.to_str().unwrap()]);
    assert!(error.contains("  contract: ensures result == x + 1 in trace.inner\n  arguments: x = 8, valid = true\n"), "{error}");

    // Arithmetic failures have no clause to name.
    let path = write_temp(&SOURCE.replace("outer(7)", "divide(0)"));
    let (_, _, error) = cli(&["run", path.to_str().unwrap()]);
    assert!(
        error.contains("(division by zero)\n  fault: 10 / n in trace.divide\n")
            && !error.contains("contract: "),
        "{error}"
    );
}

#[test]
fn single_file_run_detail_covers_the_output_profiles_and_is_bounded() {
    let program = |permit: &str, call: &str| {
        format!("module trace.io;\npermit {{ {permit} }}\n@id(\"trace.need\") fn need(n: i64) -> i64 requires n > 0 {{ n }}\n@id(\"app.main\") fn main() -> i64 uses {{ {permit} }} {{ {call} need(0) }}\n")
    };
    for (source, printed) in [
        (
            program(
                "process.stdout.write",
                "let text = \"hi\"; let view = string_as_str(text); let _ = stdout_write(str_as_bytes(view));",
            ),
            "hi",
        ),
        (program("process.args.read", "let _ = args_len();"), ""),
    ] {
        let path = write_temp(&source);
        let (code, output, error) = cli(&["run", path.to_str().unwrap()]);
        assert_eq!((code, output.as_str()), (1, printed), "{error}");
        assert!(
            error.contains("  contract: requires n > 0 in trace.need\n  arguments: n = 0\n"),
            "{error}"
        );
    }

    let long = "a".repeat(5000);
    let path = write_temp(&format!(
        "module trace.long;\n@id(\"trace.need\") fn need({long}: i64) -> i64 requires {long} > 0 {{ {long} }}\n@id(\"app.main\") fn main() -> i64 {{ need(0) }}\n"
    ));
    let (_, _, error) = cli(&["run", path.to_str().unwrap()]);
    assert!(error.contains("bytes omitted]"), "{error}");
    assert!(error.len() < 9000, "{}", error.len());
}

#[test]
fn refused_call_tracks_the_dynamic_callee_and_expires() {
    use semaprax::interpreter::{
        call_depth_refusal, interpret, InterpreterOptions, CALL_DEPTH_HELP,
    };

    let source = r#"module trace;
@id("trace.first")
fn left(n: i64) -> i64 { if n == 0 { 0 } else { 1 + left(n - 1) } }
@id("trace.second")
fn right(n: i64) -> i64 { if n == 0 { 0 } else { 1 + right(n - 1) } }
@id("trace.choose")
fn choose(first: bool) -> i64 { if first { left(300) } else { right(300) } }
@id("app.main")
fn main() -> i64 { choose(true) }
"#;
    let path = write_temp(source);
    let options = InterpreterOptions::default();
    let run = |first: bool| {
        let report = interpret(&path, "trace.choose", &[first.to_string()], &options).unwrap();
        assert!(!report.returned);
        assert!(report
            .envelope
            .contains(r#""outcome":{"kind":"call_depth_exceeded"}"#));
        assert!(!report.envelope.contains("refused call"));
    };
    let limit = format!("run exceeded the 256-frame call-depth limit\n{CALL_DEPTH_HELP}");
    run(true);
    run(false);
    assert_eq!(
        call_depth_refusal("run"),
        format!("{limit}\n  refused call to fn right @id(\"trace.second\") at 5:1")
    );
    assert_eq!(call_depth_refusal("run"), limit);
    let (rc, _, err) = cli(&["run", path.to_str().unwrap()]);
    assert_eq!(rc, 1, "{err}");
    assert!(err.contains(CALL_DEPTH_HELP), "{err}");
    assert!(
        err.contains("refused call to fn left @id(\"trace.first\") at 3:1"),
        "{err}"
    );
    assert!(!err.contains("trace.second"), "{err}");
}
