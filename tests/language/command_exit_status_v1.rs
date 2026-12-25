//! One exit status rule for `semaprax run` on the interpreter and with
//! `--native` (`docs/TEXT-TOOLKIT-V1.md`, "Exit status and the value of
//! `main`"), and single files that read standard input (#3001). The Web
//! package returns the value of `main`; `web_command_input.rs` compares it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::backend_tools::command_available;
use semaprax::{parse, verify};

static SERIAL: AtomicUsize = AtomicUsize::new(0);

struct Program(PathBuf);

impl Program {
    fn new(source: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "spx-command-exit-status-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("source.spx"), source).unwrap();
        let program = parse(source, Path::new("source.spx")).unwrap();
        assert!(verify::verify(&program).is_empty(), "{source}");
        Self(root)
    }

    /// Status, stdout and stderr of one run.
    fn run(&self, native: bool, arguments: &[&str], stdin: &[u8]) -> (i32, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.current_dir(&self.0).args(["run", "source.spx"]);
        if native {
            command.arg("--native");
        }
        let mut child = command
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A program without the permit never reads: a closed pipe is fine.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        let output = child.wait_with_output().unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n"),
        )
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn engines() -> &'static [bool] {
    if command_available("clang") {
        &[false, true]
    } else {
        &[false]
    }
}

/// The failures of the first-hour probe, one contract failure, and the same
/// failure in a program that prints and in a command-line program.
const FAILURES: &[(&str, &str)] = &[
    (
        "overflow",
        "module e.overflow;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    let mut x = 1;\n    for i in 0..70 {\n        x = x * 2;\n    }\n    x\n}\n",
    ),
    (
        "index",
        "module e.oob;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    let v: Vec<i64> = [1, 2, 3];\n    let mut i = 0usize;\n    let mut total = 0;\n    while i <= 3usize {\n        total += v[i];\n        i += 1usize;\n    }\n    total\n}\n",
    ),
    (
        "recursion",
        "module e.deep;\n\n@id(\"e.sum_to\")\nfn sum_to(n: i64) -> i64\n{\n    if n == 0 { 0 } else { n + sum_to(n - 1) }\n}\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    sum_to(1000)\n}\n",
    ),
    (
        "missing key",
        "module e.missing;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    let mut m: Map<string, i64> = map_new(4usize);\n    m[\"a\"] = 1;\n    m[\"zz\"]\n}\n",
    ),
    (
        "push over capacity",
        "module e.push;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    let mut v = vec_with_capacity<i64>(2usize);\n    for i in 0..5 {\n        v = vec_push<i64>(v, i);\n    }\n    i64_from_usize(v.len())\n}\n",
    ),
    (
        "slice inside a character",
        "module e.slice;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    let s = \"a\u{f1}b\";\n    let t = string_slice(s, 0, 2);\n    string_len(t)\n}\n",
    ),
    (
        "contract",
        "module e.contract;\n\n@id(\"e.need\")\nfn need(n: i64) -> i64\n    requires n > 0\n{\n    n\n}\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    need(0)\n}\n",
    ),
    (
        "printing program",
        "module e.divzero;\n\npermit { process.stdout.write }\n\n@id(\"e.div\")\nfn div(a: i64, b: i64) -> i64\n{\n    a / b\n}\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(string_from_i64(div(1, 0)));\n    0\n}\n",
    ),
    (
        "command-line program",
        "module e.cfail;\n\npermit { process.args.read, process.stdout.write }\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.args.read, process.stdout.write }\n{\n    println(\"hi\");\n    let v: Vec<i64> = [1, 2, 3];\n    v[args_len() + 7usize]\n}\n",
    ),
];

#[test]
fn a_run_time_failure_is_status_one_on_every_engine() {
    for (name, source) in FAILURES {
        let program = Program::new(source);
        // A line that was printed before the failure stays (#3039).
        let printed = if source.contains("\"hi\"") {
            "hi\n"
        } else {
            ""
        };
        for &native in engines() {
            let (status, stdout, stderr) = program.run(native, &[], b"");
            assert_eq!(
                (status, stdout.as_str()),
                (1, printed),
                "{name} native={native}: {stderr}"
            );
            assert!(!stderr.is_empty(), "{name} native={native}");
        }
    }
}

const RANGE: &str = "module e.exitcode;\n\npermit { process.args.read, process.stdout.write }\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.args.read, process.stdout.write }\n{\n    println(\"hi\");\n    if args_len() == 0usize { 300 } else { if args_len() == 1usize { 0 - 1 } else { 255 } }\n}\n";

#[test]
fn the_value_of_main_follows_one_rule_on_every_engine() {
    // A command-line program: the value is the status, and a value outside
    // 0..=255 is reported with status 1 after the output.
    let program = Program::new(RANGE);
    for &native in engines() {
        for (arguments, value) in [(&[][..], "300"), (&["--", "a"][..], "-1")] {
            let (status, stdout, stderr) = program.run(native, arguments, b"");
            assert_eq!(
                (status, stdout.as_str()),
                (1, "hi\n"),
                "native={native}: {stderr}"
            );
            crate::probes::keeps_output(&stdout, &stderr);
            assert!(
                stderr.contains(&format!(
                    "returned {value}, outside the exit status range 0..=255"
                )),
                "native={native}: {stderr}"
            );
            // Both name the position of `main` (#3018).
            let place = if native {
                "(`main` at line 6, column 1)\n"
            } else {
                " at source.spx:6:1\n"
            };
            assert!(stderr.contains(place), "native={native}: {stderr}");
        }
        assert_eq!(
            program.run(native, &["--", "a", "b"], b""),
            (255, "hi\n".to_owned(), String::new()),
            "native={native}"
        );
    }
    // Without a permit the value is printed whole and the status is 0: no
    // range applies. With any permit, also the one a `println` implies, the
    // value is the status and is not printed.
    for (source, status, output) in [
        ("module e.plain;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    300\n}\n", 0, "300\n"),
        (
            "module e.prints;\n\npermit { process.stdout.write }\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(\"hi\");\n    7\n}\n",
            7,
            "hi\n",
        ),
        (
            "module e.implied;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    print(\"done\");\n    0\n}\n",
            0,
            "done",
        ),
    ] {
        let program = Program::new(source);
        for &native in engines() {
            assert_eq!(
                program.run(native, &[], b""),
                (status, output.to_owned(), String::new()),
                "native={native}: {source}"
            );
        }
    }
    // A printing `main` that returns its answer is told the way out.
    let program = Program::new(
        "module e.answer;\n\n@id(\"e.main\")\nfn main() -> i64\n{\n    println(\"hi\");\n    0 - 300\n}\n",
    );
    for &native in engines() {
        let (status, stdout, stderr) = program.run(native, &[], b"");
        assert_eq!(
            (status, stdout.as_str()),
            (1, "hi\n"),
            "native={native}: {stderr}"
        );
        assert!(
            stderr.contains("returned -300, outside the exit status range 0..=255"),
            "native={native}: {stderr}"
        );
        assert!(
            stderr.contains(
                "end `main` with `0`, and print a result with `println(string_from_i64(value));`"
            ),
            "native={native}: {stderr}"
        );
    }
}

/// A file that verifies and that no engine runs is told which permit it is
/// and what works today, with or without arguments (#3036).
#[test]
fn a_permit_that_run_does_not_serve_is_named_on_every_engine() {
    let program = Program::new(
        "module e.env;\n\npermit { process.args.read, process.environment.read }\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.args.read, process.environment.read }\n{\n    string_len(env_get_or(\"N\", \"x\")) + i64_from_usize(args_len())\n}\n",
    );
    for &native in engines() {
        for arguments in [&[][..], &["--", "a"][..]] {
            let (status, stdout, stderr) = program.run(native, arguments, b"");
            assert_eq!(
                (status, stdout.as_str()),
                (1, ""),
                "native={native}: {stderr}"
            );
            assert!(
                stderr
                    .contains("does not run a single file that permits `process.environment.read`"),
                "native={native}: {stderr}"
            );
            assert!(
                stderr.contains("`arg_utf8(0usize)`"),
                "native={native}: {stderr}"
            );
            assert!(
                !stderr.contains("add `process.args.read`"),
                "native={native}: {stderr}"
            );
        }
    }
}

/// `stdin_text()` and `arg_i64(i)` are provided as source: the file writes
/// the permit and the caller the `uses` line, and both engines agree (#3036).
const HEAD: &str = "module e.head;\n\npermit { process.args.read, process.stdin.read }\n\n@id(\"e.main\")\nfn main() -> i64\n    uses { process.args.read, process.stdin.read }\n{\n    let limit = match arg_i64(0usize) {\n        Some(n) => n,\n        None => {\n            eprintln(\"usage: head <count>\");\n            return 2;\n        },\n    };\n    let lines: Vec<string> = string_lines(stdin_text());\n    let mut shown = 0;\n    for line in lines {\n        if shown < limit {\n            println(line);\n            shown += 1;\n        }\n    }\n    0\n}\n";

#[test]
fn provided_command_line_functions_run_on_every_engine() {
    let program = Program::new(HEAD);
    for &native in engines() {
        assert_eq!(
            program.run(native, &["--", "2"], b"a\nb\nc\n"),
            (0, "a\nb\n".to_owned(), String::new()),
            "native={native}"
        );
        for arguments in [&[][..], &["--", "two"][..]] {
            assert_eq!(
                program.run(native, arguments, b"a\n"),
                (2, String::new(), "usage: head <count>\n".to_owned()),
                "native={native}"
            );
        }
    }
    // The `permit` alone is enough: the parser writes the `uses` line.
    let short = HEAD.replace("    uses { process.args.read, process.stdin.read }\n", "");
    assert_ne!(short, HEAD);
    let program = Program::new(&short);
    for &native in engines() {
        assert_eq!(
            program.run(native, &["--", "1"], b"a\nb\n"),
            (0, "a\n".to_owned(), String::new()),
            "native={native}"
        );
    }
    // Without both lines, each refusal names the whole set to write, so one
    // edit of `uses` and one of `permit` settle both.
    let bare = HEAD
        .replace("permit { process.args.read, process.stdin.read }\n\n", "")
        .replace("    uses { process.args.read, process.stdin.read }\n", "");
    let errors = verify::verify(&parse(&bare, Path::new("source.spx")).unwrap());
    let missing: Vec<_> = errors.iter().filter(|row| row.code == "SPX-E102").collect();
    assert_eq!(missing.len(), 2, "{}", errors.len());
    for row in missing {
        let help = row.help.as_deref().unwrap_or("");
        assert!(help.contains("process.args.read, "), "{help}");
        assert!(help.contains("process.stdin.read"), "{help}");
        assert!(help.contains("`permit { process.args.read, "), "{help}");
    }
}

const FILES: &str = r#"module repro.files;

permit { fs.read }

@id("repro.files.main")
fn main() -> i64
    uses { fs.read }
{
    println(string_from_i64(file_status(str"present.txt")));
    println(string_from_i64(file_status(str"absent.txt")));
    println(string_from_i64(file_status(str"../outside.txt")));
    println(string_from_i64(file_status(str"dir")));
    println(string_from_i64(file_status(str"big.txt")));
    let found: string = file_read_text_or(str"present.txt", str"fallback\n");
    print(found);
    let missing: string = file_read_text_or(str"absent.txt", str"fallback\n");
    print(missing);
    match file_read_text_result(str"absent.txt") {
        Ok(text) => string_len(text),
        Err(code) => code + 40,
    }
}
"#;

/// NOT RUN where it was written (#3036): the frozen binary has no `file_status`.
#[test]
fn a_file_that_cannot_be_read_is_a_value_on_every_engine() {
    let program = Program::new(FILES);
    std::fs::write(program.0.join("present.txt"), "hello\n").unwrap();
    std::fs::create_dir(program.0.join("dir")).unwrap();
    std::fs::write(program.0.join("big.txt"), vec![b'x'; 1_048_577]).unwrap();
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b""),
            (
                42,
                "0\n2\n1\n7\n4\nhello\nfallback\n".to_owned(),
                String::new()
            ),
            "native={native}"
        );
    }
    // The answer is a value under the same authority as the read: without
    // the lines the refusal names `fs.read`, and nothing is implied.
    let bare = FILES
        .replace("permit { fs.read }\n\n", "")
        .replace("    uses { fs.read }\n", "");
    let errors = verify::verify(&parse(&bare, Path::new("source.spx")).unwrap());
    assert!(
        errors
            .iter()
            .any(|row| row.code == "SPX-E102"
                && row.help.as_deref().unwrap_or("").contains("fs.read")),
        "{}",
        errors.len()
    );
}

/// A program that only lends literal paths makes no text of its own; the native
/// build still needs the text runtime that the file helpers call. NOT RUN.
#[test]
fn a_file_status_without_any_owned_text_runs_on_every_engine() {
    let program = Program::new(
        r#"module repro.status;

permit { fs.read }

@id("repro.status.state")
fn state(path: borrow str) -> i64
    uses { fs.read }
{
    match file_status(path) { 0 => 1, 2 => 20, code => code + 100, }
}

@id("repro.status.main")
fn main() -> i64
    uses { fs.read }
{
    state(str"present.txt") + state(str"absent.txt")
}
"#,
    );
    std::fs::write(program.0.join("present.txt"), "hello\n").unwrap();
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b""),
            (21, String::new(), String::new()),
            "native={native}"
        );
    }
}

/// A result of `string_lines` or `string_split` past the list limit names
/// that limit on both engines, at the call (#3036). The words are those of
/// `semaprax.vec.v1/3` after the list limit was raised to 1,048,576 texts;
/// the input needs the single-file input limit of 16 MiB.
/// NOT RUN where it was written: neither is in the frozen binary.
#[test]
fn lines_past_the_list_limit_name_the_limit_on_every_engine() {
    let program = |call: &str| {
        Program::new(&format!(
            "module repro.many;\n\npermit {{ process.stdin.read }}\n\n@id(\"repro.many.main\")\nfn main() -> i64\n    uses {{ process.stdin.read }}\n{{\n    let parts: Vec<string> = {call};\n    println(string_from_usize(parts.len()));\n    0\n}}\n"
        ))
    };
    // One line, and one field, more than a `Vec<string>` holds.
    let over = vec![b'\n'; 1_048_577];
    for (call, input) in [
        ("string_lines(stdin_text())", &over[..]),
        ("string_split(stdin_text(), \"\\n\")", &over[..1_048_576]),
    ] {
        let program = program(call);
        for &native in engines() {
            // The count of the lines is input-sized work for the interpreter.
            let arguments: &[&str] = if native {
                &[]
            } else {
                &["--max-steps", "100000000"]
            };
            let (code, stdout, stderr) = program.run(native, arguments, input);
            assert_eq!(
                (code, stdout.as_str()),
                (1, ""),
                "native={native}: {stderr}"
            );
            assert!(
                stderr.contains("1048576 texts"),
                "native={native} {call}: {stderr}"
            );
            if !native {
                assert!(stderr.contains("source.spx:9:"), "{call}: {stderr}");
            }
        }
    }
}

const STDIN: &str = "module repro.stdin;\n\npermit { process.args.read, process.stdin.read, process.stdout.write }\n\n@id(\"repro.main\")\nfn main() -> i64\n    uses { process.args.read, process.stdin.read, process.stdout.write }\n{\n    let input = stdin_read();\n    println(string_from_usize(byte_len(bytes_as_slice(input))));\n    i64_from_usize(args_len())\n}\n";

#[test]
fn a_single_file_reads_standard_input_on_every_engine() {
    let refusal =
        "SEMAPRAX single-file command: stdin and arguments must be at most 16777216 bytes together\n";
    assert_eq!(refusal.trim_end(), semaprax::source_command::STDIN_REFUSAL);
    let program = Program::new(STDIN);
    // The single-file profile's own limit (#3036), not the 65,536 bytes of
    // the Project command profiles. NOT RUN where it was written.
    let full = vec![b'x'; semaprax::source_command::INPUT_BYTES];
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b"hello\n"),
            (0, "6\n".to_owned(), String::new()),
            "native={native}"
        );
        assert_eq!(
            program.run(native, &["--", "a", "b"], b""),
            (2, "0\n".to_owned(), String::new()),
            "native={native}"
        );
        assert_eq!(
            program.run(native, &[], &full),
            (0, "16777216\n".to_owned(), String::new()),
            "native={native}"
        );
        let refusal = if native {
            refusal.to_owned()
        } else {
            format!("{refusal}hint: run `semaprax run --help` for usage\n")
        };
        // Arguments and standard input share the 16,777,216 bytes.
        let over = [&full[..], &b"y"[..]].concat();
        for (arguments, bytes) in [(&["--", "a"][..], &full[..]), (&[][..], &over[..])] {
            assert_eq!(
                program.run(native, arguments, bytes),
                (2, String::new(), refusal.clone()),
                "native={native}"
            );
        }
    }
    // The probe's program: only the two permits it declared.
    let probe = Program::new(
        &STDIN
            .replace("process.args.read, ", "")
            .replace("i64_from_usize(args_len())", "0"),
    );
    for &native in engines() {
        assert_eq!(
            probe.run(native, &[], b"ab"),
            (0, "2\n".to_owned(), String::new()),
            "native={native}"
        );
    }
}

/// The bytes of standard input are one owned `Bytes` value as long as the
/// input limit allows, and a view of it is read at that length. A value the
/// program makes keeps the bound of an owned `Bytes` on every engine: a copy
/// of a view one byte over 131,072 is refused with `semaprax.byte-buffer.v1`
/// 2 on both (#3036). The web has the same bound for a copy of a long text
/// (`printing_web.rs`); it has no standard input of this length.
/// NOT RUN where it was written.
#[test]
fn a_copy_of_long_standard_input_keeps_the_bound_of_owned_bytes() {
    let program = |body: &str| {
        Program::new(&format!(
            "module repro.copy;\n\npermit {{ process.stdin.read }}\n\n@id(\"repro.copy.main\")\nfn main() -> i64\n    uses {{ process.stdin.read }}\n{{\n    let input = stdin_read();\n{body}    0\n}}\n"
        ))
    };
    let length = "println(string_from_usize(byte_len(bytes_as_slice(kept))));\n";
    let copy = program(&format!(
        "    let kept = bytes_copy(bytes_as_slice(input));\n    {length}"
    ));
    // The same copy in a program with a view of a text, whose native runtime
    // reads long views through another check.
    let with_text = program(&format!(
        "    let text: string = \"t\";\n    let seen = byte_len(str_as_bytes(string_as_str(text)));\n    let kept = bytes_copy(bytes_as_slice(input));\n    println(string_from_usize(seen));\n    {length}"
    ));
    // Reading, ranging and indexing the long value itself is no copy.
    let view = program(
        "    let all = bytes_as_slice(input);\n    let tail = byte_range(all, 131072usize, byte_len(all));\n    println(string_from_usize(byte_len(tail)));\n",
    );
    let bound = 131_072;
    let input = vec![b'x'; 300_000];
    for &native in engines() {
        assert_eq!(
            copy.run(native, &[], &input[..bound]),
            (0, "131072\n".to_owned(), String::new()),
            "native={native}"
        );
        assert_eq!(
            with_text.run(native, &[], &input[..bound]),
            (0, "1\n131072\n".to_owned(), String::new()),
            "native={native}"
        );
        assert_eq!(
            view.run(native, &[], &input),
            (0, "168928\n".to_owned(), String::new()),
            "native={native}"
        );
        for program in [&copy, &with_text] {
            for over in [bound + 1, input.len()] {
                let (code, stdout, stderr) = program.run(native, &[], &input[..over]);
                assert_eq!(
                    (code, stdout.as_str()),
                    (1, ""),
                    "native={native} {over}: {stderr}"
                );
                let status = if native {
                    "semaprax.byte-buffer.v1/2"
                } else {
                    "\"domain_id\":\"semaprax.byte-buffer.v1\",\"code\":2"
                };
                assert!(stderr.contains(status), "native={native} {over}: {stderr}");
            }
        }
    }
}

const UPPER: &str = "module repro.upper;\n\npermit { process.stdin.read, process.stdout.write }\n\n@id(\"repro.main\")\nfn main() -> i64\n    uses { process.stdin.read, process.stdout.write }\n{\n    let input = stdin_read();\n    let text: string = string_from_utf8(bytes_as_slice(input));\n    println(string_to_upper(text));\n    0\n}\n";

/// Work on every character of a text needs more steps for a longer one: the
/// default budget grows with what the program reads (#3036). A budget the
/// caller names does not, and the refusal says how many steps the run needs.
#[test]
fn the_default_step_budget_grows_with_the_input() {
    let text = "aZ-".repeat(10_000);
    let printed = (0, format!("{}\n", text.to_uppercase()), String::new());
    let piped = Program::new(UPPER);
    let file = Program::new(
        &UPPER
            .replace("process.stdin.read", "fs.read")
            .replace("let input = stdin_read();", "let path = \"text.txt\";")
            .replace(
                "string_from_utf8(bytes_as_slice(input))",
                "file_read_text(string_as_str(path))",
            ),
    );
    std::fs::write(file.0.join("text.txt"), &text).unwrap();
    for &native in engines() {
        assert_eq!(piped.run(native, &[], text.as_bytes()), printed);
        #[cfg(unix)]
        assert_eq!(file.run(native, &[], b""), printed);
    }
    let named = ["--max-steps", "1000000"];
    let (status, stdout, stderr) = piped.run(false, &named, text.as_bytes());
    assert_eq!((status, stdout.as_str()), (1, ""));
    let needed = stderr
        .strip_prefix("single-file execution exhausted its step budget of 1000000; it needs ")
        .and_then(|rest| rest.split_once(", so run it with `--max-steps "))
        .unwrap_or_else(|| panic!("{stderr}"))
        .0;
    assert_eq!(
        piped.run(false, &["--max-steps", needed], text.as_bytes()),
        printed
    );
}

/// 70,000 insertions of a program without input took 1,190,313 steps, more than
/// the default of 1,000,000.
#[test]
fn the_default_step_budget_builds_a_large_map() {
    let program = Program::new(
        "module app.counts;\n\npermit { process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let mut m = map_new<string, i64>(70000usize);\n    let mut i = 0;\n    while i < 70000 {\n        m = map_add<string, i64>(m, string_from_i64((i * 40503) % 70000), 1);\n        i = i + 1;\n        0\n    }\n    println(string_from_usize(map_len<string, i64>(m)));\n    0\n}\n",
    );
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b""),
            (0, "70000\n".to_owned(), String::new()),
            "native={native}"
        );
    }
}

/// A program that reads standard input prints as often as one that does not:
/// its repeated `println` becomes the appends (#3018; it was `SPX-T269`).
#[test]
fn a_single_file_that_reads_standard_input_prints_repeatedly() {
    let program = Program::new(
        "module app.multi;\n\npermit { process.stdin.read, process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdin.read, process.stdout.write }\n{\n    let input = stdin_read();\n    println(\"start\");\n    for i in 0..3 {\n        println(string_from_i64(i));\n    }\n    println(string_from_usize(byte_len(bytes_as_slice(input))));\n    0\n}\n",
    );
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b"abc"),
            (0, "start\n0\n1\n2\n3\n".to_owned(), String::new()),
            "native={native}"
        );
    }
}

#[test]
fn a_host_operation_outside_the_single_file_profile_names_the_route() {
    // The ordinary native emitter has no command input; `run --native` and
    // `build` choose the command-line profile for this file instead.
    let program = parse(STDIN, Path::new("stdin.spx")).unwrap();
    let error = semaprax::codegen::emit_c(&program).unwrap_err();
    assert_eq!(error.code, "SPX-B103");
    let help = error.help.unwrap_or_default();
    assert!(
        help.contains("`process.stdin.read`") && help.contains("Project"),
        "{help}"
    );
    assert!(semaprax::codegen::emit_c_with_source_command(&program).is_ok());
}

/// A file that permits standard input is a command-line program, so a function
/// that streams it is refused even where `main` never calls it. The advice
/// names the form that reads standard input, not the one for files.
#[test]
fn a_single_file_that_streams_standard_input_is_told_of_stdin_read() {
    let source = "module app.stream;\n\npermit { process.stdin.read }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n\n@id(\"app.command\")\nfn command() -> i64\n    uses { process.stdin.read }\n{\n    let mut reader = stdin_stream_open();\n    while !stdin_stream_eof(reader) {\n        reader = stdin_stream_next(reader);\n        0\n    }\n    0\n}\n";
    let program = Program::new(source);
    for &native in engines() {
        let (status, stdout, stderr) = program.run(native, &[], b"");
        assert_eq!((status, stdout.as_str()), (1, ""), "native={native}");
        assert!(
            stderr.contains("SPX-T273") && stderr.contains("`stdin_read`"),
            "native={native}: {stderr}"
        );
        assert!(!stderr.contains("file_read_text"), "{stderr}");
    }
}

const LITERAL_PATHS: &str = r#"permit { fs.read }

fn main() -> i64
{
    let name = "present.txt";
    let text = file_read_text("present.txt") + file_read_text(name);
    print(text);
    file_status("absent.txt") + file_status(name)
}
"#;

/// A path written as a literal, or held in a `string`, is lent to the host
/// reads as it is to a function of the file (#3036). NOT RUN where it was
/// written.
#[test]
fn a_literal_path_is_read_on_every_engine() {
    let program = Program::new(LITERAL_PATHS);
    std::fs::write(program.0.join("present.txt"), "hello\n").unwrap();
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b""),
            (2, "hello\nhello\n".to_owned(), String::new()),
            "native={native}"
        );
    }
}
