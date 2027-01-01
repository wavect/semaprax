//! A session in the import environment of a Project source. `shop/` is also
//! the example of docs/EVAL-SESSION-V1.md.

use super::{fresh, Session};
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILES: [&str; 6] = [
    "semaprax.toml",
    "src/app.spx",
    "src/core.spx",
    "src/host.spx",
    "src/quote.spx",
    "src/tests.spx",
];
const MATCH: &str =
    "match s { Figure::Dot {} => 0, Figure::Box { width: w, height: h } => w + h, }";

/// What `src/quote.spx` imports and declares, composed by hand as one module.
const BY_HAND: &str = r#"module by.hand;

@id("shop.shape")
variant Figure {
    @id("shop.shape.dot")
    Dot,
    @id("shop.shape.box")
    Box {
        @id("shop.shape.box.width")
        width: i64,
        @id("shop.shape.box.height")
        height: i64,
    },
}

@id("shop.scale")
fn core_scale(n: i64) -> i64
{
    n * 10
}

@id("shop.area")
fn area(shape: Figure) -> i64
{
    match shape { Figure::Dot {} => 0, Figure::Box { width: w, height: h } => w * h, }
}

@id("shop.price")
fn price(shape: Figure) -> i64
{
    core_scale(area(shape))
}

@id("shop.quote.scale")
fn scale(n: i64) -> i64
{
    n + 1
}

@id("shop.quote.total")
fn total(shape: Figure) -> i64
{
    scale(price(shape))
}

@id("by.hand.main")
fn main() -> i64
{
    0
}
"#;

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/projections/eval_session/shop")
}

/// A private copy that a test may change.
fn shop(label: &str) -> TempDir {
    let root = TempDir::new_canonical(label);
    std::fs::create_dir(root.join("src")).unwrap();
    for file in FILES {
        std::fs::copy(example().join(file), root.join(file)).unwrap();
    }
    root
}

fn edit(root: &Path, file: &str, from: &str, to: &str) {
    let path = root.join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches(from).count(), 1, "{file}: {from}");
    std::fs::write(&path, text.replace(from, to)).unwrap();
}

fn start(root: &Path, source: &str) -> Session {
    let manifest = root.join("semaprax.toml");
    Session::start_with(&["--project", manifest.to_str().unwrap(), "--source", source])
}

/// A session with `s`, at version 2.
fn with_shape(root: &Path) -> Session {
    let mut session = start(root, "src/quote.spx");
    let open = session.ask(json!({"op":"open", "at":0}));
    assert_eq!(
        (&open["status"], &open["version"], &open["source_path"]),
        (&json!("ok"), &json!(1), &json!("src/quote.spx")),
        "{open}"
    );
    let shape = session.ask(json!({
        "op":"let", "at":1, "name":"s", "expr":"Figure::Box { width: 6, height: 7 }"
    }));
    assert_eq!(
        (&shape["status"], &shape["type"], &shape["value"]),
        (&json!("ok"), &json!("Shape"), &Value::Null),
        "{shape}"
    );
    assert_eq!(shape["project"], open["project"]);
    session
}

#[test]
fn imported_cases_and_helpers_agree_with_explicit_programs() {
    let root = shop("eval-session-project-values");
    let mut session = with_shape(&root);
    let mut by_hand = Session::start();
    by_hand.ask(json!({"op":"reset", "at":0, "source":BY_HAND}));
    by_hand.ask(json!({
        "op":"let", "at":1, "name":"s", "expr":"Figure::Box { width: 6, height: 7 }"
    }));

    // `scale` is the function of the selected source; `price` calls the one of
    // the source that declares it.
    for (expr, value) in [
        ("total(s)", "421"),
        ("price(s)", "420"),
        ("scale(1)", "2"),
        (MATCH, "13"),
        ("total(Figure::Dot {})", "1"),
    ] {
        let reply = session.eval(2, expr);
        assert_eq!(reply["status"], "ok", "{expr}: {reply}");
        assert_eq!(reply["value"], value, "{expr}");
        let explicit = by_hand.eval(2, expr);
        for field in ["status", "type", "value", "steps"] {
            assert_eq!(reply[field], explicit[field], "{expr}: {field}");
        }
        // The exported module stands alone and is the one that was evaluated.
        let module = session.ask(json!({"op":"module", "at":2, "expr":expr}));
        assert_eq!(module["module"], reply["module"]);
        let outcome = fresh(module["source"].as_str().unwrap());
        assert_eq!(outcome["kind"], "returned", "{expr}");
        assert_eq!(outcome["value"], reply["value"], "{expr}");
    }

    // A name may hide a function that the join respells.
    let hiding = session.ask(json!({"op":"let", "at":2, "name":"scale", "expr":"price(s) + 1"}));
    assert_eq!(hiding["value"], "421", "{hiding}");
    assert_eq!(session.eval(3, "scale")["value"], "421");
    let failed = session.eval(3, "1 / (scale - 421)");
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(
        failed["outcome"]["status"]["domain_id"],
        "semaprax.arithmetic.v1"
    );
    assert_eq!(session.finish(), Some(0));
    assert_eq!(by_hand.finish(), Some(0));
}

#[test]
fn unimported_names_and_effects_are_refused_where_they_are_written() {
    let root = shop("eval-session-project-refusals");
    let mut session = with_shape(&root);
    for (expr, text) in [
        ("area(s)", "area"),
        ("Shape::Dot {}", "Shape"),
        ("shop_core_scale(1)", "shop_core_scale"),
        // `wrapped` is imported, and the effect is that of what it calls.
        ("wrapped()", "process.args.read"),
    ] {
        let reply = session.eval(2, expr);
        assert_eq!(reply["status"], "rejected", "{expr}: {reply}");
        let row = &reply["diagnostics"][0];
        assert_eq!(row["path"], "src/quote.spx", "{expr}: {reply}");
        assert!(
            row["message"].as_str().unwrap().contains(text),
            "{expr}: {reply}"
        );
    }
    for expr in ["println(\"x\")", "args_len()"] {
        let reply = session.eval(2, expr);
        assert!(
            reply["status"] == "refused" || reply["status"] == "rejected",
            "{expr}: {reply}"
        );
    }
    let kept = session.ask(json!({"op":"let", "at":2, "name":"n", "expr":"wrapped()"}));
    assert_eq!(
        (&kept["status"], &kept["version"]),
        (&json!("rejected"), &json!(2))
    );
    assert_eq!(session.eval(2, "total(s)")["value"], "421");
    assert_eq!(session.finish(), Some(0));

    for (source, call) in [
        ("src/host.spx", "arguments()"),
        ("src/app.spx", "wrapped()"),
    ] {
        let mut session = start(&root, source);
        let opened = session.ask(json!({"op":"open", "at":0}));
        assert_eq!(opened["status"], "ok", "{source}: {opened}");
        assert_eq!(session.eval(1, "1")["value"], "1");
        let denied = session.eval(1, call);
        if source == "src/host.spx" {
            // The local helper survives the join with a permit. The
            // standalone effect check must refuse it before execution.
            assert_eq!(denied["status"], "refused", "{denied}");
            assert_eq!(denied["code"], "effects_not_authorized", "{denied}");
        } else {
            // An imported effect is diagnosed at the call while linking.
            assert_eq!(denied["status"], "rejected", "{denied}");
            assert_eq!(denied["diagnostics"][0]["code"], "SPX-E102", "{denied}");
            assert_eq!(denied["diagnostics"][0]["path"], source, "{denied}");
        }
        assert!(denied.to_string().contains("process.args.read"), "{denied}");
        assert_eq!(denied["version"], 1);
        assert_eq!(session.finish(), Some(0));
    }
    {
        let source = "src/other.spx";
        let code = "unknown_source";
        let mut session = start(&root, source);
        assert_eq!(session.eval(0, "1")["code"], "no_module");
        let reply = session.ask(json!({"op":"open", "at":0}));
        assert_eq!(reply["code"], code, "{source}: {reply}");
        assert_eq!(
            (&reply["version"], &reply["project"]),
            (&json!(0), &Value::Null)
        );
        assert_eq!(session.finish(), Some(0));
    }
}

#[test]
fn a_changed_project_is_refused_until_it_is_opened_again() {
    let root = shop("eval-session-project-stale");
    let mut session = with_shape(&root);
    let first = session.eval(2, "total(s)");
    assert_eq!(first["value"], "421");

    // The selected source is as before; what it imports is not.
    edit(&root, "src/core.spx", "n * 10", "n * 100");
    for request in [
        json!({"op":"eval", "at":2, "expr":"total(s)"}),
        json!({"op":"let", "at":2, "name":"n", "expr":"1"}),
        json!({"op":"module", "at":2, "expr":"1"}),
        json!({"op":"open", "at":2, "project":first["project"]}),
    ] {
        let reply = session.ask(request);
        assert_eq!(reply["code"], "stale_project", "{reply}");
        assert_eq!(reply["version"], 2);
        assert_eq!(reply["project"], first["project"]);
        assert_ne!(reply["current_project"], first["project"]);
    }
    assert_eq!(
        session.ask(json!({"op":"open", "at":1}))["code"],
        "stale_version"
    );

    let open = session.ask(json!({"op":"open", "at":2}));
    assert_eq!(
        (&open["status"], &open["version"]),
        (&json!("ok"), &json!(3))
    );
    assert_eq!(session.eval(3, "s")["status"], "rejected");
    let expr = "total(Figure::Box { width: 6, height: 7 })";
    assert_eq!(session.eval(3, expr)["value"], "4201");

    // A Project that does not check is not bound.
    edit(&root, "src/core.spx", "n * 100", "missing(n)");
    let broken = session.ask(json!({"op":"open", "at":3}));
    assert_eq!(
        (&broken["status"], &broken["version"]),
        (&json!("rejected"), &json!(3)),
        "{broken}"
    );
    assert_eq!(broken["diagnostics"][0]["path"], "src/core.spx");
    assert_eq!(session.finish(), Some(0));
}

#[test]
fn the_command_line_selects_exactly_one_project_source() {
    let root = shop("eval-session-project-selection");
    let manifest = root.join("semaprax.toml");
    let manifest = manifest.to_str().unwrap();
    for operands in [
        &["--project", manifest][..],
        &["--source", "src/quote.spx"],
        &["--project", manifest, "--source"],
        &[
            "--project",
            manifest,
            "--source",
            "src/quote.spx",
            "--source",
            "src/core.spx",
        ],
        &[manifest],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["interpret", "--session-json"])
            .args(operands)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{operands:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    }
    // A standalone session has no request that reaches a file.
    let mut session = Session::start();
    std::io::Write::write_all(&mut session.input, b"{\"op\":\"open\",\"at\":0}\n").unwrap();
    assert_eq!(session.finish(), Some(2));
}

/// The requests of the documented example, and the same calls with a module
/// composed by hand. Only byte counts and equal values are asserted.
#[test]
fn the_example_sends_fewer_bytes_than_a_module_composed_by_hand() {
    let requests: Vec<Value> = std::fs::read_to_string(example().join("requests.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut project = start(&example(), "src/quote.spx");
    let mut by_hand = Session::start();
    let mut received = [0, 0];
    for request in &requests {
        let reply = project.raw(request);
        received[0] += reply.len();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["status"], "ok", "{request}: {reply}");

        let explicit = if request["op"] == "open" {
            by_hand.raw(&json!({"op":"reset", "at":0, "source":BY_HAND}))
        } else {
            by_hand.raw(request)
        };
        received[1] += explicit.len();
        let explicit: Value = serde_json::from_str(&explicit).unwrap();
        assert_eq!(reply["value"], explicit["value"], "{request}");
    }
    println!(
        "project eval-session: {} calls each, {} request and {} reply bytes; \
         by hand {} request and {} reply bytes",
        requests.len(),
        project.sent,
        received[0],
        by_hand.sent,
        received[1],
    );
    assert!(project.sent < by_hand.sent);
    assert_eq!(project.finish(), Some(0));
    assert_eq!(by_hand.finish(), Some(0));
}
