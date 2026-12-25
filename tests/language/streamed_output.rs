//! `semaprax run`, `run --native` and a built program publish each completed
//! write while the program runs (`docs/PRINTLN-V1.md`, "When output appears",
//! #3039). `--json` and the measuring second run publish nothing of their own.

use crate::backend_tools::command_available;
use crate::temp_dir::TempDir;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

/// One line, then work that lasts longer than the test waits, then another.
const LONG: &str = "module test.long;\npermit { process.stderr.write, process.stdout.write }\n@id(\"main\")\nfn main() -> i64\n    uses { process.stderr.write, process.stdout.write }\n{\n    eprintln(\"ready\");\n    println(\"start\");\n    let mut total = 0;\n    for i in 0..20000000000 {\n        total = (total * 31 + i) % 1000003;\n    }\n    println(\"end \" + string_from_i64(total));\n    0\n}\n";

fn corpus(source: &str) -> TempDir {
    let dir = TempDir::new("language-stream");
    std::fs::write(dir.join("main.spx"), source).unwrap();
    dir
}

/// One process per engine: the interpreter, and the built program, so that a
/// signal reaches the program itself.
fn programs(dir: &TempDir) -> Vec<Command> {
    let semaprax = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.current_dir(dir.path());
        command
    };
    let mut interpreter = semaprax();
    interpreter.args(["run", "main.spx", "--max-steps", "160000000"]);
    let mut programs = vec![interpreter];
    if command_available("clang") {
        let binary = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
        let built = semaprax()
            .args(["build", "main.spx", "-o"])
            .arg(&binary)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        programs.push(Command::new(binary));
    }
    programs
}

#[test]
fn a_line_reaches_a_pipe_while_the_program_runs() {
    let dir = corpus(LONG);
    for mut program in programs(&dir) {
        let mut child = program
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let running = child.try_wait().unwrap().is_none();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!((line.as_str(), running), ("start\n", true));
    }
}

/// A file gets full blocks, and an interrupted run still leaves what it had
/// printed there.
#[cfg(unix)]
#[test]
fn an_interrupted_run_keeps_its_lines_in_a_file() {
    use std::os::unix::process::ExitStatusExt;

    let dir = corpus(LONG);
    for mut program in programs(&dir) {
        let path = dir.join("out.txt");
        let mut child = program
            .stdout(std::fs::File::create(&path).unwrap())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "ready\n");
        // `start` follows at once; the work after it lasts far longer.
        std::thread::sleep(std::time::Duration::from_secs(1));
        let sent = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        assert_eq!(child.wait().unwrap().signal(), Some(15));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "start\n");
    }
}

/// Stderr and stdout in one file have the order of the program, also where the
/// run then fails and its report follows.
#[test]
fn both_channels_keep_the_program_order_in_one_file() {
    let dir = corpus("module test.order;\npermit { process.args.read, process.stderr.write, process.stdout.write }\n@id(\"main\")\nfn main() -> i64\n    uses { process.args.read, process.stderr.write, process.stdout.write }\n{\n    for i in 0..3 {\n        println(\"out \" + string_from_i64(i));\n        eprintln(\"err \" + string_from_i64(i));\n    }\n    println(\"last\");\n    7 / i64_from_usize(args_len())\n}\n");
    for mut program in programs(&dir) {
        let path = dir.join("both.txt");
        let file = std::fs::File::create(&path).unwrap();
        let status = program
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1));
        let text = std::fs::read_to_string(&path).unwrap();
        let printed = "out 0\nerr 0\nout 1\nerr 1\nout 2\nerr 2\nlast\n";
        let report = text
            .strip_prefix(printed)
            .unwrap_or_else(|| panic!("{text}"));
        assert!(!report.contains("out "), "{text}");
        assert!(
            report.ends_with("  published before the failure: 7 lines (41 bytes) of output\n"),
            "{text}"
        );
    }
}

/// A run that exhausts its budget runs again to measure what it needs, and
/// `--json` holds the output in its envelope: neither prints a line twice.
#[test]
fn a_second_run_and_an_envelope_publish_no_line() {
    let dir = corpus("module test.twice;\npermit { process.stdout.write }\n@id(\"main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(\"first\");\n    let mut total = 0;\n    for i in 0..5000 { total += i; }\n    println(\"second\");\n    total\n}\n");
    let run = |arguments: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(dir.path())
            .args(["run", "main.spx"])
            .args(arguments)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    let (code, stdout, stderr) = run(&["--max-steps", "2000"]);
    assert_eq!((code, stdout.as_str()), (Some(1), "first\n"));
    assert!(stderr.contains("it needs "), "{stderr}");
    crate::probes::keeps_output(&stdout, &stderr);
    let (code, stdout, _) = run(&["--max-steps", "2000", "--json"]);
    assert_eq!(code, Some(1));
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.starts_with("{\"schema\":\"semaprax.single-file-command.v1\""));
}
