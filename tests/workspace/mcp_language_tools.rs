//! The teaching, checking, running and testing tools over real MCP stdio.
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const NEW_TOOLS: [&str; 6] = [
    "language_help",
    "library_help",
    "check_source",
    "run_source",
    "check_project",
    "test_project",
];
const EDIT_TOOLS: [&str; 3] = [
    "workspace__status_brief",
    "workspace__refresh_edits_brief",
    "workspace__refresh_receipt",
];
const GOOD: &str =
    "module app;\n@id(\"app.main\")\nfn main() -> i64 { let mut n: i64 = 0; while n < 41 { n = n + 1; } n + 1 }\n";

fn semaprax() -> Command {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
}

/// A canonical root: the loader refuses a path that goes through a link.
fn project(directory: &TempDir) -> std::path::PathBuf {
    let root = std::fs::canonicalize(directory.path())
        .unwrap()
        .join("demo");
    let made = semaprax().arg("new").arg(&root).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    root
}

struct Session {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next: u64,
    initialized: Value,
}

impl Session {
    fn start(command: &mut Command, capabilities: Value) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut session = Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            next: 0,
            initialized: Value::Null,
        };
        session.initialized = session.ask(
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":capabilities,"clientInfo":{"name":"test","version":"1"}}),
        );
        session.write(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n");
        session
    }

    fn alias(root: &Path) -> Self {
        Self::start(semaprax().arg("mcp").arg(root), json!({}))
    }

    fn write(&mut self, bytes: &[u8]) {
        let input = self.input.as_mut().unwrap();
        input.write_all(bytes).unwrap();
        input.flush().unwrap();
    }

    fn raw(&mut self, bytes: &[u8]) -> Value {
        self.write(bytes);
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let mut frame =
            json!({"jsonrpc":"2.0","id":self.next,"method":method,"params":params}).to_string();
        frame.push('\n');
        let answer = self.raw(frame.as_bytes());
        assert_eq!(answer["id"], self.next, "{answer}");
        answer
    }

    fn call(&mut self, name: &str, arguments: Value) -> (bool, String) {
        let answer = self.ask("tools/call", json!({"name":name,"arguments":arguments}));
        let result = &answer["result"];
        assert_eq!(result["content"].as_array().unwrap().len(), 1, "{answer}");
        (
            result["isError"].as_bool().unwrap(),
            result["content"][0]["text"].as_str().unwrap().to_owned(),
        )
    }

    fn succeeds(&mut self, name: &str, arguments: Value) -> String {
        let (is_error, text) = self.call(name, arguments);
        assert!(!is_error, "{name}: {text}");
        text
    }

    fn fails(&mut self, name: &str, arguments: Value) -> String {
        let (is_error, text) = self.call(name, arguments);
        assert!(is_error, "{name}: {text}");
        text
    }

    fn stop(mut self) {
        drop(self.input.take());
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
    }
}

fn names(listed: &Value) -> Vec<&str> {
    listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

#[test]
fn language_tools_are_listed_first_small_and_read_only() {
    let directory = TempDir::new("mcp-language-list");
    let root = project(&directory);
    let mut brief = Session::alias(&root);
    let mut alias = Session::start(
        semaprax().arg("mcp").arg(&root).arg("--all-tools"),
        json!({}),
    );
    let mut service = Session::start(semaprax().arg("service").arg(&root).arg("--mcp"), json!({}));
    // `mcp` without a root serves the current directory.
    let mut here = Session::start(semaprax().arg("mcp").current_dir(&root), json!({}));
    let listed = alias.ask("tools/list", json!({}));
    assert_eq!(listed, service.ask("tools/list", json!({})));
    let short = brief.ask("tools/list", json!({}));
    assert_eq!(short, here.ask("tools/list", json!({})));
    let instructions = alias.initialized["result"]["instructions"]
        .as_str()
        .unwrap();
    assert!(instructions.contains("language_help"), "{instructions}");

    assert_eq!(names(&listed).len(), 28);
    assert_eq!(names(&listed)[..6], NEW_TOOLS);
    assert_eq!(names(&short), [&NEW_TOOLS[..], &EDIT_TOOLS].concat());
    // Both catalogues describe a tool in the same words.
    for tool in short["result"]["tools"].as_array().unwrap() {
        assert!(listed["result"]["tools"].as_array().unwrap().contains(tool));
    }
    let bytes = short.to_string().len();
    assert!(bytes <= 3100, "{bytes}");
    // A tool that is not listed cannot be called by name, and every listed
    // tool can.
    for name in names(&listed) {
        let answer = brief.ask("tools/call", json!({"name":name}));
        if names(&short).contains(&name) {
            assert!(answer["result"]["isError"].is_boolean(), "{answer}");
        } else {
            assert_eq!(answer["error"]["code"], -32602, "{answer}");
        }
    }
    alias.succeeds("workspace__status", json!({}));
    service.succeeds("workspace__status", json!({}));
    let new = &listed["result"]["tools"].as_array().unwrap()[..6];
    for tool in new {
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
    // Every client pays for this text in each session.
    let bytes: usize = new.iter().map(|tool| tool.to_string().len()).sum();
    assert!(bytes <= 1800, "{bytes}");
    brief.stop();
    alias.stop();
    service.stop();
    here.stop();

    // An edit-only session neither lists nor runs the new tools.
    let mut edits = Session::start(
        semaprax().arg("mcp").arg(&root),
        json!({"experimental":{"semaprax.edit-tools.v1":{"only":true}}}),
    );
    assert_eq!(names(&edits.ask("tools/list", json!({}))), EDIT_TOOLS);
    let refused = edits.ask("tools/call", json!({"name":"check_project"}));
    assert_eq!(refused["error"]["code"], -32602);
    edits.stop();
}

#[test]
fn sources_are_checked_and_run_without_effects_and_within_budgets() {
    let directory = TempDir::new("mcp-language-source");
    let root = project(&directory);
    let mut session = Session::alias(&root);

    assert_eq!(
        session.succeeds("check_source", json!({"source":GOOD})),
        "verified\n"
    );
    let bad = "module app;\n@id(\"app.main\")\nfn main() -> i64 { let x: bool = 3; y }\n";
    let rows = session.fails("check_source", json!({"source":bad}));
    assert!(rows.contains("error[SPX-T232]: "), "{rows}");
    assert!(rows.contains(" at source.spx:3:"), "{rows}");
    // The rows are the ones `check` prints for the same file.
    let file = root.join("source.spx");
    std::fs::write(&file, bad).unwrap();
    let cli = semaprax()
        .args(["check", "source.spx"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(rows, String::from_utf8(cli.stderr).unwrap());
    std::fs::remove_file(&file).unwrap();
    let detail = session.fails("check_source", json!({"source":bad,"type_detail":true}));
    assert!(
        detail.contains("expectation chain:\n    1. initializer of `let x: bool`"),
        "{detail}"
    );
    assert_eq!(
        session.fails("check_source", json!({"source":bad,"type_detail":1})),
        "type_detail must be a boolean"
    );
    let core = root.join("src/core.spx");
    let good = std::fs::read_to_string(&core).unwrap();
    let wrong = "\n@id(\"demo.wrong\")\nfn wrong() -> i64\n{\n    let n: bool = 1;\n    0\n}\n";
    std::fs::write(&core, good.clone() + wrong).unwrap();
    let detail = session.fails("check_project", json!({"type_detail":true}));
    assert!(
        detail.contains("expectation chain:\n    1. initializer of `let n: bool`"),
        "{detail}"
    );
    std::fs::write(&core, good).unwrap();
    let help = session.fails(
        "check_source",
        json!({"source":"module app;\nfn main() -> i64 { missing(1) }\n"}),
    );
    assert!(help.contains("\n  help: "), "{help}");

    assert_eq!(
        session.succeeds("run_source", json!({"source":GOOD})),
        "returned 42"
    );
    assert_eq!(session.fails("run_source", json!({"source":bad})), rows);
    let text = session.fails("run_source", json!({"source":GOOD,"max_steps":10}));
    assert!(text.contains("step budget of 10 exhausted"), "{text}");
    let text = session.fails(
        "run_source",
        json!({"source":"module app;\n@id(\"app.main\")\nfn main() -> i64 { let zero: i64 = 0; 1 / zero }\n"}),
    );
    assert!(text.contains("division by zero"), "{text}");
    let effect = "module app;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64 uses { process.stdout.write } { let text: string = \"hi\"; let view = string_as_str(text); let written = stdout_write(str_as_bytes(view)); 0 }\n";
    assert!(session
        .succeeds("check_source", json!({"source":effect}))
        .starts_with("verified\n"));
    let text = session.fails("run_source", json!({"source":effect}));
    assert!(text.contains("process.stdout.write"), "{text}");
    assert!(text.contains("effect-free"), "{text}");

    // Doubling a text passes any step budget long before it fits in memory.
    let mut doubling = "module app;\n@id(\"app.twice\")\nfn twice(s: borrow str) -> string { string_concat(string_from_str(s), string_from_str(s)) }\n@id(\"app.main\")\nfn main() -> i64 {\n  let s0: string = \"abcdefgh\";\n".to_owned();
    for step in 1..=40 {
        doubling.push_str(&format!(
            "  let s{step}: string = twice(string_as_str(s{}));\n",
            step - 1
        ));
    }
    doubling.push_str("  str_len_bytes(string_as_str(s40)) as i64\n}\n");
    let text = session.fails("run_source", json!({"source":doubling}));
    assert!(text.contains("error[SPX-F104]"), "{text}");

    // Refused arguments are tool errors, so a model can correct its call.
    let long = format!("// {}\n{GOOD}", "x".repeat(256 << 10));
    for name in ["check_source", "run_source"] {
        let text = session.fails(name, json!({"source":long.as_str()}));
        assert_eq!(text, "source exceeds 262144 bytes");
        assert_eq!(session.fails(name, json!({})), "source must be a string");
    }
    for arguments in [
        json!({"source":GOOD,"max_steps":0}),
        json!({"source":GOOD,"max_steps":20_000_001}),
        json!({"source":GOOD,"max_steps":"9"}),
        json!({"source":GOOD,"max_bytes":0}),
        json!({"source":GOOD,"max_bytes":67_108_865}),
        json!({"source":GOOD,"path":"/etc/hosts"}),
    ] {
        session.fails("run_source", arguments);
    }

    // Malformed requests keep the protocol's own errors and the session.
    for (frame, code) in [
        ("{", -32700),
        ("[]", -32600),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"check_source","arguments":[]}}"#,
            -32602,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"exec","arguments":{}}}"#,
            -32602,
        ),
        (r#"{"jsonrpc":"2.0","id":1,"method":"tools/run"}"#, -32601),
    ] {
        let answer = session.raw(format!("{frame}\n").as_bytes());
        assert_eq!(answer["error"]["code"], code, "{frame}");
    }
    session.succeeds("check_source", json!({"source":GOOD}));
    session.stop();
}

/// A debug server ends with a failure when a call leaves a location behind.
#[test]
fn a_long_session_keeps_no_related_location_between_calls() {
    let directory = TempDir::new("mcp-related-locations");
    let root = project(&directory);
    let mut session = Session::alias(&root);
    let source = |value: &str| {
        format!("module app;\n@id(\"app.main\")\nfn main() -> i64 {{\n  let total: i64 =\n    {value};\n  total\n}}\n")
    };
    let expected = "error[SPX-T232]: declared binding type `i64` does not accept value type `bool` at source.spx:5:5\n  related: 4:7 `total` is declared here\n";
    for _ in 0..100 {
        for tool in ["check_source", "run_source"] {
            assert_eq!(
                session.fails(tool, json!({"source":source("false")})),
                expected
            );
        }
        assert_eq!(
            session.succeeds("check_source", json!({"source":source("7")})),
            "verified\n"
        );
    }

    // The same for a Project on disk, read again for every call.
    let core = root.join("src/core.spx");
    let good = std::fs::read_to_string(&core).unwrap();
    let bad = format!("{good}\n@id(\"demo.wrong\")\nfn wrong() -> i64\n{{\n    let mut n = 0;\n    n = false;\n    n\n}}\n");
    for _ in 0..10 {
        std::fs::write(&core, &bad).unwrap();
        let rows = session.fails("check_project", json!({}));
        assert_eq!(rows.matches("\n  related: ").count(), 1, "{rows}");
        assert!(!rows.contains("expectation chain:"), "{rows}");
        assert!(rows.contains(" `n` is declared here\n"), "{rows}");
        std::fs::write(&core, &good).unwrap();
        session.succeeds("check_project", json!({}));
    }
    session.stop();
}

#[test]
fn help_topics_are_found_by_name_and_bounded() {
    let directory = TempDir::new("mcp-language-help");
    let root = project(&directory);
    let mut session = Session::alias(&root);
    for (tool, arguments, cli) in [
        ("language_help", json!({}), &["language"][..]),
        (
            "language_help",
            json!({"topic":"lists"}),
            &["language", "lists"],
        ),
        (
            "language_help",
            json!({"topic":"codes"}),
            &["diagnostic", "codes"],
        ),
        (
            "language_help",
            json!({"topic":"SPX-T232"}),
            &["diagnostic", "SPX-T232"],
        ),
        ("library_help", json!({}), &["library"]),
        (
            "library_help",
            json!({"query":"std.num"}),
            &["library", "std.num"],
        ),
        (
            "library_help",
            json!({"query":"find:strings+has:0"}),
            &["library", "find:strings+has:0"],
        ),
    ] {
        let expected = semaprax().arg("help").args(cli).output().unwrap();
        assert!(expected.status.success(), "{cli:?}");
        assert_eq!(
            session.succeeds(tool, arguments),
            String::from_utf8(expected.stdout).unwrap()
        );
    }

    let cut = session.succeeds("language_help", json!({"topic":"all","max_bytes":1000}));
    assert!(
        cut.len() <= 1000 && cut.contains("bytes exceed 1000"),
        "{cut}"
    );
    let text = session.succeeds("language_help", json!({"topic":"all"}));
    assert!(text.len() <= 16 << 10, "{}", text.len());

    let text = session.fails("language_help", json!({"topic":"pointers"}));
    assert!(text.contains("control-flow"), "{text}");
    session.fails("language_help", json!({"topic":"SPX-NONE"}));
    session.fails("language_help", json!({"topic":"x".repeat(257)}));
    session.fails("language_help", json!({"topic":7}));
    session.fails("library_help", json!({"query":"no.such.module"}));
    session.fails("library_help", json!({"max_bytes":255}));
    session.stop();
}

fn tree(root: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                files.push((path, bytes));
            }
        }
    }
    files.sort();
    files
}

/// A new session on `root` refuses to load the project, whatever asks for it.
fn refuses_to_open(root: &Path, secret: &str) {
    let mut session = Session::alias(root);
    for name in ["workspace__status_brief", "check_project", "test_project"] {
        let text = session.fails(name, json!({}));
        assert!(text.contains("error[SPX-"), "{text}");
        assert!(!text.contains(secret), "{text}");
    }
    session.succeeds("check_source", json!({"source":GOOD}));
    session.stop();
}

#[test]
fn a_directory_without_a_project_is_served_until_one_appears() {
    let directory = TempDir::new("mcp-language-empty");
    let made = project(&directory);
    let root = made.parent().unwrap().join("later");
    std::fs::create_dir(&root).unwrap();
    let mut session = Session::start(semaprax().arg("mcp").current_dir(&root), json!({}));
    session.succeeds("language_help", json!({}));
    session.succeeds("library_help", json!({}));
    session.succeeds("check_source", json!({"source":GOOD}));
    session.succeeds("run_source", json!({"source":GOOD}));
    for name in ["check_project", "test_project", "workspace__status_brief"] {
        let text = session.fails(name, json!({}));
        assert!(text.contains("holds no `semaprax.toml`"), "{text}");
    }
    assert!(tree(&root).is_empty());
    let refused = semaprax()
        .arg("service")
        .arg(&root)
        .arg("--mcp")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!refused.status.success() && refused.stdout.is_empty());

    for (path, bytes) in tree(&made) {
        let copy = root.join(path.strip_prefix(&made).unwrap());
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(copy, bytes).unwrap();
    }
    session.succeeds("check_project", json!({}));
    session.succeeds("test_project", json!({}));
    session.succeeds("workspace__status_brief", json!({}));
    session.stop();
}

/// Only the class of the receiver tells that `nest.size()` is refused in a loop.
#[test]
fn a_loop_method_is_refused_by_its_receiver_class_on_every_tool() {
    let mixed = include_str!("../language/receiver_class.spx.txt");
    let directory = TempDir::new("mcp-language-receiver");
    let root = project(&directory);
    let core = root.join("src/core.spx");
    let text = format!("{}{mixed}", std::fs::read_to_string(&core).unwrap());
    let program = semaprax::parse(&text, "core.spx").unwrap();
    std::fs::write(&core, semaprax::format::canonical(&program)).unwrap();
    let source = format!("module app;\n{mixed}@id(\"app.main\")\nfn main() -> i64 {{ sum() }}\n");
    let mut session = Session::alias(&root);
    for (tool, arguments) in [
        ("check_source", json!({"source":source})),
        ("run_source", json!({"source":source})),
        ("check_project", json!({})),
        ("test_project", json!({})),
    ] {
        let rows = session.fails(tool, arguments);
        for part in ["SPX-T252", "receiver class `Nest`"] {
            assert!(rows.contains(part), "{tool}: {rows}");
        }
    }
    session.stop();
}

#[test]
fn a_broken_project_opens_once_it_checks_and_then_stays_open() {
    let directory = TempDir::new("mcp-language-broken");
    let root = project(&directory);
    let core = root.join("src/core.spx");
    let saved = std::fs::read_to_string(&core).unwrap();
    let broken = format!("{saved}\n@id(\"demo.broken\")\nfn broken() -> bool {{ 3 }}\n");
    std::fs::write(&core, &broken).unwrap();
    let edit_only = json!({"experimental":{"semaprax.edit-tools.v1":{"only":true}}});
    let mut session = Session::alias(&root);
    let mut edits = Session::start(semaprax().arg("mcp").arg(&root), edit_only);

    session.succeeds("run_source", json!({"source":GOOD}));
    let rows = session.fails("check_project", json!({}));
    let text = session.fails("workspace__status_brief", json!({}));
    assert!(text.contains("core.spx") && text.ends_with(&rows), "{text}");
    assert_eq!(names(&edits.ask("tools/list", json!({}))).len(), 3);
    assert_eq!(edits.fails("workspace__status_brief", json!({})), text);
    for name in ["check_project", "check_source", "workspace__status"] {
        let refused = edits.ask("tools/call", json!({"name":name}));
        assert_eq!(refused["error"]["code"], -32602, "{name}");
    }

    std::fs::write(&core, &saved).unwrap();
    let opened = session.succeeds("workspace__status_brief", json!({}));
    assert_eq!(edits.succeeds("workspace__status_brief", json!({})), opened);
    // The open workspace keeps its snapshot; only the project tools read again.
    std::fs::write(&core, &broken).unwrap();
    assert_eq!(
        session.succeeds("workspace__status_brief", json!({})),
        opened
    );
    session.fails("check_project", json!({}));
    session.stop();
    edits.stop();
}

#[test]
fn project_tools_follow_the_disk_and_never_leave_the_root() {
    let directory = TempDir::new("mcp-language-project");
    let root = project(&directory);
    let mut session = Session::alias(&root);
    let before = tree(&root);
    assert_eq!(
        session.succeeds("check_project", json!({})),
        "verified project demo"
    );
    assert!(session
        .succeeds("test_project", json!({}))
        .contains("project tests passed"));
    assert_eq!(tree(&root), before, "the tools wrote below the root");

    // No argument selects a path.
    for arguments in [
        json!({"path":"../other"}),
        json!({"root":"/"}),
        json!({"manifest":"../semaprax.toml"}),
    ] {
        assert_eq!(
            session.fails("check_project", arguments.clone()),
            "check_project accepts only type_detail"
        );
        assert_eq!(
            session.fails("test_project", arguments),
            "test_project accepts only max_steps"
        );
    }
    let text = session.fails("test_project", json!({"max_steps":1}));
    assert!(text.contains("step budget exhausted"), "{text}");

    // Both tools read the files again, so an edit after startup is seen.
    let core = root.join("src/core.spx");
    let saved = std::fs::read_to_string(&core).unwrap();
    std::fs::write(
        &core,
        format!("{saved}\n@id(\"demo.broken\")\nfn broken() -> bool {{ 3 }}\n"),
    )
    .unwrap();
    for name in ["check_project", "test_project"] {
        let text = session.fails(name, json!({}));
        assert!(text.contains("error[SPX-"), "{text}");
        assert!(text.contains("core.spx"), "{text}");
    }
    std::fs::write(&core, &saved).unwrap();

    // A manifest that names a file outside the root is refused unread.
    let secret = "outside_secret_marker";
    let outside = root.parent().unwrap().join("outside.spx");
    std::fs::write(&outside, format!("module {secret};\n")).unwrap();
    let manifest = root.join("semaprax.toml");
    let listed = std::fs::read_to_string(&manifest).unwrap();
    assert!(listed.contains("src/core.spx"));
    for escape in ["../outside.spx".to_owned(), outside.display().to_string()] {
        std::fs::write(&manifest, listed.replace("src/core.spx", &escape)).unwrap();
        for name in ["check_project", "test_project"] {
            let text = session.fails(name, json!({}));
            assert!(!text.contains(secret), "{text}");
        }
        refuses_to_open(&root, secret);
    }
    std::fs::write(&manifest, &listed).unwrap();
    session.succeeds("check_project", json!({}));

    // Links do not leave the root either: a source file, then its directory.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        std::fs::remove_file(&core).unwrap();
        symlink(&outside, &core).unwrap();
        let text = session.fails("check_project", json!({}));
        assert!(!text.contains(secret), "{text}");
        refuses_to_open(&root, secret);
        std::fs::remove_file(&core).unwrap();
        std::fs::write(&core, &saved).unwrap();
        session.succeeds("check_project", json!({}));

        let link = root.parent().unwrap().join("link");
        symlink(&root, &link).unwrap();
        refuses_to_open(&link, secret);

        let moved = root.parent().unwrap().join("moved");
        std::fs::rename(root.join("src"), &moved).unwrap();
        symlink(&moved, root.join("src")).unwrap();
        for name in ["check_project", "test_project"] {
            session.fails(name, json!({}));
        }
        refuses_to_open(&root, secret);
    }
    session.stop();
}

#[test]
fn the_alias_refuses_flags_and_files_that_are_no_manifest() {
    let directory = TempDir::new("mcp-language-alias");
    for arguments in [
        &["mcp", "--mcp"][..],
        &["mcp", "a", "b"],
        &["mcp", "app.spx"],
        &["mcp", "--all-tools", "."],
    ] {
        let refused = semaprax()
            .args(arguments)
            .current_dir(directory.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!refused.status.success(), "{arguments:?}");
        assert!(refused.stdout.is_empty(), "{arguments:?}");
        assert!(!refused.stderr.is_empty(), "{arguments:?}");
    }
    let help = semaprax().args(["help", "mcp"]).output().unwrap();
    assert!(String::from_utf8(help.stdout)
        .unwrap()
        .contains("semaprax mcp [root] [--all-tools]"));
}
