//! Exercise the real CLI and selected bool entry. The inert i64 main emits nothing.
use crate::{piped_command, temp_dir::TempDir};
use serde_json::{json, Value};
use std::process::{Command, Output};

const ECHO: &str = include_str!("../fixtures/command-policy/echo.spx");
const POLICY: &str = include_str!("../fixtures/command-policy/echo.json");
const CAPS: &str = "process.stdin.read,process.stdout.write";
const SECRET: &[u8] = b"private sample";

fn invoke(source: &str, policy: &str, caps: &str, extra: &[&str], input: &[u8]) -> Output {
    let dir = TempDir::new("policy-cli");
    std::fs::write(dir.join("app.spx"), source).unwrap();
    std::fs::write(dir.join("policy.json"), policy).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command
        .current_dir(&dir)
        .args(["run", "app.spx", "--caps", caps, "--policy", "policy.json"])
        .args(extra);
    if extra.contains(&"--wasm") {
        // This would prevent Node startup if host preload options leaked.
        command.env("NODE_OPTIONS", "--require=./nonexistent-preload.cjs");
    }
    let output = piped_command::run(&mut command, input).0;
    assert_eq!(
        std::fs::read_to_string(dir.join("app.spx")).unwrap(),
        source
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("policy.json")).unwrap(),
        policy
    );
    output
}

fn receipt(source: &str, policy: &Value, caps: &str, exit: i32) -> Value {
    let out = invoke(source, &policy.to_string(), caps, &["--json"], SECRET);
    assert_eq!(out.status.code(), Some(exit), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    assert!(!out
        .stdout
        .windows(SECRET.len())
        .any(|window| window == SECRET));
    let evidence: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(evidence["schema"], "semaprax.command-run.v1");
    assert_eq!(evidence["authority"], "none");
    assert_eq!(evidence["entry"], "line.run");
    evidence
}

const FAILED: &str = "SEMAPRAX language command failed\n";

/// Every engine names the denied effect and its limit.
fn failed(reason: &str) -> String {
    format!("{FAILED}  {reason}\n")
}

fn policy() -> Value {
    serde_json::from_str(POLICY).unwrap()
}

#[test]
fn command_policy_cli_counts_minima_and_denies_before_staging() {
    let mut p = policy();
    let success = receipt(ECHO, &p, CAPS, 0);
    assert_eq!(
        success["used"],
        json!({"args":0,"stdin":1,"stdout":2,"stderr":0})
    );
    assert_eq!(success["stdout_bytes"], 2 * SECRET.len());
    assert_eq!(success, receipt(ECHO, &p, CAPS, 0));
    p["invocation"]["stdout"] = json!({"max":1});
    let max = receipt(ECHO, &p, CAPS, 2);
    assert_eq!(max["outcome"], "budget_denied");
    assert_eq!(
        max["failure"],
        json!({"kind":"maximum","effect":"process.stdout.write","used":1,"limit":1,"function":null})
    );
    assert_eq!(max["stdout_bytes"], 0);
    p["invocation"]["stdout"] = json!({"min":3});
    let min = receipt(ECHO, &p, CAPS, 2);
    assert_eq!(min["failure"]["kind"], "minimum");
    assert_eq!(min["failure"]["used"], 2);
    assert_eq!(min["stdout_bytes"], 0);
    p["invocation"] = json!({});
    let denied = receipt(ECHO, &p, "process.stdin.read", 2);
    assert_eq!(denied["failure"]["effect"], "process.stdout.write");
    assert_eq!(denied["used"]["stdout"], 0);
    let none = receipt(ECHO, &p, "none", 2);
    assert_eq!(none["failure"]["effect"], "process.stdin.read");
    assert_eq!(none["used"]["stdin"], 0);
    p["publication"] = json!({"total":1});
    let release = receipt(ECHO, &p, CAPS, 2);
    assert_eq!(release["outcome"], "publication_denied");
    assert_eq!(release["stdout_bytes"], 0);
    assert_eq!(release["used"]["stdout"], 2);
}

#[test]
fn command_policy_cli_nested_limits_are_fresh_and_checked() {
    let nested = ECHO.replace("stdout_append(view)","helper(view)").replace(
        "@id(\"line.run\")",
        "@id(\"line.helper\")\nfn helper(view: borrow Slice<u8>) -> usize uses { process.stdout.write } { stdout_append(view) }\n\n@id(\"line.run\")",
    );
    let mut p = policy();
    p["calls"] = json!([{"function":"line.helper","limits":{"stdout":{"min":1,"max":1}}}]);
    assert_eq!(receipt(&nested, &p, CAPS, 0)["used"]["stdout"], 2);
    for mode in ["--native", "--wasm"] {
        let out = invoke(&nested, &p.to_string(), CAPS, &[mode], SECRET);
        assert_eq!(out.status.code(), Some(0), "mode {mode:?} {out:?}");
        assert_eq!(out.stdout, SECRET.repeat(2));
        assert!(out.stderr.is_empty());
        let stale = invoke(ECHO, &p.to_string(), CAPS, &[mode], SECRET);
        assert!(!stale.status.success());
        assert!(stale.stdout.is_empty());
    }
    p["calls"][0]["limits"]["stdout"] = json!({"min":2});
    let denied = receipt(&nested, &p, CAPS, 2);
    assert_eq!(denied["failure"]["function"], "line.helper");
    assert_eq!(denied["failure"]["used"], 1);
    assert_eq!(denied["stdout_bytes"], 0);
    for mode in ["--native", "--wasm"] {
        let out = invoke(&nested, &p.to_string(), CAPS, &[mode], SECRET);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let reason = "too few process.stdout.write in line.helper: minimum 2, used 1";
        assert_eq!(out.stderr, failed(reason).as_bytes());
    }
    let stale = invoke(ECHO, &p.to_string(), CAPS, &[], SECRET);
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
}

#[test]
fn command_policy_cli_rejects_malformed_or_ambiguous_authority() {
    let p = policy();
    let variants = [
        POLICY.replace("\"line.run\"", "\"line.run\",\"entry\":\"line.run\""),
        POLICY.replace("\"min\": 1","\"min\": 1, \"min\": 1"),
        POLICY.replace("\"min\": 1","\"min\": null"),
        POLICY.replace("\"min\": 1","\"min\": 2, \"max\": 1"),
        POLICY.replace("\"min\": 1","\"unknown\": 1"),
        POLICY.replace("command-policy.v1","command-policy.v2"),
        POLICY.replace("\"stdout\": 64","\"stdout\": null"),
        json!({"schema":p["schema"],"entry":"line.run","invocation":[{},{},{},{}]}).to_string(),
        json!({"schema":p["schema"],"entry":"line.run","calls":[{"function":"line.run","limits":{}},{"function":"line.run","limits":{}}]}).to_string(),
        format!("{POLICY}{}", " ".repeat(65536)),
    ];
    for bad in variants {
        let out = invoke(ECHO, &bad, CAPS, &[], SECRET);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("command policy refused"));
    }
    for caps in [
        "",
        "none",
        "fs.read",
        "process.stdin.read,process.stdin.read",
        "process.stdin.read,",
    ] {
        let out = invoke(ECHO, POLICY, caps, &[], SECRET);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
    for extra in [
        &["--wasm", "--native"][..],
        &["--wasm", "--json"],
        &["--native", "--max-steps", "5"],
        &["--max-bytes", "5"],
        &["--caps", "none"],
        &["--policy", "again"],
        &["--", "secret"],
    ] {
        let out = invoke(ECHO, POLICY, CAPS, extra, SECRET);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn command_policy_cli_all_three_lanes_agree_on_release() {
    let mut denied = policy();
    denied["invocation"]["stdout"] = json!({"max":1});
    let mut release = policy();
    release["publication"] = json!({"total":1});
    for mode in [&[][..], &["--native"], &["--wasm"]] {
        let success = invoke(ECHO, POLICY, CAPS, mode, b"abc");
        assert_eq!(success.status.code(), Some(0), "mode {mode:?} {success:?}");
        assert_eq!(success.stdout, b"abcabc");
        assert!(success.stderr.is_empty());
        let empty = invoke(ECHO, POLICY, CAPS, mode, b"");
        assert_eq!(empty.status.code(), Some(0), "{empty:?}");
        for (p, reason) in [
            (&denied, "denied process.stdout.write: limit 1, used 1"),
            (
                &release,
                "denied publication of both outputs together: limit 1 bytes",
            ),
        ] {
            let out = invoke(ECHO, &p.to_string(), CAPS, mode, SECRET);
            assert_eq!(out.status.code(), Some(2), "{out:?}");
            assert!(out.stdout.is_empty());
            assert_eq!(out.stderr, failed(reason).as_bytes());
        }
    }
}

/// A module may permit only the effects it uses, on every engine.
#[test]
fn command_policy_cli_accepts_a_module_with_fewer_permits() {
    const FOUR: &str =
        "process.args.read, process.stderr.write, process.stdin.read, process.stdout.write";
    assert!(ECHO.contains(FOUR));
    let two = ECHO.replace(FOUR, "process.stdin.read, process.stdout.write");
    let full = receipt(ECHO, &policy(), CAPS, 0);
    assert_eq!(receipt(&two, &policy(), CAPS, 0), full);
    // A grant that the module does not permit gives it nothing.
    let wide = format!("process.args.read,{CAPS}");
    assert_eq!(receipt(&two, &policy(), &wide, 0), full);
    let max = json!({"stdout":{"max":1}});
    let mut denied = policy();
    denied["invocation"] = max;
    for mode in [&[][..], &["--native"], &["--wasm"]] {
        let out = invoke(&two, POLICY, CAPS, mode, SECRET);
        assert_eq!(out.status.code(), Some(0), "{mode:?} {out:?}");
        assert_eq!(out.stdout, SECRET.repeat(2));
        let out = invoke(&two, &denied.to_string(), CAPS, mode, SECRET);
        assert_eq!(out.status.code(), Some(2), "{mode:?} {out:?}");
        assert!(out.stdout.is_empty());
        let reason = failed("denied process.stdout.write: limit 1, used 1");
        assert_eq!(out.stderr, reason.as_bytes(), "{mode:?}");
    }
    // The preview shows the permits that the module declares.
    for mode in [&[][..], &["--native"], &["--wasm"]] {
        assert_eq!(
            preview(&two, POLICY, CAPS, mode)["permits"],
            json!(["process.stdin.read", "process.stdout.write"])
        );
    }
    // A permit outside the profile is refused by name.
    let other = ECHO.replace(FOUR, "fs.write, process.stdin.read, process.stdout.write");
    let out = invoke(&other, POLICY, CAPS, &[], SECRET);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let shown = String::from_utf8(out.stderr).unwrap();
    assert!(shown.contains("SPX-F102"), "{shown}");
    assert!(shown.contains("permit of fs.write"), "{shown}");
    for mode in ["--native", "--wasm"] {
        let out = invoke(&other, POLICY, CAPS, &[mode], SECRET);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        let shown = String::from_utf8(out.stderr).unwrap();
        assert!(shown.contains("permit of fs.write"), "{shown}");
    }
}

#[test]
fn command_policy_cli_legacy_execution_and_option_separation() {
    let dir = TempDir::new("command-legacy");
    std::fs::write(
        dir.join("plain.spx"),
        "module plain; @id(\"app.main\") fn main() -> i64 { 7 }\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&dir)
            .args(["run", "plain.spx"])
            .args(extra)
            .output()
            .unwrap()
    };
    assert!(run(&[]).status.success());
    for flags in [&["--caps", "none"][..], &["--policy", "x"], &["--wasm"]] {
        let out = run(flags);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

const ARGV: &str = r#"
module test.command_budget_inputs;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stderr.write, process.stdout.write } {
    let count = args_len();
    let value = arg_utf8(0usize);
    let raw = str_as_bytes(value);
    let bytes = byte_range(raw, 0usize, byte_len(raw));
    let out = stdout_append(bytes);
    let err = stderr_append(bytes);
    count == 1usize && out == byte_len(bytes) && err == byte_len(bytes)
}
@id("main") fn main() -> i64 { 0 }
"#;

#[test]
fn command_policy_cli_argument_bytes_and_false_results_match() {
    let caps = "process.args.read,process.stdout.write,process.stderr.write";
    let p = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
        "invocation":{"args":{"min":2,"max":2},"stdout":{"min":1},"stderr":{"min":1}},
        "publication":{"total":8}});
    for mode in [&[][..], &["--native"], &["--wasm"]] {
        let flags = [mode, &["--", "🙂"]].concat();
        // Stdin is ungranted, even a larger-than-capacity stream must be ignored.
        let out = invoke(ARGV, &p.to_string(), caps, &flags, &vec![0; 65537]);
        assert_eq!(out.status.code(), Some(0), "mode {mode:?} {out:?}");
        assert_eq!(
            (out.stdout.as_slice(), out.stderr.as_slice()),
            ("🙂".as_bytes(), "🙂".as_bytes())
        );
        let flags = [mode, &["--", "x", "y"]].concat();
        let out = invoke(ARGV, &p.to_string(), caps, &flags, &[]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(out.stdout, b"x");
        assert_eq!(out.stderr, b"x");
        let flags = [mode, &["--", "12345"]].concat();
        let out = invoke(ARGV, &p.to_string(), caps, &flags, &[]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        let reason = "denied publication of both outputs together: limit 8 bytes";
        assert_eq!(out.stderr, failed(reason).as_bytes());
    }
}

/// `args_len` cannot fail, so the cleanup plan has no exit for a refused one.
/// Owners of an inner block and of a call argument are live where it is refused.
const COUNTED: &str = r#"
module test.command_budget_exits;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.both")
fn both(bytes: own Bytes, count: usize) -> usize { count + byte_len(bytes_as_slice(bytes)) }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stdin.read, process.stdout.write } {
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, byte_len(input));
    let mut seen = 0usize;
    let mut i = 0;
    while i < 4 {
        i = i + 1;
        if i == 2 { continue; } else { }
        seen = seen + args_len();
    }
    let more = both(bytes_copy(view), if seen > 0usize {
        let kept = bytes_copy(view);
        let count = args_len();
        count + byte_len(bytes_as_slice(kept))
    } else { 0usize });
    let out = stdout_append(view);
    out == byte_len(view) && more == 8usize && seen == 6usize
}
@id("main") fn main() -> i64 { 0 }
"#;

#[test]
fn command_policy_cli_counts_arguments_beside_an_early_loop_exit() {
    let caps = "process.args.read,process.stdin.read,process.stdout.write";
    // Three calls in the loop and one below the two owners.
    for (maximum, status) in [(4, 0), (3, 2), (2, 2), (1, 2)] {
        let p = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
            "invocation":{"args":{"max":maximum}},"publication":{"total":8}});
        for mode in [&[][..], &["--native"], &["--wasm"]] {
            let flags = [mode, &["--", "x", "y"]].concat();
            let out = invoke(COUNTED, &p.to_string(), caps, &flags, b"abc");
            assert_eq!(
                out.status.code(),
                Some(status),
                "{mode:?} {maximum} {out:?}"
            );
            let reason = format!("denied process.args.read: limit {maximum}, used {maximum}");
            let expected = match status {
                0 => ("abc", String::new()),
                _ => ("", failed(&reason)),
            };
            assert_eq!(out.stdout, expected.0.as_bytes(), "{mode:?}");
            assert_eq!(out.stderr, expected.1.as_bytes(), "{mode:?}");
        }
    }
}

/// A function that the command does not call may hold a single write, below an
/// early loop exit as well. It is compiled, although only appends run.
#[test]
fn command_policy_cli_builds_uncalled_single_writes() {
    for channel in ["stdout", "stderr"] {
        for exit in ["", "if i == 2 { continue; } else { }"] {
            let source = format!("module test.line_command;\npermit {{ process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }}\n@id(\"line.other\")\nfn other(data: borrow Slice<u8>) -> usize\n    uses {{ process.{channel}.write }}\n{{\n    let owned = bytes_copy(data);\n    let mut i = 0;\n    while i < 4 {{\n        i = i + 1;\n        {exit}\n        i < 4\n    }}\n    {channel}_write(data)\n}}\n@id(\"line.run\")\nfn run() -> bool\n    uses {{ process.stdin.read, process.stdout.write }}\n{{\n    let owned = stdin_read();\n    let input = bytes_as_slice(owned);\n    let view = byte_range(input, 0usize, byte_len(input));\n    let n = stdout_append(view);\n    n == byte_len(view)\n}}\n@id(\"main\") fn main() -> i64 {{ 0 }}\n");
            for (maximum, status, stdout) in [(1, 0, &b"abc"[..]), (0, 2, b"")] {
                let p = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
                    "invocation":{"stdout":{"max":maximum}}});
                for mode in [&[][..], &["--native"], &["--wasm"]] {
                    let caps = "process.args.read,process.stderr.write,process.stdin.read,process.stdout.write";
                    let out = invoke(&source, &p.to_string(), caps, mode, b"abc");
                    assert_eq!(
                        out.status.code(),
                        Some(status),
                        "{mode:?} {out:?}\n{source}"
                    );
                    assert_eq!(out.stdout, stdout, "{mode:?}");
                }
            }
        }
    }
}

/// A refused call releases what is live there, exactly once.
#[test]
fn a_refused_argument_count_releases_every_native_owner() {
    use semaprax::hosted_interpreter::{CommandEffectLimits, EffectLimit};
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    use crate::long_writes::COUNTER;
    // Without the early loop exit the shared epilogue releases the owners.
    let shared = COUNTED
        .replace("if i == 2 { continue; } else { }\n", "")
        .replace("seen == 6usize", "seen == 8usize");
    for (source, exact, needed) in [(COUNTED, true, 4), (&*shared, false, 5)] {
        let program = semaprax::check(source, "counted.spx").unwrap();
        let program = semaprax::hir::resolve(&program).unwrap();
        // The last call sits in a branch with an owner of its own.
        for (maximum, status) in [(needed, 0), (needed - 1, 2), (1, 2)] {
            let limits = CommandEffectLimits {
                arguments_read: EffectLimit {
                    minimum: 0,
                    maximum: Some(maximum),
                },
                ..CommandEffectLimits::default()
            };
            let c = semaprax::codegen::emit_hir_c_with_line_command_budget(
                &program, "line.run", &limits,
            )
            .unwrap();
            assert_eq!(c.contains("spx_canonical_cleanup_done = true;"), exact);
            let c = format!("{COUNTER}{c}");
            let binary = crate::backend::Binary::program("counted_exits", &c, Some("-O0"));
            let mut command = binary.command();
            command.args(["x", "y"]);
            let (out, written) = piped_command::run(&mut command, b"abc");
            written.unwrap();
            assert_eq!(out.status.code(), Some(status), "{out:?}");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.ends_with("live 0\n"), "{exact} {maximum}: {stderr}");
        }
    }
}

#[test]
fn command_policy_cli_wasm_checks_binary_boundaries_and_host_configuration() {
    let p = json!({"schema":"semaprax.command-policy.v1","entry":"line.run"});
    let input = [0xff, 0, 0x80, 0x41].repeat(8192);
    let out = invoke(ECHO, &p.to_string(), CAPS, &["--wasm"], &input);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, input.repeat(2));
    assert!(out.stderr.is_empty());
    for bytes in [32769, 65537] {
        let out = invoke(ECHO, &p.to_string(), CAPS, &["--wasm"], &vec![42; bytes]);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let out = invoke(
        ECHO,
        &p.to_string(),
        "process.stdout.write",
        &["--wasm"],
        SECRET,
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(
        out.stderr,
        failed("denied process.stdin.read: limit 0, used 0").as_bytes()
    );
}

#[cfg(unix)]
#[test]
fn command_policy_cli_cross_check_prevents_disagreeing_release() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("policy-result");
    let path = dir.join("node");
    // A test double produces a correctly framed but wrong answer for echo.
    std::fs::write(
        &path,
        "#!/bin/sh\n/bin/cat >/dev/null\nprintf '\\001\\001\\000\\000\\000\\000\\000\\000\\000X'\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(dir.join("app.spx"), ECHO).unwrap();
    for verify in [false, true] {
        let mut p = policy();
        if verify {
            p["calls"] = json!([{"function":"line.run","limits":{"stdout":{"min":1}}}]);
        }
        std::fs::write(dir.join("policy.json"), p.to_string()).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        cmd.current_dir(&dir).env("PATH", dir.as_os_str()).args([
            "run",
            "app.spx",
            "--caps",
            CAPS,
            "--policy",
            "policy.json",
            "--wasm",
        ]);
        let out = piped_command::run(&mut cmd, b"ab").0;
        if verify {
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty());
            assert_eq!(out.stderr, b"SEMAPRAX language command failed\n");
        } else {
            assert!(out.status.success(), "{out:?}");
            assert_eq!(out.stdout, b"X");
        }
    }
}

fn preview(source: &str, policy: &str, caps: &str, extra: &[&str]) -> Value {
    let flags = [&["--policy-preview"][..], extra].concat();
    let out = invoke(source, policy, caps, &flags, SECRET);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty());
    assert!(!out.stdout.windows(SECRET.len()).any(|w| w == SECRET));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.command-policy-preview.v1");
    assert_eq!(report["authority"], "none");
    report
}

#[test]
fn command_policy_cli_preview_binds_exact_bytes_and_effective_limits() {
    use semaprax::audit_capsule::sha256_digest;
    // Evaluating with one step would exhaust fuel. Admission still succeeds.
    let flags = &["--max-steps", "1"];
    let report = preview(ECHO, POLICY, CAPS, flags);
    assert_eq!(report["source_digest"], sha256_digest(ECHO.as_bytes()));
    assert_eq!(report["policy_digest"], sha256_digest(POLICY.as_bytes()));
    assert_eq!(report["backend"], "interpreter");
    assert_eq!(report["interpreter_max_steps"], 1);
    assert_eq!(report["entry"], "line.run");
    assert_eq!(
        report["permits"],
        json!([
            "process.args.read",
            "process.stderr.write",
            "process.stdin.read",
            "process.stdout.write"
        ])
    );
    assert_eq!(
        report["declared"],
        json!(["process.stdin.read", "process.stdout.write"])
    );
    assert_eq!(report["granted"], report["declared"]);
    assert_eq!(
        report["invocation"],
        json!({
            "args":{"min":0,"max":0},"stdin":{"min":1,"max":null},
            "stdout":{"min":2,"max":2},"stderr":{"min":0,"max":0}
        })
    );
    assert_eq!(
        report["publication"],
        json!({
            "allow_stdout":true, "allow_stderr":false, "stdout":64,"stderr":null,"total":64
        })
    );
    assert!(report.get("used").is_none());
    assert_eq!(report, preview(ECHO, POLICY, CAPS, flags));
    let source_drift = preview(&format!("{ECHO}\n"), POLICY, CAPS, flags);
    assert_ne!(source_drift["source_digest"], report["source_digest"]);
    assert_eq!(source_drift["policy_digest"], report["policy_digest"]);
    let policy_drift = preview(ECHO, &format!("{POLICY} "), CAPS, flags);
    assert_ne!(policy_drift["policy_digest"], report["policy_digest"]);
    assert_eq!(policy_drift["source_digest"], report["source_digest"]);

    let minimal = r#"{"schema":"semaprax.command-policy.v1","entry":"line.run"}"#;
    let denied = preview(ECHO, minimal, "none", &[]);
    assert_eq!(denied["granted"], json!([]));
    assert_eq!(denied["declared"], report["declared"]);
    assert_eq!(denied["invocation"]["stdin"]["max"], 0);
    assert_eq!(denied["invocation"]["stdout"]["max"], 0);
    let caps = "process.args.read";
    assert_eq!(
        preview(ECHO, minimal, caps, &["--", "private argument"]),
        preview(ECHO, minimal, caps, &[])
    );
}

#[test]
fn command_policy_cli_preview_shares_admission_and_refuses_ambiguous_options() {
    let mut stale = policy();
    stale["calls"] = json!([{"function":"line.missing","limits":{}}]);
    for backend in [&[][..], &["--native"], &["--wasm"]] {
        let flags = [&["--policy-preview"][..], backend].concat();
        for extra in [backend, &flags] {
            let out = invoke(ECHO, &stale.to_string(), CAPS, extra, SECRET);
            assert_eq!(out.status.code(), Some(1), "{out:?}");
            assert!(out.stdout.is_empty());
            assert!(String::from_utf8_lossy(&out.stderr).contains("SPX-F101"));
        }
    }
    for (caps, extra) in [
        ("none", &[][..]),
        ("network.connect", &[]),
        (CAPS, &["--policy-preview"]),
        (CAPS, &["--", "private argument"]),
    ] {
        let flags = [&["--policy-preview"][..], extra].concat();
        let out = invoke(ECHO, POLICY, caps, &flags, SECRET);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private argument"));
    }
    let out = invoke(ECHO, "{", CAPS, &["--policy-preview"], SECRET);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid policy shape or size"));
}

#[test]
fn command_policy_cli_preview_leaves_input_and_providers_untouched() {
    use std::io::Seek;
    let dir = TempDir::new("policy-preview");
    std::fs::write(dir.join("app.spx"), ECHO).unwrap();
    let mut p = policy();
    p["calls"] = json!([{"function":"line.run","limits":{"stdout":{"max":1}}}]);
    std::fs::write(dir.join("policy.json"), p.to_string()).unwrap();
    std::fs::write(dir.join("input"), SECRET).unwrap();
    let mut stdin = std::fs::File::open(dir.join("input")).unwrap();
    for (mode, backend) in [
        (&[][..], "interpreter"),
        (&["--native"], "native"),
        (&["--wasm"], "wasm"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&dir)
            .env("PATH", dir.as_os_str())
            .stdin(stdin.try_clone().unwrap())
            .args([
                "run",
                "app.spx",
                "--policy-preview",
                "--caps",
                CAPS,
                "--policy",
                "policy.json",
            ])
            .args(mode)
            .output()
            .unwrap();
        assert_eq!(stdin.stream_position().unwrap(), 0);
        assert!(out.status.success(), "{out:?}");
        assert!(out.stderr.is_empty());
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["backend"], backend);
        assert_eq!(report["calls"][0]["function"], "line.run");
        assert_eq!(report["calls"][0]["limits"]["stdout"]["max"], 1);
        assert_eq!(report["calls"][0]["limits"]["args"]["max"], 0);
    }
}

/// A policy that names no `fn() -> bool` gets one message on every engine.
#[test]
fn command_policy_cli_names_the_entry_it_needs() {
    for (entry, message) in [
        ("line.absent", "no function has the identity `line.absent`"),
        ("main", "the policy entry `main` is not a `fn() -> bool`"),
    ] {
        let mut p = policy();
        p["entry"] = json!(entry);
        for engine in [&[][..], &["--native"], &["--wasm"]] {
            let out = invoke(ECHO, &p.to_string(), CAPS, engine, b"");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{stderr}");
            assert!(out.stdout.is_empty());
            assert!(stderr.contains(message), "{stderr}");
            assert!(stderr.contains("runs without a policy"), "{stderr}");
        }
    }
}

/// A late channel limit settles both streams, including a complete earlier diagnostic.
#[test]
fn command_policy_cli_early_stderr_and_late_stdout_settle_together() {
    let source = r#"
module test.two_streams;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stderr.write, process.stdout.write } {
    let early = arg_utf8(0usize);
    let raw_note = str_as_bytes(early);
    let note = byte_range(raw_note, 0usize, byte_len(raw_note));
    let err = stderr_append(note);
    let late = arg_utf8(1usize);
    let raw_body = str_as_bytes(late);
    let body = byte_range(raw_body, 0usize, byte_len(raw_body));
    let out = stdout_append(body);
    err == byte_len(note) && out == byte_len(body)
}
@id("main") fn main() -> i64 { 0 }
"#;
    let caps = "process.args.read,process.stdout.write,process.stderr.write";
    let early = "π-trace";
    let late = "private-payload-".repeat(128);
    let args = ["--", early, late.as_str()];
    for (out, err, refusal) in [
        (late.len(), early.len(), None),
        (
            late.len() - 1,
            early.len(),
            Some(("standard output", late.len() - 1)),
        ),
        (
            late.len(),
            early.len() - 1,
            Some(("standard error", early.len() - 1)),
        ),
    ] {
        let policy = json!({"schema":"semaprax.command-policy.v1","entry":"line.run",
            "invocation":{"stdout":{"min":1,"max":1},"stderr":{"min":1,"max":1}},
            "publication":{"stdout":out,"stderr":err,"total":early.len()+late.len()}})
        .to_string();
        for mode in [&[][..], &["--native"], &["--wasm"]] {
            let got = invoke(source, &policy, caps, &[mode, &args].concat(), &[]);
            if let Some((channel, limit)) = refusal {
                let reason = format!("denied publication of {channel}: limit {limit} bytes");
                assert_eq!(got.status.code(), Some(2), "{mode:?} {got:?}");
                assert!(got.stdout.is_empty());
                assert_eq!(got.stderr, failed(&reason).as_bytes(), "{mode:?}");
            } else {
                assert_eq!(got.status.code(), Some(0), "{mode:?} {got:?}");
                assert_eq!(got.stdout, late.as_bytes());
                assert_eq!(got.stderr, early.as_bytes());
            }
        }
        if refusal.is_some() {
            let flags = [&["--json"][..], &args].concat();
            let got = invoke(source, &policy, caps, &flags, &[]);
            assert_eq!(got.status.code(), Some(2), "{got:?}");
            assert!(got.stderr.is_empty());
            let text = String::from_utf8(got.stdout).unwrap();
            assert!(!text.contains("trace") && !text.contains("private-payload"));
            let report: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(report["outcome"], "publication_denied");
            for channel in ["stdout", "stderr"] {
                assert_eq!(report["used"][channel], 1);
                assert_eq!(report[format!("{channel}_bytes")], 0);
            }
        }
    }
}
