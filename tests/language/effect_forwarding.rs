//! A callback that a helper with its own effects forwards to another helper
//! (`docs/FUNCTION-VALUES-V1.md`, "Forwarding a callback").

use std::path::Path;

use crate::backend_tools::command_available;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse};
use serde_json::{json, Value};

const STDOUT: &str = "process.stdout.write";
const PRINTED: &str =
    "round\nround\ndone\nround\ntool\nround\ntool\ndone\nchoose\nround\ntool\nround\ntool\ndone\n";

/// The program that the specification shows is the one that runs here.
fn dispatcher() -> String {
    let text = include_str!("../../docs/FUNCTION-VALUES-V1.md").replace("\r\n", "\n");
    let start = text.find("module demo.dispatcher;").unwrap();
    let length = text[start..].find("```").unwrap();
    text[start..start + length].to_owned()
}

fn changed(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from}");
    source.replacen(from, to, 1)
}

fn graph_of(source: &str) -> Value {
    let program = parse(source, Path::new("dispatcher.spx")).unwrap();
    serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap()
}

fn row<'a>(graph: &'a Value, template: &str, callback: &str) -> &'a Value {
    let rows = graph["effect_instances"].as_array().unwrap();
    rows.iter()
        .find(|row| row["template_id"] == template && row["callback_id"] == callback)
        .unwrap_or_else(|| panic!("{template} {callback}: {rows:#?}"))
}

fn refused(source: &str, code: &str) -> Diagnostic {
    let errors = semaprax::check(source, "dispatcher.spx").unwrap_err();
    errors
        .iter()
        .find(|error| error.code == code)
        .unwrap_or_else(|| panic!("{code}: {errors:#?}\n{source}"))
        .clone()
}

#[test]
fn a_forwarded_callback_runs_the_same_on_every_engine() {
    super::printing_web::default_prints(&dispatcher(), 0, PRINTED);
}

#[test]
fn a_choice_forwards_the_other_candidate_and_is_evaluated_once() {
    let source = changed(&dispatcher(), "loud(true)", "loud(false)");
    let source = changed(&source, "picked == 23", "picked == 5");
    let printed = PRINTED.replace(
        "choose\nround\ntool\nround\ntool\n",
        "choose\nround\nround\n",
    );
    super::printing_web::default_prints(&source, 0, &printed);
}

#[test]
fn a_failure_in_a_forwarded_callback_stops_the_chain() {
    // The wrapper holds a text across the call that fails.
    let source = changed(&dispatcher(), "value + 10", "value / (value - value)");
    let source = changed(
        &source,
        "    println(\"done\");\n    total",
        "    println(\"done\");\n    total + string_len(held) - 4",
    );
    let source = changed(
        &source,
        "    let mut total = value;",
        "    let held = \"live\";\n    let mut total = value;",
    );
    let native = command_available("clang").then_some(true);
    for native in std::iter::once(false).chain(native) {
        let output = crate::probes::run_cli(&source, "effect-forwarding", native);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "native={native}: {errors}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "round\nround\ndone\nround\ntool\n",
            "native={native}"
        );
        assert!(errors.to_lowercase().contains("arithmetic"), "{errors}");
    }
    if command_available("node") {
        for outcome in super::printing_web::main_calls(&source) {
            assert_eq!(outcome["kind"], "failure", "{outcome}");
            assert_eq!(outcome["failure"], "semaprax.arithmetic.v1 4");
            assert_eq!(outcome["stdout"], Value::Null);
        }
    }
}

#[test]
fn the_graph_keeps_the_identities_and_effects_of_the_chain() {
    let source = dispatcher();
    let graph = graph_of(&source);
    for (callback, effects) in [("demo.next", json!([])), ("demo.report", json!([STDOUT]))] {
        let inner = row(&graph, "demo.call_tool", callback);
        assert_eq!(inner["effects"], effects);
        assert_eq!(inner["helper_effects"], json!([]));
        assert!(inner.get("forwards").is_none());
        let outer = row(&graph, "demo.run_tools", callback);
        assert_eq!(outer["effects"], json!([STDOUT]));
        assert_eq!(outer["helper_effects"], json!([STDOUT]));
        assert_eq!(outer["callback_effects"], effects);
        assert_eq!(
            outer["forwards"],
            json!([{"template_id": "demo.call_tool", "instance_id": inner["instance_id"]}])
        );
    }
    let choices = &row(&graph, "demo.run_tools", "demo.report")["choices"];
    assert_eq!(choices.as_array().unwrap().len(), 1);
    assert_eq!(choices[0]["caller_id"], "demo.main");
    assert_eq!(choices[0]["binding"], "chosen");
    assert_eq!(choices[0]["effects"], json!([STDOUT]));

    let path = Path::new("dispatcher.spx");
    let canonical = format::canonical(&parse(&source, path).unwrap());
    let again = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(graph_of(&canonical), graph);
    assert!(canonical.contains("uses { callback.tool, process.stdout.write }"));
    assert!(canonical.contains("call_tool(tool, total)"), "{canonical}");
    assert!(!canonical.contains("_spx_bound_"));
    assert!(!canonical.contains("#callback["));
}

#[test]
fn the_parameter_hides_a_printing_function_of_the_same_name() {
    let source = dispatcher();
    let shadowed = source
        + "\n@id(\"demo.tool\")\nfn tool(value: i64) -> i64 uses { process.stdout.write } {\n    println(\"wrong\");\n    value\n}\n";
    let graph = graph_of(&shadowed);
    let inner = row(&graph, "demo.call_tool", "demo.next");
    assert_eq!(inner["effects"], json!([]));
    super::printing_web::default_prints(&shadowed, 0, PRINTED);
}

#[test]
fn a_wrapper_declares_the_effects_of_the_next_helper() {
    let source = changed(
        &dispatcher(),
        "permit { process.stdout.write }",
        "permit { process.args.read, process.stdout.write }",
    );
    let source = changed(
        &source,
        "    uses { callback.tool }\n{\n    tool(value)",
        "    uses { callback.tool, process.args.read }\n{\n    let count = args_len();\n    tool(value)",
    );
    let error = refused(&source, "SPX-E102");
    let shown = error.to_string();
    assert!(shown.contains("`process.args.read`"), "{shown}");
    assert!(shown.contains("add it to `run_tools`"), "{shown}");
    assert!(!shown.contains("_spx_bound_"), "{shown}");
    let help = error.help.as_deref().unwrap();
    assert!(help.contains("callback.tool"), "{help}");

    // The caller of the wrapper needs the same effect.
    let wrapper = changed(
        &source,
        "uses { callback.tool, process.stdout.write }",
        "uses { callback.tool, process.args.read, process.stdout.write }",
    );
    let shown = refused(&wrapper, "SPX-E102").to_string();
    assert!(shown.contains("`run_tools(next)`"), "{shown}");
    assert!(shown.contains("add it to `main`"), "{shown}");
    let complete = changed(
        &wrapper,
        "fn main() -> i64 uses { process.stdout.write }",
        "fn main() -> i64 uses { process.args.read, process.stdout.write }",
    );
    let graph = graph_of(&complete);
    assert_eq!(
        row(&graph, "demo.run_tools", "demo.next")["effects"],
        json!(["process.args.read", STDOUT])
    );
}

#[test]
fn a_callback_cannot_leave_the_chain() {
    let source = dispatcher();
    let omitted = changed(
        &source,
        "uses { callback.tool, process.stdout.write }",
        "uses { process.stdout.write }",
    );
    let shown = refused(&omitted, "SPX-E160").to_string();
    assert!(
        shown.contains("`run_tools` must declare `callback.tool`"),
        "{shown}"
    );

    let forwarded = "total = call_tool(tool, total);";
    for (to, reason) in [
        // An alias, a second use as a value and a hidden parameter.
        (
            "let other = tool; total = call_tool(other, total);",
            "only with its own callback",
        ),
        (
            "let other = tool; total = call_tool(tool, total);",
            "may only be invoked directly or forwarded",
        ),
        ("let tool = total; total = tool;", "hides the callback"),
        // Another callback than the one the wrapper was given.
        (
            "total = tool(total); total = call_tool(next, total);",
            "only with its own callback",
        ),
        // A chain that returns to its first helper.
        ("total = run_tools(tool, total);", "cannot be recursive"),
    ] {
        let shown = refused(&changed(&source, forwarded, to), "SPX-E160").to_string();
        assert!(shown.contains(reason), "{to}: {shown}");
    }
    let mutual = changed(&source, "    tool(value)\n", "    run_tools(tool, value)\n");
    let shown = refused(&mutual, "SPX-E160").to_string();
    assert!(shown.contains("cannot be recursive"), "{shown}");
}

/// `helpers` helpers, the last of which calls the callback, and `targets`
/// callbacks that the first one receives.
fn chain(helpers: usize, targets: usize) -> String {
    let mut source = String::from("module demo.chain;\n");
    for index in 0..helpers {
        let body = if index + 1 == helpers {
            "f(x)".to_owned()
        } else {
            format!("h{}(f, x)", index + 1)
        };
        source += &format!("@id(\"demo.h{index}\") fn h{index}(f: fn(i64) -> i64, x: i64) -> i64 uses {{ callback.f }} {{ {body} }}\n");
    }
    let mut total = String::from("0");
    for index in 0..targets {
        source += &format!("@id(\"demo.t{index}\") fn t{index}(x: i64) -> i64 {{ x + 1 }}\n");
        total += &format!(" + h0(t{index}, 0)");
    }
    source + &format!("@id(\"demo.main\") fn main() -> i64 {{ {total} }}\n")
}

#[test]
fn chains_and_instances_are_bounded() {
    let graph = graph_of(&chain(16, 4));
    assert_eq!(graph["effect_instances"].as_array().unwrap().len(), 64);
    let shown = refused(&chain(17, 1), "SPX-E160").to_string();
    assert!(shown.contains("at most 16 helpers"), "{shown}");
    let shown = refused(&chain(16, 5), "SPX-E160").to_string();
    assert!(shown.contains("exceed 64 functions"), "{shown}");
}

/// A permit reached through a chain still needs the grant of the host.
#[test]
fn a_host_without_the_grant_refuses_before_the_chain_starts() {
    let source = r#"module demo.grant;
permit { process.stdout.write, random.read }
@id("demo.call") fn call(f: fn(i64) -> i64, x: i64) -> i64 uses { callback.f } { f(x) }
@id("demo.wrap") fn wrap(f: fn(i64) -> i64, x: i64) -> i64 uses { callback.f, process.stdout.write } {
    println("before");
    call(f, x)
}
@id("demo.draw") fn draw(x: i64) -> i64 uses { random.read } {
    let id = host_uuid_v4();
    x + i64_from_usize(byte_len(bytes_as_slice(id)))
}
@id("demo.main") fn main() -> i64 uses { process.stdout.write, random.read } { wrap(draw, 0) - 36 }
"#;
    let dir = crate::temp_dir::TempDir::new("effect-forwarding-grant");
    std::fs::write(dir.join("grant.spx"), source).unwrap();
    let run = |flags: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(dir.path())
            .args(["run", "grant.spx"])
            .args(flags)
            .output()
            .unwrap()
    };
    let denied = run(&[]);
    assert_eq!(denied.status.code(), Some(2));
    assert!(denied.stdout.is_empty());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--allow-random"));
    let granted = run(&["--allow-random", "16"]);
    let errors = String::from_utf8_lossy(&granted.stderr);
    assert_eq!(granted.status.code(), Some(0), "{errors}");
    assert_eq!(granted.stdout, b"before\n");

    // The caller, and not the wrapper, answers for what the callback does.
    let narrow = changed(
        source,
        "fn main() -> i64 uses { process.stdout.write, random.read }",
        "fn main() -> i64 uses { process.stdout.write }",
    );
    let shown = refused(&narrow, "SPX-E102").to_string();
    assert!(shown.contains("`wrap(draw)`"), "{shown}");
    assert!(shown.contains("`random.read`"), "{shown}");
}

#[test]
fn forwarding_keeps_native_callback_authority_separate() {
    let source = r#"module demo.bridge;
permit { callback.registry }
@id("callback.host") interface RegistryHost permits { callback.registry } {
 @id("callback.dispatch") import rust fn dispatch(value:i64)->i64 effects {callback.registry} failure status "semaprax.rich-callback-registry.v1";
}
@id("demo.step") fn step(x:i64)->i64 {x}
@id("demo.direct") fn direct(x:i64)->i64 uses {callback.registry} {dispatch(x)}
@id("demo.inner") fn inner(f:fn(i64)->i64,x:i64)->i64 uses {callback.f,callback.registry} {f(direct(x))}
@id("demo.outer") fn outer(f:fn(i64)->i64,x:i64)->i64 uses {callback.f,callback.registry} {inner(f,x)}
@id("app.main") fn main()->i64 uses {callback.registry} {outer(step,1)}
"#;
    semaprax::check(source, "dispatcher.spx").unwrap();
    let direct = source
        .lines()
        .filter(|line| !line.contains("fn inner") && !line.contains("fn outer"))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("outer(step,1)", "direct(1)");
    semaprax::check(&direct, "direct.spx").unwrap();

    let choice = source
        .replace(
            r#"@id("app.main")"#,
            r#"@id("demo.second") fn second(x:i64)->i64 {x + 1}
@id("app.main")"#,
        )
        .replace(
            "outer(step,1)",
            "let chosen = if true { step } else { second }; outer(chosen,1)",
        );
    let choices = graph_of(&choice);
    let outer = row(&choices, "demo.outer", "demo.step");
    assert_eq!(outer["choices"][0]["effects"], json!(["callback.registry"]));

    let graph = graph_of(source);
    for id in ["demo.inner", "demo.outer"] {
        let facts = row(&graph, id, "demo.step");
        assert_eq!(facts["helper_effects"], json!(["callback.registry"]));
        assert_eq!(facts["effects"], json!(["callback.registry"]));
    }
    let non_rust = source.replace("import rust fn", "import fn");
    refused(&non_rust, "SPX-P106");
    for denied in [
        source.replace("semaprax.rich-callback-registry.v1", "semaprax.other.v1"),
        non_rust
            .replace("->i64 effects", "->unit effects")
            .replace(r#"registry.v1";"#, r#"registry.v1" consumes value always;"#)
            .replace("{dispatch(x)}", "{dispatch(x); x}"),
        source.replace("callback.registry", "callback.foreign"),
        source
            .replace("callback.f", "callback.registry")
            .replace("f:fn", "registry:fn"),
        source
            .replace("callback.f,callback.registry", "callback.registry")
            .replace("f:fn", "registry:fn")
            .replace("f(direct", "registry(direct")
            .replace("inner(f,", "inner(registry,"),
    ] {
        refused(&denied, "SPX-E160");
    }
    let missing = changed(source, "permit { callback.registry }", "");
    refused(&missing, "SPX-E101");
}
