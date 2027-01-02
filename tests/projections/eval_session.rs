//! `semaprax interpret --session-json` (docs/EVAL-SESSION-V1.md).

use serde_json::{json, Value};
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

#[path = "eval_session/project.rs"]
mod project;

const MODULE: &str = r#"module shapes;

@id("shapes.point")
record Point {
    @id("shapes.point.x")
    x: i64,
    @id("shapes.point.y")
    y: i64,
}

@id("shapes.shape")
variant Shape {
    @id("shapes.shape.dot")
    Dot,
    @id("shapes.shape.box")
    Box {
        @id("shapes.shape.box.width")
        width: i64,
        @id("shapes.shape.box.height")
        height: i64,
    },
}

@id("shapes.area")
fn area(shape: Shape) -> i64
{
    match shape { Shape::Dot {} => 0, Shape::Box { width: w, height: h } => w * h, }
}

@id("shapes.main")
fn main() -> i64
{
    0
}
"#;

struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    sent: usize,
}

impl Session {
    fn start() -> Self {
        Self::start_with(&[])
    }

    fn start_with(operands: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["interpret", "--session-json"])
            .args(operands)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            sent: 0,
        }
    }

    /// Sends one frame and reads its reply before anything else is sent.
    fn raw(&mut self, request: &Value) -> String {
        let frame = format!("{request}\n");
        self.sent += frame.len();
        self.input.write_all(frame.as_bytes()).unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "no reply to {request}");
        line
    }

    fn ask(&mut self, request: Value) -> Value {
        let reply: Value = serde_json::from_str(&self.raw(&request)).unwrap();
        assert_eq!(reply["schema"], "semaprax.eval-session.v1");
        reply
    }

    fn eval(&mut self, at: u64, expr: &str) -> Value {
        self.ask(json!({"op":"eval", "at":at, "expr":expr}))
    }

    fn finish(self) -> Option<i32> {
        let Self {
            mut child, input, ..
        } = self;
        drop(input);
        child.wait().unwrap().code()
    }
}

/// The module `source` evaluated by a new process from a file.
fn fresh(source: &str) -> Value {
    let path = std::env::temp_dir().join(format!(
        "spx-eval-session-{}-{:?}.spx",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("interpret")
        .arg(&path)
        .args(["--function", "session.eval"])
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let envelope: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
    envelope["payload"]["outcome"].clone()
}

#[test]
fn named_values_types_and_failures_agree_with_a_fresh_module() {
    let mut session = Session::start();
    let reset = session.ask(json!({"op":"reset", "at":0, "source":MODULE}));
    assert_eq!(
        (&reset["status"], &reset["version"]),
        (&json!("ok"), &json!(1))
    );

    let point = session.ask(json!({
        "op":"let", "at":1, "name":"p", "expr":"Point { x: 6, y: 7 } // kept"
    }));
    assert_eq!(point["status"], "ok", "{point}");
    assert_eq!(
        (&point["type"], &point["value"]),
        (&json!("Point"), &Value::Null)
    );
    let shape = session.ask(json!({
        "op":"let", "at":2, "name":"s", "type":"Shape",
        "expr":"Shape::Box { width: p.x, height: p.y }"
    }));
    assert_eq!(
        (&shape["type"], &shape["version"]),
        (&json!("Shape"), &json!(3))
    );

    for (expr, ty, value) in [
        ("area(s)", "i64", "42"),
        ("p.x < p.y", "bool", "true"),
        ("\"n=\" + string_from_i64(p.x)", "string", "\"n=6\""),
    ] {
        let reply = session.eval(3, expr);
        assert_eq!(reply["status"], "ok", "{reply}");
        assert_eq!(
            (&reply["type"], &reply["value"]),
            (&json!(ty), &json!(value))
        );
        // The exported module is the one that was evaluated.
        let module = session.ask(json!({"op":"module", "at":3, "expr":expr}));
        assert_eq!(module["module"], reply["module"]);
        let outcome = fresh(module["source"].as_str().unwrap());
        assert_eq!(outcome["kind"], "returned");
        assert_eq!(outcome["type"], reply["type"]);
        assert_eq!(outcome["value"], reply["value"]);
    }

    // A checked failure is an answer. It changes no state.
    let failing = "p.x / (p.y - 7)";
    let failed = session.eval(3, failing);
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(
        failed["outcome"]["status"]["domain_id"],
        "semaprax.arithmetic.v1"
    );
    let module = session.ask(json!({"op":"module", "at":3, "expr":failing}));
    assert_eq!(fresh(module["source"].as_str().unwrap()), failed["outcome"]);
    let unnamed = session.ask(json!({"op":"let", "at":3, "name":"q", "expr":failing}));
    assert_eq!(
        (&unnamed["status"], &unnamed["version"]),
        (&json!("failed"), &json!(3))
    );
    assert_eq!(session.eval(3, "q")["status"], "rejected");
    assert_eq!(session.eval(3, "area(s)")["value"], "42");
    assert_eq!(session.finish(), Some(0));
}

#[test]
fn stale_references_effects_and_escaping_fragments_leave_the_state_unchanged() {
    let mut session = Session::start();
    assert_eq!(session.eval(0, "1")["code"], "no_module");
    session.ask(json!({"op":"reset", "at":0, "source":MODULE}));
    let named = session.ask(json!({"op":"let", "at":1, "name":"n", "expr":"41"}));
    assert_eq!(named["version"], 2);

    for stale in [
        json!({"op":"eval", "at":1, "expr":"n"}),
        json!({"op":"let", "at":1, "name":"m", "expr":"1"}),
        json!({"op":"reset", "at":1, "source":MODULE}),
    ] {
        let reply = session.ask(stale);
        assert_eq!(reply["code"], "stale_version", "{reply}");
        assert_eq!(reply["version"], 2);
    }

    let permitted = MODULE.replace("module shapes;", "module shapes;\n\npermit { clock.read }");
    let reply = session.ask(json!({"op":"reset", "at":2, "source":permitted}));
    assert_eq!(reply["code"], "effects_not_authorized", "{reply}");
    for expr in ["clock_read()", "println(\"x\")"] {
        let reply = session.eval(2, expr);
        assert!(
            reply["status"] == "refused" || reply["status"] == "rejected",
            "{reply}"
        );
    }

    for expr in [
        "",
        "1; 2",
        "0 } fn other() -> i64 { 0",
        "{ return 1; }",
        "(1",
    ] {
        let reply = session.eval(2, expr);
        assert_eq!(reply["code"], "invalid_fragment", "{expr}: {reply}");
    }
    let mismatch = session.ask(json!({
        "op":"let", "at":2, "name":"b", "type":"bool", "expr":"n"
    }));
    assert_eq!(mismatch["status"], "rejected");
    assert!(!mismatch["diagnostics"].as_array().unwrap().is_empty());
    assert_eq!(session.eval(2, "n + 1")["value"], "42");

    // Reset drops every name, and the session goes on from the new version.
    let reset = session.ask(json!({"op":"reset", "at":2, "source":MODULE}));
    assert_eq!(reset["version"], 3);
    assert_eq!(session.eval(2, "n")["code"], "stale_version");
    assert_eq!(session.eval(3, "n")["status"], "rejected");
    session.ask(json!({"op":"let", "at":3, "name":"n", "expr":"1"}));
    assert_eq!(session.eval(4, "n + 1")["value"], "2");
    assert_eq!(session.finish(), Some(0));
}

#[test]
fn malformed_frames_end_the_session() {
    for frame in [
        "{}\n",
        "{\"op\":\"eval\",\"at\":0,\"expr\":\"1\",\"extra\":1}\n",
        "{\"op\":\"eval\",\"at\":0,\"expr\":\"1\"}",
    ] {
        let mut session = Session::start();
        session.input.write_all(frame.as_bytes()).unwrap();
        let Session {
            child,
            input,
            output,
            ..
        } = session;
        drop(input);
        drop(output);
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{frame}");
        assert!(!out.stderr.is_empty());
    }
}

/// Prints the measurement; only byte counts and equal replies are asserted,
/// because a time limit would depend on the machine.
#[test]
fn repeated_calls_are_identical_and_send_fewer_bytes_than_fresh_modules() {
    const CALLS: usize = 16;
    let mut session = Session::start();
    session.ask(json!({"op":"reset", "at":0, "source":MODULE}));
    session.ask(json!({
        "op":"let", "at":1, "name":"s", "expr":"Shape::Box { width: 6, height: 7 }"
    }));
    let module = session.ask(json!({"op":"module", "at":2, "expr":"area(s)"}));
    let source = module["source"].as_str().unwrap().to_owned();

    let request = json!({"op":"eval", "at":2, "expr":"area(s)"});
    let first = session.raw(&request);
    let before = session.sent;
    let started = Instant::now();
    for _ in 0..CALLS {
        assert_eq!(session.raw(&request), first);
    }
    let repeated = started.elapsed();
    let bytes = session.sent - before;

    let started = Instant::now();
    for _ in 0..CALLS {
        assert_eq!(fresh(&source)["value"], "42");
    }
    let separate = started.elapsed();
    let mean = |total: Duration| total.as_micros() / CALLS as u128;
    println!(
        "eval-session: {CALLS} calls, session {bytes} request bytes, {} us/call; \
         fresh modules {} source bytes, {} us/call",
        mean(repeated),
        source.len() * CALLS,
        mean(separate),
    );
    assert!(bytes < source.len() * CALLS);
    assert_eq!(session.finish(), Some(0));
}

#[test]
fn source_limit_and_hostile_fragments_preserve_session_state() {
    let mut session = Session::start();
    assert_eq!(
        session.ask(json!({"op":"reset", "at":0, "source":MODULE}))["status"],
        "ok"
    );
    assert_eq!(
        session.ask(json!({"op":"let", "at":1, "name":"n", "expr":"41"}))["status"],
        "ok"
    );
    let oversized = " ".repeat((256 << 10) + 1);
    let reply = session.ask(json!({"op":"reset", "at":2, "source":oversized}));
    assert_eq!(
        (&reply["code"], &reply["version"]),
        (&json!("source_limit"), &json!(2))
    );
    for (name, expr) in [
        ("n; let stolen", "1"),
        ("session_value", "1"),
        ("x", "1\n; println(\"leak\")"),
        ("x", "0 } permit { fs.read } fn other() -> i64 { 0"),
        ("x", "{ return 1; }"),
    ] {
        let reply = session.ask(json!({"op":"let", "at":2, "name":name, "expr":expr}));
        assert_eq!(reply["status"], "refused", "{reply}");
        assert_eq!(reply["version"], 2);
    }
    let reply = session.ask(
        json!({"op":"let", "at":2, "name":"x", "type":"i64 = 1; println(\"leak\")", "expr":"0"}),
    );
    assert_eq!(reply["code"], "invalid_fragment");
    assert_eq!(session.eval(2, "n + 1")["value"], "42");
    assert_eq!(session.finish(), Some(0));
}
