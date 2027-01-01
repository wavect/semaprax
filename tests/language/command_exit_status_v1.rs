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
        self.run_with(native, arguments, stdin, &[])
    }

    /// [`Program::run`] with these variables set for the run.
    fn run_with(
        &self,
        native: bool,
        arguments: &[&str],
        stdin: &[u8],
        variables: &[(&str, &str)],
    ) -> (i32, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.current_dir(&self.0).args(["run", "source.spx"]);
        command.envs(variables.iter().copied());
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

/// A program that writes a whole file, reads one or asks for one, by its
/// arguments: `new|atomic <path> <text>`, `read <path>`, `status <path>`.
#[cfg(unix)]
const FILES: &str = r#"module g.files;

permit { fs.read, fs.write, process.args.read, process.stdout.write }

@id("g.main")
fn main() -> i64
    uses { fs.read, fs.write, process.args.read, process.stdout.write }
{
    let name = string_from_str(arg_utf8(1usize));
    let view = string_as_str(name);
    let mode = string_from_str(arg_utf8(0usize));
    if mode == "read" {
        println(file_read_text(view));
        return 0;
    }
    if mode == "status" {
        return file_status(view);
    }
    let text = string_from_str(arg_utf8(2usize));
    let path = str_as_bytes(view);
    let data = str_as_bytes(string_as_str(text));
    let written = if mode == "new" {
        file_write_new(path, byte_len(path), data, byte_len(data))
    } else {
        file_write_atomic(path, byte_len(path), data, byte_len(data))
    };
    println("{}", written);
    0
}
"#;

#[cfg(unix)]
const VARIABLES: &str = "module g.env;\n\npermit { process.environment.read, process.stdout.write }\n\n@id(\"g.main\")\nfn main() -> i64\n    uses { process.environment.read, process.stdout.write }\n{\n    println(env_get_or(\"SPX_GRANTED\", \"none\") + \" \" + env_get_or(\"SPX_OTHER\", \"none\") + \" \" + string_from_i64(i64_from_usize(env_len())));\n    0\n}\n";

/// A directory beside the one a program runs in, removed when dropped.
#[cfg(unix)]
struct Outside(PathBuf);

#[cfg(unix)]
impl Outside {
    fn of(program: &Program) -> Self {
        let root = PathBuf::from(format!("{}-outside", program.0.display()));
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
}

#[cfg(unix)]
impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A run that failed with this `semaprax.filesystem.v1` code and printed nothing.
#[cfg(unix)]
fn refused_with(found: &(i32, String, String), code: u32, what: &str) {
    let (status, stdout, stderr) = found;
    assert_eq!((*status, stdout.as_str()), (1, ""), "{what}: {stderr}");
    assert!(
        stderr.contains(&format!(
            "\"domain_id\":\"semaprax.filesystem.v1\",\"code\":{code},"
        )) || stderr.contains(&format!("semaprax.filesystem.v1/{code}")),
        "{what}: expected code {code}: {stderr}"
    );
}

/// A run that did not start: one line that holds `part`, and the usage hint.
#[cfg(unix)]
fn not_started(found: &(i32, String, String), part: &str, what: &str) {
    let (status, stdout, stderr) = found;
    assert_eq!((*status, stdout.as_str()), (2, ""), "{what}: {stderr}");
    assert!(
        stderr.starts_with("SEMAPRAX single-file command: ") && stderr.contains(part),
        "{what}: {stderr}"
    );
    // The command line adds the hint that every usage error ends with. A built
    // program that refuses its own flags knows no `semaprax run`.
    let rest = stderr.lines().skip(1).collect::<Vec<_>>();
    let hinted = rest == ["hint: run `semaprax run --help` for usage"];
    let built = what.starts_with("native=true") || what == "built";
    assert!(hinted || built && rest.is_empty(), "{what}: {stderr}");
}

/// `--allow-write <dir>`: a single file writes below that directory and
/// nowhere else, on both engines with the same statuses (#3036).
#[cfg(unix)]
#[test]
fn a_file_is_written_only_below_the_directory_of_its_flag() {
    use std::os::unix::fs::symlink;

    let program = Program::new(FILES);
    let outside = Outside::of(&program);
    let root = &program.0;
    let read = |path: &Path| std::fs::read_to_string(path).unwrap();
    for &native in engines() {
        let what = format!("native={native}");
        let out = root.join("out");
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(out.join("sub")).unwrap();
        std::fs::write(outside.0.join("kept.txt"), "keep").unwrap();
        let _ = std::fs::remove_file(outside.0.join("y.txt"));
        symlink(&outside.0, out.join("link")).unwrap();
        symlink(outside.0.join("kept.txt"), out.join("file-link")).unwrap();
        std::fs::hard_link(outside.0.join("kept.txt"), out.join("hard")).unwrap();
        let run = |flags: &[&str], arguments: &[&str]| {
            let all = [flags, &["--"], arguments].concat();
            program.run(native, &all, b"")
        };
        let granted = &["--allow-write", "out"][..];

        // Without the flag the run does not start, and the refusal names it.
        not_started(
            &run(&[], &["new", "out/a.txt", "hi"]),
            "`--allow-write <dir>`",
            &what,
        );
        assert!(!out.join("a.txt").exists(), "{what}");
        not_started(
            &run(&["--allow-write", "absent"], &["new", "absent/a.txt", "hi"]),
            "cannot open the directory of `--allow-write absent`",
            &what,
        );

        // Create-new, its refusal of a name that exists, and a replacement.
        assert_eq!(
            run(granted, &["new", "out/a.txt", "hi"]),
            (0, "2\n".into(), String::new()),
            "{what}"
        );
        assert_eq!(read(&out.join("a.txt")), "hi", "{what}");
        refused_with(&run(granted, &["new", "out/a.txt", "other"]), 3, &what);
        assert_eq!(read(&out.join("a.txt")), "hi", "{what}");
        assert_eq!(
            run(
                &["--allow-write", "out/"],
                &["atomic", "out/sub/b.txt", "second"]
            ),
            (0, "6\n".into(), String::new()),
            "{what}"
        );
        assert_eq!(read(&out.join("sub/b.txt")), "second", "{what}");
        assert_eq!(
            run(granted, &["atomic", "out/a.txt", "third"]).0,
            0,
            "{what}"
        );
        assert_eq!(read(&out.join("a.txt")), "third", "{what}");

        // Every way out of the directory, for both writes.
        let absolute = outside.path("x.txt");
        for mode in ["new", "atomic"] {
            for (path, code) in [
                ("out/../escape.txt", 1),
                ("out/sub/../../escape.txt", 1),
                ("out/./x.txt", 1),
                ("out//x.txt", 1),
                ("out/", 1),
                ("out", 6),
                ("../escape.txt", 1),
                (absolute.as_str(), 1),
                ("escape.txt", 6),
                ("sub/x.txt", 6),
                ("out/link/x.txt", 7),
                ("out/absent/x.txt", 2),
                ("out/a.txt/x.txt", 7),
            ] {
                refused_with(
                    &run(granted, &[mode, path, "x"]),
                    code,
                    &format!("{what} {mode} {path}"),
                );
            }
        }
        for stray in [
            root.join("escape.txt"),
            root.join("out/x.txt"),
            outside.0.join("x.txt"),
        ] {
            assert!(!stray.exists(), "{what}: {}", stray.display());
        }
        // A link to a file outside is not written through, by either write.
        refused_with(&run(granted, &["new", "out/file-link", "x"]), 3, &what);
        refused_with(&run(granted, &["atomic", "out/file-link", "x"]), 7, &what);
        assert_eq!(read(&outside.0.join("kept.txt")), "keep", "{what}");
        // A second name of a file outside: the name is replaced, the file is not.
        refused_with(&run(granted, &["new", "out/hard", "x"]), 3, &what);
        assert_eq!(run(granted, &["atomic", "out/hard", "mine"]).0, 0, "{what}");
        assert_eq!(read(&out.join("hard")), "mine", "{what}");
        assert_eq!(read(&outside.0.join("kept.txt")), "keep", "{what}");
        // No temporary file of a replacement stays.
        let left: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with(".semaprax-atomic-"))
            .collect();
        assert!(left.is_empty(), "{what}: {left:?}");

        // The directory of a flag is the one its text names when the run
        // starts, links included: naming a link is naming its directory.
        assert_eq!(
            run(
                &["--allow-write", "out/link"],
                &["new", "out/link/y.txt", "there"]
            )
            .0,
            0,
            "{what}"
        );
        assert_eq!(read(&outside.0.join("y.txt")), "there", "{what}");
        // A directory to write in is not one to read outside the current one.
        let kept = outside.path("kept.txt");
        refused_with(
            &run(
                &["--allow-write", outside.0.to_str().unwrap()],
                &["read", &kept],
            ),
            1,
            &what,
        );
    }
}

/// What a flag does not give: `/`, `/dev` and `/proc` under any name, other
/// permission bits than those of the file that is replaced, and a grant read
/// out of the arguments that a caller passes on to a built program (#3036).
#[cfg(unix)]
#[test]
fn a_flag_gives_no_more_than_its_directory() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let program = Program::new(FILES);
    let outside = Outside::of(&program);
    let root = &program.0;
    let out = root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    symlink("/dev", root.join("devices")).unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    for &native in engines() {
        let what = format!("native={native}");
        let run = |arguments: &[&str]| program.run(native, arguments, b"secret");
        // Standard input and the environment have other names there.
        for directory in ["/", "//", "/dev", "/dev/", "/dev/fd", "devices", "/proc"] {
            if !Path::new(directory).is_dir() {
                continue;
            }
            for flag in ["--allow-read", "--allow-write"] {
                let flags = [flag, directory, "--allow-write", "out", "--"];
                let all = [&flags[..], &["read", "/dev/fd/0"]].concat();
                not_started(
                    &run(&all),
                    "which no flag grants",
                    &format!("{what} {flag} {directory}"),
                );
            }
        }
        // A replaced file keeps its permission bits, without the set-id bit.
        let kept = out.join("kept.txt");
        let _ = std::fs::remove_file(&kept);
        let _ = std::fs::remove_file(out.join("fresh.txt"));
        let _ = std::fs::remove_file(out.join("new.txt"));
        std::fs::write(&kept, "old").unwrap();
        std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(0o2754)).unwrap();
        let write =
            |mode: &str, path: &str| run(&["--allow-write", "out", "--", mode, path, "text"]).0;
        assert_eq!(write("atomic", "out/kept.txt"), 0, "{what}");
        assert_eq!(write("atomic", "out/fresh.txt"), 0, "{what}");
        assert_eq!(write("new", "out/new.txt"), 0, "{what}");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "text", "{what}");
        assert_eq!(
            [
                mode(&kept),
                mode(&out.join("fresh.txt")),
                mode(&out.join("new.txt"))
            ],
            [0o754, 0o600, 0o600],
            "{what}"
        );
    }

    // With `--json` a refusal is a record, as every failure before a run.
    let (status, stdout, stderr) =
        program.run(false, &["--json", "--", "new", "out/j.txt", "x"], b"");
    let said = format!("{stdout}{stderr}");
    assert_eq!(status, 2, "{said}");
    assert!(
        said.contains("SPX-F102")
            && said.contains("--allow-write")
            && !said.contains("SEMAPRAX single-file command: "),
        "{said}"
    );

    // A built program takes its flags first, and after a flag only `--`
    // begins its arguments: what a caller passes on is never a flag.
    if command_available("clang") {
        let binary = root.join("program");
        let built = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(root)
            .args(["build", "source.spx", "-o"])
            .arg(&binary)
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let run = |arguments: &[&str]| {
            let output = Command::new(&binary)
                .current_dir(root)
                .args(arguments)
                .stdin(Stdio::null())
                .output()
                .unwrap();
            (
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stdout).into_owned(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };
        let granted = ["--allow-write", "out"];
        let elsewhere = outside.0.to_str().unwrap();
        let there = outside.path("w.txt");
        for passed in [
            &["new", "out/w.txt", "x"][..],
            &["--allow-write", elsewhere, "new", &there, "x"],
        ] {
            let all = [&granted[..], passed].concat();
            not_started(&run(&all), "write `--` before the arguments", "built");
        }
        assert!(!out.join("w.txt").exists() && !outside.0.join("w.txt").exists());
        // After `--` an argument that reads as a flag is an argument.
        for name in ["out/w.txt", "out/--allow-write"] {
            let all = [&granted[..], &["--", "new", name, "x"]].concat();
            assert_eq!(run(&all), (0, "1\n".into(), String::new()), "{name}");
        }
        let all = [&granted[..], &["--", "new", "--allow-write", elsewhere]].concat();
        refused_with(&run(&all), 6, "built");
    }
}

/// `--allow-read <dir>`: a single file reads a path that begins with the
/// directory as the flag writes it; below the current directory nothing
/// changes, and the directory is not one to write in (#3036).
#[cfg(unix)]
#[test]
fn a_file_outside_is_read_only_below_the_directory_of_its_flag() {
    use std::os::unix::fs::symlink;

    let program = Program::new(FILES);
    let outside = Outside::of(&program);
    let root = &program.0;
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::create_dir_all(outside.0.join("sub")).unwrap();
    std::fs::write(root.join("local.txt"), "local").unwrap();
    std::fs::write(root.join("secret.txt"), "secret").unwrap();
    std::fs::write(outside.0.join("notes.txt"), "notes").unwrap();
    std::fs::write(outside.0.join("sub/deep.txt"), "deep").unwrap();
    symlink(root.join("secret.txt"), outside.0.join("link.txt")).unwrap();
    symlink(root, outside.0.join("back")).unwrap();
    std::fs::hard_link(root.join("secret.txt"), outside.0.join("hard.txt")).unwrap();
    let directory = outside.0.to_str().unwrap();
    let notes = outside.path("notes.txt");
    for &native in engines() {
        let what = format!("native={native}");
        let run = |flags: &[&str], arguments: &[&str]| {
            let all = [flags, &["--allow-write", "out", "--"], arguments].concat();
            program.run(native, &all, b"")
        };
        let granted = &["--allow-read", directory][..];
        let printed = |text: &str| (0, format!("{text}\n"), String::new());

        refused_with(&run(&[], &["read", &notes]), 1, &what);
        assert_eq!(run(&[], &["status", &notes]).0, 1, "{what}");
        assert_eq!(run(granted, &["read", &notes]), printed("notes"), "{what}");
        assert_eq!(run(granted, &["status", &notes]).0, 0, "{what}");
        assert_eq!(
            run(granted, &["read", &outside.path("sub/deep.txt")]),
            printed("deep"),
            "{what}"
        );
        assert_eq!(
            run(granted, &["read", "local.txt"]),
            printed("local"),
            "{what}"
        );
        // The flag with a `/` at its end names the same directory.
        let slashed = format!("{directory}/");
        assert_eq!(
            run(&["--allow-read", &slashed], &["read", &notes]),
            printed("notes"),
            "{what}"
        );

        for (path, code) in [
            (
                format!(
                    "{directory}/../{}",
                    root.file_name().unwrap().to_str().unwrap()
                ),
                1,
            ),
            (format!("{directory}/sub/../../x"), 1),
            (format!("{directory}/./notes.txt"), 1),
            (format!("{directory}//notes.txt"), 1),
            (format!("{directory}/"), 1),
            (directory.to_owned(), 1),
            (format!("{directory}-other/notes.txt"), 1),
            ("/etc/hosts".to_owned(), 1),
            (outside.path("link.txt"), 7),
            (outside.path("back/secret.txt"), 7),
            (outside.path("absent.txt"), 2),
            (outside.path("sub"), 7),
        ] {
            refused_with(
                &run(granted, &["read", &path]),
                code,
                &format!("{what} {path}"),
            );
            assert_eq!(
                run(granted, &["status", &path]).0,
                code as i32,
                "{what} status {path}"
            );
        }
        // A second name of a file elsewhere is a file of the directory: it is
        // read. Whoever may write in the directory decides what it holds.
        assert_eq!(
            run(granted, &["read", &outside.path("hard.txt")]),
            printed("secret"),
            "{what}"
        );
        // The directory is one to read, not one to write in.
        for mode in ["new", "atomic"] {
            refused_with(
                &run(granted, &[mode, &outside.path("w.txt"), "x"]),
                1,
                &what,
            );
            refused_with(&run(granted, &[mode, &notes, "x"]), 1, &what);
        }
        assert!(!outside.0.join("w.txt").exists(), "{what}");
        assert_eq!(
            std::fs::read_to_string(outside.0.join("notes.txt")).unwrap(),
            "notes",
            "{what}"
        );
    }
}

/// `--allow-env NAME`: the program sees that variable and no other, and a
/// flag never adds a permit (#3036). Before the flags, `run` refused such a
/// file with `SPX-F102` and `SPX-B103`.
#[cfg(unix)]
#[test]
fn a_variable_is_read_only_when_its_flag_names_it() {
    let program = Program::new(VARIABLES);
    let files = Program::new(FILES);
    std::fs::create_dir_all(files.0.join("out")).unwrap();
    let variables = &[("SPX_GRANTED", "yes"), ("SPX_OTHER", "secret")][..];
    for &native in engines() {
        let what = format!("native={native}");
        let run = |arguments: &[&str]| program.run_with(native, arguments, b"", variables);
        let printed = |text: &str| (0, format!("{text}\n"), String::new());

        not_started(&run(&[]), "`--allow-env NAME`", &what);
        assert_eq!(
            run(&["--allow-env", "SPX_GRANTED"]),
            printed("yes none 1"),
            "{what}"
        );
        assert_eq!(
            run(&["--allow-env", "SPX_ABSENT"]),
            printed("none none 0"),
            "{what}"
        );
        assert_eq!(
            run(&[
                "--allow-env",
                "SPX_OTHER",
                "--allow-env",
                "SPX_GRANTED",
                "--allow-env",
                "SPX_OTHER"
            ]),
            printed("yes secret 2"),
            "{what}"
        );
        not_started(
            &run(&["--allow-env", "SPX_GRANTED=x"]),
            "does not name one variable",
            &what,
        );
        // A flag whose permit the module lacks is refused: it never adds one.
        not_started(
            &run(&["--allow-env", "SPX_GRANTED", "--allow-write", "."]),
            "`--allow-write` is given, and the module does not permit `fs.write`",
            &what,
        );
        not_started(
            &run(&["--allow-env", "SPX_GRANTED", "--allow-read", "."]),
            "`--allow-read` is given, and the module does not permit `fs.read`",
            &what,
        );
        not_started(
            &files.run_with(
                native,
                &[
                    "--allow-write",
                    "out",
                    "--allow-env",
                    "HOME",
                    "--",
                    "new",
                    "out/a",
                    "x",
                ],
                b"",
                variables,
            ),
            "`--allow-env` is given, and the module does not permit `process.environment.read`",
            &what,
        );
        assert!(!files.0.join("out/a").exists(), "{what}");
    }
}

/// Arguments stay available beside both grants. Flag-shaped arguments after
/// the separator must never add a variable to the snapshot (#3036).
#[cfg(unix)]
#[test]
fn arguments_and_grants_stay_separate_in_a_single_command() {
    let source = r#"module g.report;

permit { fs.write, process.args.read, process.environment.read, process.stdout.write }

@id("g.main")
fn main() -> i64 {
    let name = string_from_str(arg_utf8(0usize));
    let text = env_get_or("SPX_GRANTED", "none");
    let path = str_as_bytes(string_as_str(name));
    let data = str_as_bytes(string_as_str(text));
    let written = file_write_new(path, byte_len(path), data, byte_len(data));
    println("{}", written);
    println(env_get_or("SPX_OTHER", "none"));
    0
}
"#;
    for &native in engines() {
        let program = Program::new(source);
        std::fs::create_dir(program.0.join("out")).unwrap();
        let file = program.0.join("out/report");
        let what = format!("native={native}");
        let run = |flags: &[&str]| {
            let args = [flags, &["--", "out/report", "--allow-env", "SPX_OTHER"]].concat();
            program.run_with(
                native,
                &args,
                b"",
                &[("SPX_GRANTED", "yes"), ("SPX_OTHER", "hidden")],
            )
        };
        not_started(&run(&["--allow-write", "out"]), "`--allow-env NAME`", &what);
        not_started(
            &run(&["--allow-env", "SPX_GRANTED"]),
            "`--allow-write <dir>`",
            &what,
        );
        assert!(!file.exists(), "{what}");
        assert_eq!(
            run(&["--allow-write", "out", "--allow-env", "SPX_GRANTED"]),
            (0, "3\nnone\n".into(), String::new()),
            "{what}"
        );
        assert_eq!(std::fs::read_to_string(file).unwrap(), "yes", "{what}");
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

const READ_FILES: &str = r#"module repro.files;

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
    let program = Program::new(READ_FILES);
    std::fs::write(program.0.join("present.txt"), "hello\n").unwrap();
    std::fs::create_dir(program.0.join("dir")).unwrap();
    std::fs::write(program.0.join("big.txt"), vec![b'x'; 1_048_577]).unwrap();
    for &native in engines() {
        assert_eq!(
            program.run(native, &[], b""),
            if cfg!(windows) {
                (
                    46,
                    "6\n6\n6\n6\n6\nfallback\nfallback\n".to_owned(),
                    String::new(),
                )
            } else {
                (
                    42,
                    "0\n2\n1\n7\n4\nhello\nfallback\n".to_owned(),
                    String::new(),
                )
            },
            "native={native}"
        );
    }
    // The answer is a value under the same authority as the read: without
    // the lines the refusal names `fs.read`, and nothing is implied.
    let bare = READ_FILES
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
            if cfg!(windows) {
                (212, String::new(), String::new())
            } else {
                (21, String::new(), String::new())
            },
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
    let text = "aZ-9".repeat(10_000);
    let printed = (0, format!("{}\n", text.to_uppercase()), String::new());
    let piped = Program::new(UPPER);
    let lower = Program::new(&UPPER.replace("string_to_upper", "string_to_lower"));
    let lowercase = (0, format!("{}\n", text.to_ascii_lowercase()), String::new());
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
        assert_eq!(lower.run(native, &[], text.as_bytes()), lowercase);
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
/// that streams it is refused where `main` reaches it. The advice names the
/// form that reads standard input, not the one for files. A native build
/// leaves such a function out where nothing reaches it (#3051), so `main`
/// calls it here.
#[test]
fn a_single_file_that_streams_standard_input_is_told_of_stdin_read() {
    let source = "module app.stream;\n\npermit { process.stdin.read }\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdin.read }\n{\n    command()\n}\n\n@id(\"app.command\")\nfn command() -> i64\n    uses { process.stdin.read }\n{\n    let mut reader = stdin_stream_open();\n    while !stdin_stream_eof(reader) {\n        reader = stdin_stream_next(reader);\n        0\n    }\n    0\n}\n";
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
        if cfg!(windows) {
            let (code, out, error) = program.run(native, &[], b"");
            assert_eq!((code, out.as_str()), (1, ""), "{error}");
            assert!(error.contains("file access denied"), "{error}");
            continue;
        }
        assert_eq!(
            program.run(native, &[], b""),
            (2, "hello\nhello\n".to_owned(), String::new()),
            "native={native}"
        );
    }
}

#[cfg(unix)]
#[test]
fn single_file_https_get_requires_a_host_and_replays_without_network() {
    // The fixture is the only provider, including for every refusal.
    let source = r#"module example.get;
permit { network.http, process.stdout.write }
@id("example.main")
fn main() -> i64 uses { network.http, process.stdout.write } {
    let url = [104u8, 116u8, 116u8, 112u8, 115u8, 58u8, 47u8, 47u8, 101u8, 120u8, 97u8, 109u8, 112u8, 108u8, 101u8, 46u8, 116u8, 101u8, 115u8, 116u8, 47u8, 100u8, 97u8, 116u8, 97u8];
    let response = https_get(array_as_slice(url), 1024usize);
    let count = stdout_append(bytes_as_slice(response));
    if count == 46usize { 7 } else { 8 }
}
"#;
    let program = Program::new(source);
    let post = Program::new(&source.replace(
        "let response = https_get(array_as_slice(url), 1024usize);",
        "let body = [111u8, 107u8]; let response = https_post(array_as_slice(url), array_as_slice(body), 1024usize);",
    ));
    let path = Path::new("source.spx");
    let parsed = semaprax::check(source, path).unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    let again = semaprax::check(&canonical, path).unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    assert_eq!(
        semaprax::graph::to_json(&parsed).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
    let response = "HTTP/1.1 200 semaprax\r\ncontent-length: 2\r\n\r\nok";
    let fixture = |name: &str, response: &str| {
        let doc = serde_json::json!({
            "schema": "semaprax.network-fixture.v3", "connections": [],
            "https": [{"url": "https://example.test/data", "response": response}]
        });
        std::fs::write(program.0.join(name), doc.to_string()).unwrap();
    };
    fixture("get.json", response);
    std::fs::copy(program.0.join("get.json"), post.0.join("get.json")).unwrap();
    fixture(
        "redirect.json",
        "HTTP/1.1 302 Found\r\nlocation: https://other.test/\r\n\r\n",
    );
    fixture(
        "redirect10.json",
        "HTTP/1.0 302 Found\r\nlocation: https://other.test/\r\n\r\n",
    );
    for &native in engines() {
        let missing = program.run(native, &[], b"");
        assert_eq!(missing.0, 2, "{missing:?}");
        assert!(missing.2.contains("--allow-https"), "{missing:?}");
        assert!(!missing.2.contains("--native"), "{missing:?}");
        let run = |host, file| {
            program.run(
                native,
                &["--allow-https", host, "--https-fixture", file],
                b"",
            )
        };
        assert_eq!(
            run("EXAMPLE.test:443", "get.json"),
            (7, response.to_owned(), String::new())
        );
        for denied in [
            run("example.test:444", "get.json"),
            run("example.test", "redirect.json"),
            run("example.test", "redirect10.json"),
        ] {
            assert_eq!(denied.0, 1, "{denied:?}");
            assert!(
                denied.1.is_empty() && denied.2.contains("semaprax.http.v1"),
                "{denied:?}"
            );
        }
        let refused = post.run(
            native,
            &[
                "--allow-https",
                "example.test",
                "--https-fixture",
                "get.json",
            ],
            b"",
        );
        assert!(
            refused.0 != 0 && refused.2.contains("SPX-T273"),
            "{refused:?}"
        );
        let malformed = run("*.test", "get.json");
        assert_eq!(malformed.0, 2, "{malformed:?}");
        let no_host = program.run(native, &["--https-fixture", "get.json"], b"");
        assert_eq!(no_host.0, 2, "{no_host:?}");
    }
}

#[cfg(unix)]
#[test]
fn recorded_https_requires_a_fixture_before_main_runs() {
    let url = "https://recording.invalid/data";
    let bytes = url
        .bytes()
        .map(|b| format!("{b}u8"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = r#"module example.recorded;
permit { network.http, network.http.recorded, process.stdout.write }
@id("example.main")
fn main() -> i64 uses { network.http, network.http.recorded, process.stdout.write } {
    let prefix = [62u8];
    let started = stdout_append(array_as_slice(prefix));
    let url = [URL_BYTES];
    let response = https_get(array_as_slice(url), 1024usize);
    let count = stdout_append(bytes_as_slice(response));
    if started == 1usize && count == 46usize { 7 } else { 8 }
}
"#
    .replace("URL_BYTES", &bytes);
    let program = Program::new(&source);
    let response = "HTTP/1.1 200 semaprax\r\ncontent-length: 2\r\n\r\nok";
    let fixture = serde_json::json!({
        "schema": "semaprax.network-fixture.v3", "connections": [],
        "https": [{"url": url, "response": response}]
    });
    std::fs::write(program.0.join("get.json"), fixture.to_string()).unwrap();
    for &native in engines() {
        let granted = ["--allow-https", "recording.invalid"];
        let run = program.run(
            native,
            &[
                "--allow-https",
                "recording.invalid",
                "--https-fixture",
                "get.json",
            ],
            b"",
        );
        assert_eq!(
            run,
            (7, format!(">{response}"), String::new()),
            "native={native}"
        );
        let denied = program.run(native, &granted, b"");
        assert_eq!(denied.0, 2, "{denied:?}");
        assert!(denied.1.is_empty(), "{denied:?}");
        assert!(denied.2.contains("SPX-E164"), "{denied:?}");
        let ungranted = program.run(native, &["--https-fixture", "get.json"], b"");
        assert_eq!(ungranted.0, 2, "{ungranted:?}");
        assert!(ungranted.1.is_empty(), "{ungranted:?}");
    }
}
