//! One single write of any size ends with a status in every command profile
//! (#2984): at the exact budget, one byte over it, and far over it.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::piped_command;
use crate::temp_dir::TempDir;
use semaprax::codegen;
use semaprax::diagnostic::Diagnostic;
use semaprax::hir::{self, ResolvedProgram};
use semaprax::hosted_interpreter::{
    execute_language_command, execute_stdout_transcript, HostedCommandInput,
};
use semaprax::interpreter::{CommandEvaluationOutcome, ResolvedEvaluationOutcome};

const PERMITS: &str =
    "process.args.read, process.stderr.write, process.stdin.read, process.stdout.write";
const FAILED: &str = "semaprax.command-output.v1/1";
/// The budget of both channels, one byte over it, 1 MiB and 2 MiB.
const TEXTS: [usize; 4] = [65_536, 65_537, 1 << 20, 1 << 21];

/// Counts the live blocks of the generated program.
pub(super) const COUNTER: &str = "#if defined(__linux__) && !defined(_DEFAULT_SOURCE)\n#define _DEFAULT_SOURCE 1\n#endif\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\nstatic long spx_test_live;\nstatic void spx_test_report(void) { fprintf(stderr, \"live %ld\\n\", spx_test_live); }\nstatic __attribute__((constructor)) void spx_test_start(void) { atexit(spx_test_report); }\nstatic void *spx_test_malloc(size_t size) { void *found = malloc(size); if (found) ++spx_test_live; return found; }\nstatic __attribute__((unused)) void *spx_test_calloc(size_t count, size_t size) { void *found = spx_test_malloc(count * size); if (found) memset(found, 0, count * size); return found; }\nstatic __attribute__((unused)) void *spx_test_realloc(void *value, size_t size) { if (!value) return spx_test_malloc(size); return realloc(value, size); }\nstatic __attribute__((unused)) void spx_test_free(void *value) { if (value) --spx_test_live; free(value); }\n#define malloc spx_test_malloc\n#define calloc spx_test_calloc\n#define realloc spx_test_realloc\n#define free spx_test_free\n";

/// Only the probe's final line passes through C's text stream. Measure
/// the command payload in bytes, excluding the complete native terminator.
pub(super) fn without_live_report(stderr: &str) -> Option<&str> {
    if cfg!(windows) {
        if let Some(sent) = stderr.strip_suffix("live 0\r\n") {
            return Some(sent);
        }
    }
    stderr.strip_suffix("live 0\n")
}

/// Statements that write `length` bytes `x` of a text built by doubling.
fn text(channel: &str, length: usize) -> String {
    let doublings = length.ilog2();
    format!(
        "    let mut text = \"x\";\n    for i in 0..{doublings} {{\n        let twin = string_from_str(string_as_str(text));\n        text += twin;\n    }}\n    text += \"{}\";\n    let view = string_as_str(text);\n    let count = {channel}_write(str_as_bytes(view));\n",
        "x".repeat(length - (1 << doublings))
    )
}

/// Statements that write `length` zero bytes of an owned `Bytes`.
fn bytes(channel: &str, length: usize) -> String {
    format!("    let owned = bytes_zeroed({length}usize);\n    let view = bytes_as_slice(owned);\n    let count = {channel}_write(view);\n")
}

/// A command that writes beside another live owner and below a loop that ends
/// an iteration early, which selects the exact cleanup routes.
fn command(channel: &str, result: &str, setup: &str, write: &str) -> String {
    let value = if result == "bool" { "true" } else { "0" };
    format!("module test.long;\npermit {{ {PERMITS} }}\n@id(\"long.run\")\nfn run() -> {result}\n    uses {{ process.stdin.read, process.{channel}.write }}\n{{\n{setup}    let kept = bytes_zeroed(16usize);\n    let mut seen = 0;\n    for i in 0..3 {{\n        if i == 1 {{ continue; }} else {{ }}\n        seen = seen + 1;\n    }}\n{write}    {value}\n}}\n@id(\"main\") fn main() -> i64 {{ 0 }}\n")
}

const SNAPSHOT: &str = "    let input = stdin_read();\n";
const STREAM: &str = "    let mut reader = stdin_stream_open();\n    while !stdin_stream_eof(reader) {\n        reader = stdin_stream_next(reader);\n        0\n    }\n";

fn resolve(source: &str) -> ResolvedProgram {
    let program = semaprax::check(source, "long.spx").unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    hir::resolve(&program).unwrap()
}

/// Runs a generated command. A failure names its status and every run frees
/// all it allocated.
fn native(label: &str, c: &str, channel: &str, length: usize, budget: usize) {
    let c = c.replace(
        "result_out->status_code = failure->code;",
        "result_out->status_code = failure->code; fprintf(stderr, \"%s/%u\\n\", failure->domain_id, (unsigned)failure->code);",
    );
    let binary = Binary::program(label, &format!("{COUNTER}{c}"), Some("-O0"));
    let (out, written) = piped_command::run(&mut binary.command(), b"abc");
    let _ = written;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let context = format!("{label} {channel} {length}: {:?}", out.status);
    let payload = without_live_report(&stderr).unwrap_or_else(|| panic!("{context}"));
    let sent = if channel == "stdout" {
        out.stdout.len()
    } else {
        out.stdout.len() + payload.len()
    };
    if length <= budget {
        assert_eq!((out.status.code(), sent), (Some(0), length), "{context}");
    } else {
        assert!(matches!(out.status.code(), Some(1 | 2)), "{context}");
        assert!(out.stdout.is_empty(), "{context}");
        assert!(stderr.contains(FAILED), "{context} {stderr}");
    }
}

type Emit = fn(&ResolvedProgram, &str) -> Result<String, Diagnostic>;

#[test]
fn a_long_write_ends_a_stream_command_with_its_status() {
    if !command_available("clang") {
        return;
    }
    let profiles: [(&str, &str, Emit); 5] = [
        ("stream", "bool", codegen::emit_hir_c_with_stdin_stream),
        (
            "exit",
            "i64",
            codegen::emit_hir_c_with_stdin_stream_exit_status,
        ),
        ("text", "i64", codegen::emit_hir_c_with_stdin_stream_text),
        ("data", "i64", codegen::emit_hir_c_with_stdin_stream_data),
        (
            "owned",
            "i64",
            codegen::emit_hir_c_with_stdin_stream_owned_data,
        ),
    ];
    for (label, result, emit) in profiles {
        let run = |channel: &str, length: usize, write: &str| {
            let program = resolve(&command(channel, result, STREAM, write));
            let c = emit(&program, "long.run").unwrap_or_else(|e| panic!("{label}: {e:?}"));
            native(label, &c, channel, length, 65_536);
        };
        for length in TEXTS {
            run("stdout", length, &text("stdout", length));
        }
        run("stderr", 1 << 21, &text("stderr", 1 << 21));
        for length in [65_536, 65_537, 131_072] {
            run("stderr", length, &bytes("stderr", length));
        }
    }
}

#[test]
fn a_long_write_ends_a_language_command_with_its_status() {
    let input = HostedCommandInput::default();
    for channel in ["stdout", "stderr"] {
        let writes = TEXTS.map(|length| (length, text(channel, length)));
        let bytes = [65_536, 65_537, 131_072].map(|length| (length, bytes(channel, length)));
        for (length, write) in writes.into_iter().chain(bytes) {
            let program = resolve(&command(channel, "bool", SNAPSHOT, &write));
            let run = execute_language_command(&program, "long.run", &input, 100_000).unwrap();
            let sent = run.stdout.len() + run.stderr.len();
            match run.evaluation.outcome {
                CommandEvaluationOutcome::ReturnedBool(true) if length <= 65_536 => {
                    assert_eq!(sent, length);
                }
                CommandEvaluationOutcome::LanguageFailure(status) if length > 65_536 => {
                    assert_eq!(format!("{}/{}", status.domain_id(), status.code()), FAILED);
                    assert_eq!(sent, 0);
                }
                outcome => panic!("{channel} {length}: {outcome:?}"),
            }
            if command_available("clang") {
                let c = codegen::emit_hir_c_with_language_command_io(&program, "long.run").unwrap();
                native("language", &c, channel, length, 65_536);
            }
        }
    }
}

/// Core Wasm refuses what can build a value over the budget, so a single write
/// over it cannot reach a module of the language command profile.
#[test]
fn core_wasm_refuses_the_commands_that_can_build_a_long_write() {
    for (write, code) in [
        (bytes("stdout", 65_537), "SPX-W115"),
        (text("stdout", 65_537), "SPX-W116"),
    ] {
        let root = TempDir::new("long-write");
        std::fs::write(
            root.join("app.spx"),
            command("stdout", "bool", SNAPSHOT, &write)
                .replace("        if i == 1 { continue; } else { }\n", ""),
        )
        .unwrap();
        std::fs::write(
            root.join("tests.spx"),
            "module test.checks;\n@id(\"checks.main\")\nfn main() -> i64 { 0 }\n",
        )
        .unwrap();
        let effects = PERMITS.replace(", ", "\", \"");
        std::fs::write(root.join("semaprax.toml"), format!("schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"long\"\nversion = \"0.1.0\"\nprofile = \"language-command-io.v1\"\n\n[modules]\nentry = \"test.long\"\nsources = [\"app.spx\", \"tests.spx\"]\ntests = [\"test.checks\"]\n\n[exports]\nweb = [\"long.run\"]\n\n[command]\nfunction = \"long.run\"\ninput = \"argv-utf8+stdin-bytes.v1\"\n\n[capabilities]\nrequired = [\"{effects}\"]\n")).unwrap();
        let cli = |arguments: &[&str]| {
            std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
                .current_dir(root.path())
                .args(arguments)
                .output()
                .unwrap()
        };
        assert!(cli(&["fmt", "."]).status.success());
        let out = cli(&["build", "semaprax.toml", "--target", "web", "-o", "web"]);
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(code), "{stderr}");
    }
}

#[test]
fn a_long_write_ends_a_stdout_transcript_with_its_status() {
    for (length, write) in TEXTS
        .map(|length| (length, text("stdout", length)))
        .into_iter()
        .chain([65_537, 131_072].map(|length| (length, bytes("stdout", length))))
    {
        let program = resolve(&format!("module test.long;\npermit {{ process.stdout.write }}\n@id(\"main\")\nfn main() -> i64\n    uses {{ process.stdout.write }}\n{{\n    let kept = bytes_zeroed(16usize);\n{write}    7\n}}\n"));
        let fits = length <= 65_536;
        let run = execute_stdout_transcript(&program, "main", 100_000).unwrap();
        match run.evaluation.outcome {
            ResolvedEvaluationOutcome::ReturnedI64(7) if fits => {
                assert_eq!(run.transcript.len(), length);
            }
            ResolvedEvaluationOutcome::LanguageFailure(status) if !fits => {
                assert_eq!(format!("{}/{}", status.domain_id(), status.code()), FAILED);
                assert!(run.transcript.is_empty());
            }
            outcome => panic!("{length}: {outcome:?}"),
        }
        if !command_available("clang") {
            continue;
        }
        // The function returns 0 with an empty result; it never ends its host.
        let c = codegen::emit_hir_c_with_stdout_transcript(&program).unwrap();
        let expected = if fits { length } else { 0 };
        let harness = format!("\nint main(void) {{ static struct spx_stdout_transcript_result_v1 seen; int ran = spx_stdout_transcript_run_v1(&seen); return ran == {} && seen.transcript_length == UINT64_C({expected}) ? 0 : 9; }}\n", i32::from(fits));
        let binary = Binary::probe("transcript", &format!("{COUNTER}{c}{harness}"), "-O0");
        let out = binary.command().output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{length}: {out:?}");
        assert_eq!(
            without_live_report(std::str::from_utf8(&out.stderr).unwrap()),
            Some(""),
            "{length}"
        );
    }
}

/// The resource profiles publish 1 MiB, also from `Bytes`. No single write there
/// can exceed that budget, because a String over 1 MiB ends the command. The write
/// is in a branch with owners of its own, which a refusal releases too.
#[cfg(unix)]
#[test]
fn a_long_write_in_a_selected_file_command_keeps_the_budget_of_its_profile() {
    if !command_available("clang") {
        return;
    }
    let program = |channel: &str, write: &str| {
        resolve(&format!("module test.long;\npermit {{ fs.read, process.args.read, process.stderr.write, process.stdout.write }}\n@id(\"main\")\nfn main() -> i64\n    uses {{ fs.read, process.args.read, process.{channel}.write }}\n{{\n    let kept = bytes_zeroed(16usize);\n    if args_len() == 1usize {{\n        let read = file_read_text(arg_utf8(0usize));\n        2\n    }} else {{\n{write}        0\n    }}\n}}\n"))
    };
    for channel in ["stdout", "stderr"] {
        for (length, write) in [65_537, 131_072]
            .map(|length| (length, bytes(channel, length)))
            .into_iter()
            .chain([65_536, 65_537, 1 << 20].map(|length| (length, text(channel, length))))
        {
            let program = program(channel, &write);
            let c = codegen::emit_hir_c_with_selected_file_resource_command(&program).unwrap();
            native("resource", &c, channel, length, 1 << 20);
            let c = codegen::emit_hir_c_with_selected_file_command(&program).unwrap();
            native("selected", &c, channel, length, 65_536);
        }
        let write = text(channel, 1 << 21);
        let c = codegen::emit_hir_c_with_selected_file_command(&program(channel, &write)).unwrap();
        native("selected", &c, channel, 1 << 21, 65_536);
    }
}

/// A String over the 1 MiB of the resource profiles ends the command with the
/// status of its output budget and publishes nothing. Every owner is released,
/// also one that waits as an argument, on both cleanup routes and in a callee.
#[cfg(unix)]
#[test]
fn a_string_over_the_resource_bound_ends_the_command_with_its_status() {
    if !command_available("clang") {
        return;
    }
    let program = |exit: &str, grow: &str| {
        resolve(&format!("module test.long;\npermit {{ fs.read, process.args.read, process.stdout.write }}\n@id(\"long.join\")\nfn join(left: string, right: string) -> string {{\n    let kept = string_from_str(string_as_str(right));\n    string_concat(string_concat(\"\", left), string_concat(right, kept))\n}}\n@id(\"main\")\nfn main() -> i64\n    uses {{ fs.read, process.args.read, process.stdout.write }}\n{{\n    let kept = bytes_zeroed(16usize);\n    let word = \"early\";\n    let first = stdout_append(str_as_bytes(string_as_str(word)));\n    let mut text = \"x\";\n    for i in 0..20 {{\n{exit}        let twin = string_from_str(string_as_str(text));\n        text += twin;\n    }}\n    if args_len() == 1usize {{\n        let read = file_read_text(arg_utf8(0usize));\n        2\n    }} else {{\n        let near = \"near\";\n        {grow}\n        let view = string_as_str(text);\n        if str_len_bytes(view) == 1048576 {{ 0 }} else {{ 3 }}\n    }}\n}}\n"))
    };
    for exit in ["", "        if i == 99 { continue; } else { }\n"] {
        for (grow, fits) in [
            ("text += \"\";", true),
            ("text += \"y\";", false),
            (
                "text = string_concat(string_concat(near, \"a\"), string_concat(text, \"b\"));",
                false,
            ),
            ("text = join(near, text);", false),
        ] {
            let program = program(exit, grow);
            let c = codegen::emit_hir_c_with_selected_file_resource_command(&program).unwrap();
            assert_eq!(
                c.contains("spx_canonical_cleanup_done = true;"),
                !exit.is_empty()
            );
            let length = if fits { 5 } else { usize::MAX };
            native("resource_string", &c, "stdout", length, 5);
        }
    }
}
