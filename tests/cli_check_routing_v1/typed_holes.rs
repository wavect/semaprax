//! Typed Holes v1 (`SPX-T235`): what `check` reports for `?name`, and that no
//! route past it accepts a program with a hole.
use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

/// Two holes and one unrelated type error.
const HOLES: &str = r#"module demo.holes;

@id("demo.add")
fn add(a: i64, b: i64) -> i64 {
    a + b
}

@id("demo.label")
fn label(n: i64) -> string {
    string_from_i64(n)
}

@id("demo.main")
fn main() -> i64 {
    let x: i64 = 2;
    let flag: bool = true;
    let total: i64 = ?total;
    let wrong: bool = 3;
    add(x, ?)
}
"#;

/// Holes at positions with and without an expected type, beside a postfix `?`.
const POSITIONS: &str = r#"module demo.tries;

@id("demo.point")
record Point {
    @id("demo.point.x")
    x: i64,
    @id("demo.point.y")
    y: i64,
}

@id("demo.checked")
fn checked(n: i64) -> Result<i64, i64> {
    if n > 0 { Result::Ok { value: n } } else { Result::Err { error: n } }
}

@id("demo.twice")
fn twice(n: i64) -> Result<i64, i64> {
    let first: i64 = checked(n)?;
    let point = Point { x: first, y: ?y };
    Result::Ok { value: point.x + point.y }
}

@id("demo.measure")
fn measure(text: borrow str, n: i64) -> bool {
    str_is_empty(?view)
}

@id("demo.pick")
fn pick(flag: bool, x: i64) -> i64 {
    let y: i64 = x + ?operand;
    let guess = ?later;
    if ?condition { return ?early; }
    ?tail
}

@id("demo.main")
fn main() -> i64 {
    pick(true, 1)
}
"#;

/// The hole is the only reason this program is refused.
const ONLY_A_HOLE: &str = r#"module demo.refused;

@id("demo.main")
fn main() -> i64
{
    let x: i64 = 40;
    x + ?rest
}
"#;

fn tool(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The JSON rows of `check --json`, one diagnostic a line.
fn rows(directory: &Path, file: &str) -> Vec<Value> {
    let output = cli(directory, &[file, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty(), "{}", text(&output.stderr));
    text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn hole<'a>(rows: &'a [Value], name: &str) -> &'a Value {
    let row = rows
        .iter()
        .find(|row| row["code"] == "SPX-T235" && row["hole"]["name"] == name)
        .unwrap_or_else(|| panic!("no report for hole `{name}` in {rows:?}"));
    for field in ["severity", "message", "path", "location", "help"] {
        assert!(!row[field].is_null(), "{field} of {row}");
    }
    &row["hole"]
}

#[test]
fn typed_hole_check_reports_type_bindings_and_functions_beside_other_errors() {
    let root = fixture();
    fs::write(root.join("holes.spx"), HOLES).unwrap();
    let human = cli(&root, &["holes.spx"]);
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    let stderr = text(&human.stderr);
    assert!(
        stderr.contains(
            "error[SPX-T235]: hole `?total` in `main` expects `i64` at holes.spx:17:22\n  \
             help: expected type: i64\n    binding x: i64 (value)\n    \
             function add(a: i64, b: i64) -> i64\n    \
             built-in i64_from_i32(value: i32) -> i64\n"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("    omitted: 0 bindings, 2 functions\n"),
        "{stderr}"
    );
    assert!(!stderr.contains("label("), "{stderr}");
    assert!(!stderr.contains("binding flag"), "{stderr}");
    // The unrelated error is still reported, and a hole causes no other error.
    assert!(
        stderr.contains("error[SPX-T232]: declared binding type `bool`"),
        "{stderr}"
    );
    assert!(
        stderr.contains("error[SPX-T235]: hole `?` in `main` expects `i64` at holes.spx:19:12\n"),
        "{stderr}"
    );
    assert_eq!(stderr.matches("error[").count(), 3, "{stderr}");
    // The report is the same on every run.
    assert_eq!(text(&cli(&root, &["holes.spx"]).stderr), stderr);

    let rows = rows(&root, "holes.spx");
    assert_eq!(rows.len(), 3);
    let total = hole(&rows, "total");
    assert_eq!(total["expected_type"], "i64");
    assert_eq!(
        total["bindings"],
        json!([{"name":"x","type":"i64","mode":"value"}])
    );
    assert_eq!(
        total["functions"][0],
        json!({"name":"add","signature":"add(a: i64, b: i64) -> i64","builtin":false})
    );
    assert_eq!(
        total["functions"][1],
        json!({"name":"i64_from_i32","signature":"i64_from_i32(value: i32) -> i64","builtin":true})
    );
    assert_eq!(total["functions"].as_array().unwrap().len(), 8);
    assert_eq!(total["omitted_bindings"], 0);
    assert_eq!(total["omitted_functions"], 2);
    let bare = hole(&rows, "");
    assert_eq!(bare["expected_type"], "i64");
    assert!(bare["bindings"]
        .as_array()
        .unwrap()
        .contains(&json!({"name":"x","type":"i64","mode":"value"})));
    // A row without a hole keeps its six fields and gains none.
    let other = rows.iter().find(|row| row["code"] == "SPX-T232").unwrap();
    assert!(other.get("hole").is_none());
}

#[test]
fn typed_hole_positions_decide_the_expected_type_and_postfix_question_still_parses() {
    let root = fixture();
    fs::write(root.join("positions.spx"), POSITIONS).unwrap();
    let rows = rows(&root, "positions.spx");
    assert!(rows.iter().all(|row| row["code"] == "SPX-T235"), "{rows:?}");
    assert_eq!(rows.len(), 7, "{rows:?}");
    for (name, expected) in [
        ("y", "i64"),
        ("operand", "i64"),
        ("condition", "bool"),
        ("early", "i64"),
        ("tail", "i64"),
    ] {
        assert_eq!(hole(&rows, name)["expected_type"], expected, "{name}");
    }
    // An argument of a compiler-owned function and an undeclared `let` decide
    // no type: the report lists the scope with each binding's mode instead.
    let view = hole(&rows, "view");
    assert!(view["expected_type"].is_null());
    assert_eq!(
        view["bindings"],
        json!([
            {"name":"n","type":"i64","mode":"value"},
            {"name":"text","type":"str","mode":"borrow"}
        ])
    );
    assert_eq!(view["functions"], json!([]));
    let later = hole(&rows, "later");
    assert!(later["expected_type"].is_null());
    let human = text(&cli(&root, &["positions.spx"]).stderr);
    assert!(
        human.contains(
            "hole `?view` in `measure` has no expected type at this position at \
             positions.spx:25:18\n  help: expected type: not determined by this position\n    \
             binding n: i64 (value)\n    binding text: str (borrow)\n"
        ),
        "{human}"
    );

    // `fmt` keeps every hole and the postfix `?`, and its result is canonical.
    assert!(tool(&root, &["fmt", "positions.spx"]).status.success());
    let formatted = fs::read_to_string(root.join("positions.spx")).unwrap();
    for kept in [
        "checked(n)?;",
        "y: ?y }",
        "str_is_empty(?view)",
        "x + ?operand;",
        "let guess = ?later;",
        "?condition",
        "?early",
        "?tail",
    ] {
        assert!(formatted.contains(kept), "{kept}: {formatted}");
    }
    assert!(tool(&root, &["fmt", "positions.spx", "--check"])
        .status
        .success());
    fs::write(root.join("bare.spx"), HOLES).unwrap();
    assert!(tool(&root, &["fmt", "bare.spx"]).status.success());
    assert!(fs::read_to_string(root.join("bare.spx"))
        .unwrap()
        .contains("add(x, ?)"));

    // A hole takes no postfix operator, so `?name?` is not a hole that is tried.
    fs::write(
        root.join("postfix.spx"),
        POSITIONS.replace("checked(n)?;", "?first?;"),
    )
    .unwrap();
    let refused = cli(&root, &["postfix.spx"]);
    assert_eq!(refused.status.code(), Some(1));
    let refused = text(&refused.stderr);
    assert!(refused.starts_with("error[SPX-P"), "{refused}");
    assert_eq!(refused.matches("error[").count(), 1, "{refused}");
}

#[test]
fn typed_hole_is_refused_by_every_route_that_runs_or_emits_code() {
    let root = fixture();
    fs::write(root.join("refused.spx"), ONLY_A_HOLE).unwrap();
    let expected = "error[SPX-T235]: hole `?rest` in `main` expects `i64` at refused.spx:7:9";
    assert!(text(&cli(&root, &["refused.spx"]).stderr).starts_with(expected));
    for arguments in [
        &["run", "refused.spx"][..],
        &["run", "refused.spx", "--native"][..],
        &["test", "refused.spx"][..],
        &["graph", "refused.spx"][..],
        &["build", "refused.spx", "-o", "native-out"][..],
        &["build", "refused.spx", "--target", "wasm", "-o", "wasm-out"][..],
        &["build", "refused.spx", "--target", "web", "-o", "web-out"][..],
    ] {
        let output = tool(&root, arguments);
        assert_ne!(output.status.code(), Some(0), "{arguments:?}");
        let shown = text(&output.stderr) + &text(&output.stdout);
        assert!(shown.contains(expected), "{arguments:?}: {shown}");
        assert!(
            shown.contains("binding x: i64 (value)"),
            "{arguments:?}: {shown}"
        );
    }
    for artifact in ["native-out", "wasm-out", "web-out"] {
        assert!(!root.join(artifact).exists(), "{artifact}");
    }

    // The library routes: the checker, the resolver and the interpreter.
    let checked = semaprax::check(ONLY_A_HOLE, "refused.spx").unwrap_err();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].code, "SPX-T235");
    let program = semaprax::parse(ONLY_A_HOLE, "refused.spx").unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap_err();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].code, "SPX-T235");
}

#[test]
fn typed_hole_is_refused_by_every_project_route() {
    let parent = fixture();
    let root = parent.canonicalize().unwrap().join("demo");
    let made = tool(&parent, &["new", root.to_str().unwrap()]);
    assert!(made.status.success(), "{made:?}");
    let core = root.join("src/core.spx");
    let source = fs::read_to_string(&core).unwrap();
    assert!(source.contains("left + right"), "{source}");
    fs::write(&core, source.replace("left + right", "left + ?right")).unwrap();
    for arguments in [
        &["check", "."][..],
        &["run", "."][..],
        &["test", "."][..],
        &["build", ".", "-o", "native-out"][..],
        &["build", ".", "--target", "web", "-o", "web-out"][..],
        &["build", ".", "--target", "wasm", "-o", "wasm-out"][..],
    ] {
        let output = tool(&root, arguments);
        assert_ne!(output.status.code(), Some(0), "{arguments:?}");
        let shown = text(&output.stderr) + &text(&output.stdout);
        assert!(
            shown.contains("error[SPX-T235]: hole `?right` in `add` expects `i64`"),
            "{arguments:?}: {shown}"
        );
        assert!(
            shown.contains("binding left: i64 (value)"),
            "{arguments:?}: {shown}"
        );
    }
    for artifact in ["native-out", "wasm-out", "web-out"] {
        assert!(!root.join(artifact).exists(), "{artifact}");
    }
}

#[test]
fn typed_hole_forged_into_resolved_hir_is_refused_by_the_validator() {
    use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement};
    let source = HOLES
        .replace("?total", "x")
        .replace("add(x, ?)", "add(x, total)")
        .replace("let wrong: bool = 3;", "");
    let program = semaprax::parse(&source, "forged.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    hir::validate(&resolved).unwrap();

    let mut parameter = resolved.clone();
    let add = parameter
        .functions
        .iter_mut()
        .find(|function| function.name == "add")
        .unwrap();
    add.params[0].name = "?a".to_owned();
    let refusal = hir::validate(&parameter).unwrap_err();
    assert_eq!(refusal.code, "SPX-T235");
    assert!(refusal.message.contains("`?a`"), "{refusal}");

    let mut local = resolved.clone();
    let main = local
        .functions
        .iter_mut()
        .find(|function| function.name == "main")
        .unwrap();
    let ResolvedExprKind::Block { statements, .. } = &mut main.body.kind else {
        panic!("the body of `main` is a block");
    };
    let ResolvedStatement::Let { binding, .. } = &mut statements[0] else {
        panic!("`main` starts with a `let`");
    };
    binding.name = "?".to_owned();
    let refusal = hir::validate(&local).unwrap_err();
    assert_eq!(refusal.code, "SPX-T235");
    hir::validate(&resolved).unwrap();
}

/// One request and its answer over MCP stdio.
fn ask(
    input: &mut impl Write,
    output: &mut impl BufRead,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let mut frame = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string();
    frame.push('\n');
    input.write_all(frame.as_bytes()).unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["id"], id, "{answer}");
    answer
}

#[test]
fn typed_hole_report_reaches_the_mcp_check_and_run_tools() {
    let parent = fixture();
    let root = parent.canonicalize().unwrap().join("demo");
    assert!(tool(&parent, &["new", root.to_str().unwrap()])
        .status
        .success());
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("mcp")
        .arg(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    ask(
        &mut input,
        &mut output,
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
    );
    input
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    for (id, name) in [(2, "check_source"), (3, "run_source")] {
        let answer = ask(
            &mut input,
            &mut output,
            id,
            "tools/call",
            json!({"name":name,"arguments":{"source":ONLY_A_HOLE}}),
        );
        let result = &answer["result"];
        assert_eq!(result["isError"], true, "{answer}");
        let rows = result["content"][0]["text"].as_str().unwrap();
        assert!(
            rows.starts_with(
                "error[SPX-T235]: hole `?rest` in `main` expects `i64` at source.spx:7:9\n  \
                 help: expected type: i64\n    binding x: i64 (value)\n"
            ),
            "{name}: {rows}"
        );
    }
    drop(input);
    assert_eq!(child.wait().unwrap().code(), Some(0));
}
