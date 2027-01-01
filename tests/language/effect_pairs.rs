//! One helper with two independently authorized callbacks
//! (`docs/FUNCTION-VALUES-V1.md`, "Two callbacks").

use std::path::Path;
use std::process::{Command, Output};

use crate::backend_tools::command_available;
use crate::temp_dir::TempDir;
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, graph, parse};
use serde_json::{json, Value};

const STDOUT: &str = "process.stdout.write";
const STDERR: &str = "process.stderr.write";
const PRINTED: &str = "show\npass\nshow\nshow\nchoose\nchoose\nshow\nshow\nshow\n";

/// The program that the specification shows is the one that runs here.
fn pipeline() -> String {
    let text = include_str!("../../docs/FUNCTION-VALUES-V1.md").replace("\r\n", "\n");
    let start = text.find("module demo.pipeline;").unwrap();
    let length = text[start..].find("```").unwrap();
    text[start..start + length].to_owned()
}

fn changed(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "{from}");
    source.replacen(from, to, 1)
}

fn graph_of(source: &str) -> Value {
    let program = parse(source, Path::new("pipeline.spx")).unwrap();
    serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap()
}

fn row<'a>(graph: &'a Value, template: &str, callbacks: [&str; 2]) -> &'a Value {
    let rows = graph["effect_instances"].as_array().unwrap();
    rows.iter()
        .find(|row| {
            row["template_id"] == template
                && (0..2).all(|at| row["callbacks"][at]["callback_id"] == callbacks[at])
        })
        .unwrap_or_else(|| panic!("{template} {callbacks:?}: {rows:#?}"))
}

fn refused(source: &str, code: &str) -> Diagnostic {
    let errors = semaprax::check(source, "pipeline.spx").unwrap_err();
    errors
        .iter()
        .find(|error| error.code == code)
        .unwrap_or_else(|| panic!("{code}: {errors:#?}\n{source}"))
        .clone()
}

fn engines() -> impl Iterator<Item = bool> {
    std::iter::once(false).chain(command_available("clang").then_some(true))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn two_callbacks_keep_result_and_order_on_every_engine() {
    let source = pipeline();
    for native in engines() {
        let output = crate::probes::run_cli(&source, "effect-pairs", native);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "native={native}: {errors}");
        assert_eq!(text(&output.stdout), PRINTED, "native={native}");
        assert_eq!(errors, "warn\nwarn\n", "native={native}");
    }
    if command_available("node") {
        for outcome in super::printing_web::main_calls(&source) {
            assert_eq!(outcome["kind"], "success", "{outcome}");
            assert_eq!(outcome["value"], "0");
            assert_eq!(outcome["stdout"], PRINTED);
            assert_eq!(outcome["stderr"], "warn\nwarn\n");
        }
    }
}

#[test]
fn a_failure_in_the_second_callback_stops_the_helper() {
    let source = changed(&pipeline(), "value * 2", "value / (value - value)");
    for native in engines() {
        let output = crate::probes::run_cli(&source, "effect-pairs", native);
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "native={native}: {errors}");
        assert_eq!(text(&output.stdout), "show\n", "native={native}");
        assert!(errors.to_lowercase().contains("arithmetic"), "{errors}");
    }
    if command_available("node") {
        for outcome in super::printing_web::main_calls(&source) {
            assert_eq!(outcome["kind"], "failure", "{outcome}");
            assert_eq!(outcome["failure"], "semaprax.arithmetic.v1 4");
        }
    }
}

#[test]
fn the_graph_separates_the_effects_of_each_pair() {
    let source = pipeline();
    let graph = graph_of(&source);
    let (next, show, warn) = ("demo.next", "demo.show", "demo.warn");
    for (pair, effects) in [
        ([next, next], json!([])),
        ([next, show], json!([STDOUT])),
        ([next, warn], json!([STDERR])),
        ([show, show], json!([STDOUT])),
        ([show, warn], json!([STDERR, STDOUT])),
        ([warn, show], json!([STDERR, STDOUT])),
    ] {
        let facts = row(&graph, "demo.step", pair);
        assert_eq!(facts["effects"], effects, "{pair:?}");
        assert_eq!(facts["helper_effects"], json!([]));
        assert_eq!(facts["callbacks"][0]["parameter"], "load");
        assert_eq!(facts["callbacks"][1]["parameter"], "report");
        assert!(facts.get("callback_id").is_none());
    }
    // The wrapper passes its callbacks in both orders.
    let outer = row(&graph, "demo.twice", [show, warn]);
    assert_eq!(outer["helper_effects"], json!([STDOUT]));
    let links = outer["forwards"].as_array().unwrap();
    assert_eq!(links.len(), 2);
    for pair in [[show, warn], [warn, show]] {
        let inner = &row(&graph, "demo.step", pair)["instance_id"];
        assert!(links.iter().any(|link| link["instance_id"] == *inner));
    }

    let choices = row(&graph, "demo.step", [show, warn])["choices"]
        .as_array()
        .unwrap();
    assert_eq!(choices.len(), 2, "{choices:#?}");
    for (choice, (binding, parameter)) in
        choices.iter().zip([("sink", "report"), ("source", "load")])
    {
        assert_eq!(choice["binding"], binding);
        assert_eq!(choice["parameters"], json!([parameter]));
        assert_eq!(choice["effects"], json!([STDERR, STDOUT]));
    }
    // One binding in both slots is one choice, never a mixed pair.
    let same = &row(&graph, "demo.step", [show, show])["choices"];
    assert_eq!(same.as_array().unwrap().len(), 1);
    assert_eq!(same[0]["parameters"], json!(["load", "report"]));
    assert_eq!(same[0]["effects"], json!([STDOUT]));

    let path = Path::new("pipeline.spx");
    let canonical = format::canonical(&parse(&source, path).unwrap());
    let again = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(graph_of(&canonical), graph);
    assert!(canonical.contains("uses { callback.load, callback.report }"));
    assert!(canonical.contains("step(second, first, once)"));
    assert!(!canonical.contains("_spx_bound_"));
}

#[test]
fn a_target_may_have_the_name_of_the_other_parameter() {
    let source = r#"module demo.names;
@id("demo.pair") fn pair(f: fn(i64) -> i64, g: fn(i64) -> i64, x: i64) -> i64
    uses { callback.f, callback.g } { f(x) * 10 + g(x) }
@id("demo.f") fn f(x: i64) -> i64 { x + 1 }
@id("demo.g") fn g(x: i64) -> i64 { x + 2 }
@id("demo.main") fn main() -> i64 { pair(g, f, 1) }
"#;
    super::printing_web::default_prints(source, 32, "");
}

#[test]
fn refusals_name_the_helper_and_the_callback() {
    let source = pipeline();
    for (from, to, reason) in [
        (
            "uses { callback.load, callback.report }",
            "uses { callback.load }",
            "`step` must declare `callback.report`",
        ),
        (
            "    report(got)\n",
            "    got\n",
            "`callback.report` in `step`",
        ),
        ("let got =", "let report =", "hides the callback"),
        (
            "step(next, show, 1)",
            "step(next, loud, 1)",
            "step requires a statically named @id callback with the exact signature of `report`",
        ),
        (
            "step(next, show, 1)",
            "step(if true { next } else { show }, show, 1)",
            "exact signature of `load`",
        ),
        (
            "step(source, sink, 3)",
            "step(source, loud, 3)",
            "exact signature of `report`",
        ),
        (
            "step(second, first, once)",
            "step(second, next, once)",
            "only with its own callback `first` or `second`",
        ),
    ] {
        let shown = refused(&changed(&source, from, to), "SPX-E160").to_string();
        assert!(shown.contains(reason), "{to}: {shown}");
        assert!(!shown.contains("_spx_bound_"), "{shown}");
    }
    let three = r#"module demo.three;
@id("demo.all") fn all(a: fn(i64) -> i64, b: fn(i64) -> i64, c: fn(i64) -> i64, x: i64) -> i64
    uses { callback.a, callback.b, callback.c } { a(b(c(x))) }
@id("demo.main") fn main() -> i64 { 0 }
"#;
    let shown = refused(three, "SPX-E160").to_string();
    assert!(shown.contains("at most 2 callback effects"), "{shown}");

    let narrow = changed(
        &source,
        "fn main() -> i64 uses { process.stderr.write, process.stdout.write }",
        "fn main() -> i64 uses { process.stdout.write }",
    );
    // The full example has two independently forbidden calls. The computed
    // choice also needs stderr even though this particular run selects next.
    let wrapper_only = changed(
        &narrow,
        "if loud(false) { warn } else { next }",
        "if loud(false) { show } else { next }",
    );
    for (program, call) in [
        (&narrow, "`step(show, warn)`"),
        (&wrapper_only, "`twice(show, warn)`"),
    ] {
        let error = refused(program, "SPX-E102");
        let shown = error.to_string();
        assert!(shown.contains(call), "{shown}");
        assert!(shown.contains("add it to `main`"), "{shown}");
        let help = error.help.as_deref().unwrap();
        assert!(help.contains("callback `warn`"), "{help}");
    }
}

/// The name of a second callback cannot stand for a granted Rust effect.
#[test]
fn a_second_callback_cannot_claim_a_native_grant() {
    let source = r#"module demo.bridge;
permit { callback.registry }
@id("callback.host") interface RegistryHost permits { callback.registry } {
 @id("callback.dispatch") import rust fn dispatch(value:i64)->i64 effects {callback.registry} failure status "semaprax.rich-callback-registry.v1";
}
@id("demo.one") fn one(x:i64)->i64 {x}
@id("demo.direct") fn direct(x:i64)->i64 uses {callback.registry} {dispatch(x)}
@id("demo.pair") fn pair(f:fn(i64)->i64,g:fn(i64)->i64,x:i64)->i64 uses {callback.f,callback.g} {g(f(x))}
@id("app.main") fn main()->i64 uses {callback.registry} {pair(one,direct,1)}
"#;
    let graph = graph_of(source);
    let facts = row(&graph, "demo.pair", ["demo.one", "demo.direct"]);
    assert_eq!(facts["effects"], json!(["callback.registry"]));
    assert_eq!(facts["callbacks"][0]["effects"], json!([]));
    assert_eq!(facts["helper_effects"], json!([]));

    let claimed = source
        .replace("g:fn", "registry:fn")
        .replace("callback.g}", "callback.registry}")
        .replace("{g(f(x))}", "{registry(f(x))}");
    let shown = refused(&claimed, "SPX-E160").to_string();
    assert!(shown.contains("module permit"), "{shown}");
}

fn cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_host_without_one_of_the_grants_refuses_before_execution() {
    let source = r#"module demo.grant;
permit { process.stdout.write, random.read }
@id("demo.pair") fn pair(f: fn(i64) -> i64, g: fn(i64) -> i64, x: i64) -> i64
    uses { callback.f, callback.g } { g(f(x)) }
@id("demo.draw") fn draw(x: i64) -> i64 uses { random.read } {
    let id = host_uuid_v4();
    x + i64_from_usize(byte_len(bytes_as_slice(id)))
}
@id("demo.show") fn show(x: i64) -> i64 uses { process.stdout.write } { println("drawn"); x }
@id("demo.main") fn main() -> i64 uses { process.stdout.write, random.read } {
    println("before");
    pair(draw, show, 0) - 36
}
"#;
    let dir = TempDir::new("effect-pairs-grant");
    std::fs::write(dir.join("grant.spx"), source).unwrap();
    let denied = cli(dir.path(), &["run", "grant.spx"]);
    assert_eq!(denied.status.code(), Some(2));
    assert!(denied.stdout.is_empty());
    assert!(text(&denied.stderr).contains("--allow-random"));
    let granted = cli(dir.path(), &["run", "grant.spx", "--allow-random", "16"]);
    assert_eq!(granted.status.code(), Some(0), "{}", text(&granted.stderr));
    assert_eq!(text(&granted.stdout), "before\ndrawn\n");

    // A caller without a `uses` line gains the effects of both callbacks.
    let inferred = changed(
        source,
        "fn main() -> i64 uses { process.stdout.write, random.read }",
        "fn main() -> i64",
    );
    let program = parse(&inferred, Path::new("grant.spx")).unwrap();
    let main = program.functions.iter().find(|f| f.name == "main").unwrap();
    for effect in [STDOUT, "random.read"] {
        assert!(main.effects.iter().any(|known| known == effect), "{effect}");
    }
}

#[test]
fn another_module_imports_a_helper_with_two_callbacks() {
    let dir = TempDir::new("effect-pairs-project");
    std::fs::create_dir(dir.join("src")).unwrap();
    let app = r#"module example.app;
use function @id("example.pair") from example.helper as pair;
permit { process.stderr.write, process.stdout.write }
@id("example.out") fn emit(x: i64) -> i64 uses { process.stdout.write } { println("out"); x + 1 }
@id("example.err") fn warn(x: i64) -> i64 uses { process.stderr.write } { eprintln("err"); x * 2 }
@id("example.main") fn main() -> i64
    uses { process.stderr.write, process.stdout.write }
{
    pair(emit, warn, 1) - 4
}
"#;
    for (name, data) in [
        (
            "semaprax.toml",
            r#"schema = "semaprax.manifest.v1"

[package]
name = "effectpairs"
version = "0.1.0"

[modules]
entry = "example.app"
sources = ["src/app.spx", "src/helper.spx", "src/tests.spx"]
tests = ["example.tests"]

[exports]
web = ["example.main"]
"#,
        ),
        ("src/app.spx", app),
        (
            "src/helper.spx",
            r#"module example.helper;
@id("example.pair")
fn pair(f: fn(i64) -> i64, g: fn(i64) -> i64, x: i64) -> i64
    uses { callback.f, callback.g }
{ g(f(x)) }
"#,
        ),
        (
            "src/tests.spx",
            "module example.tests;\n@id(\"example.tests.main\") fn main() -> i64 { 0 }\n",
        ),
    ] {
        std::fs::write(dir.join(name), data).unwrap();
    }
    let formatted = cli(dir.path(), &["fmt", "."]);
    assert!(formatted.status.success(), "{}", text(&formatted.stderr));
    for native in engines() {
        let mut args = vec!["run", "."];
        args.extend(native.then_some("--native"));
        let output = cli(dir.path(), &args);
        assert!(output.status.success(), "{}", text(&output.stderr));
        assert_eq!(text(&output.stdout), "out\n", "native={native}");
        assert_eq!(text(&output.stderr), "err\n", "native={native}");
    }
    let narrow = changed(
        app,
        "uses { process.stderr.write, process.stdout.write }\n{",
        "uses { process.stdout.write }\n{",
    );
    std::fs::write(dir.join("src/app.spx"), narrow).unwrap();
    assert!(cli(dir.path(), &["fmt", "."]).status.success());
    let denied = cli(dir.path(), &["check", "."]);
    assert!(!denied.status.success());
    let errors = text(&denied.stderr);
    assert!(errors.contains("SPX-E102"), "{errors}");
    assert!(errors.contains(STDERR), "{errors}");
}

/// Each provider mode with a capability that it restricts.
const MODES: [(&str, &str); 4] = [
    ("clock.pinned", "clock.read"),
    ("fs.isolated", "fs.read"),
    ("fs.isolated", "fs.write"),
    ("network.http.recorded", "network.http"),
];

/// A restricted helper, an unrestricted one and a caller of both.
fn moded(permit: &str, restricted: &str, caller: &str) -> String {
    format!(
        r#"module demo.modes;
permit {{ {permit} }}
@id("demo.plain") fn plain(x: i64) -> i64 {{ x }}
@id("demo.held") fn held(x: i64) -> i64 uses {{ {restricted} }} {{ x + 1 }}
@id("demo.main") fn main() -> i64 {caller} {{ plain(held(1)) }}
"#
    )
}

fn effects_of<'a>(graph: &'a Value, id: &str) -> &'a Value {
    let nodes = graph["nodes"].as_array().unwrap();
    let node = nodes.iter().find(|node| node["id"] == id);
    &node.unwrap_or_else(|| panic!("{id}: {nodes:#?}"))["effects"]
}

#[test]
fn provider_mode_without_its_capability_is_refused() {
    for (mode, base) in MODES {
        let both = format!("{mode}, {base}");
        let uses = format!("uses {{ {both} }}");
        semaprax::check(&moded(&both, &both, &uses), "modes.spx").unwrap();

        // The permit of the module does not complete the row of a function.
        let shown = refused(&moded(&both, mode, &uses), "SPX-E164").to_string();
        assert!(shown.contains("function `held`"), "{shown}");
        assert!(shown.contains(&format!("`{mode}` in `uses`")), "{shown}");
        assert!(shown.contains(&format!("`{base}`")), "{shown}");

        let shown = refused(&moded(mode, mode, &uses), "SPX-E164").to_string();
        assert!(shown.contains("module `demo.modes`"), "{shown}");
        assert!(shown.contains(&format!("`{mode}` in `permit`")), "{shown}");
    }
    // The capability of another mode is no match.
    let other = "clock.pinned, fs.read";
    let uses = format!("uses {{ {other} }}");
    let shown = refused(&moded(other, other, &uses), "SPX-E164").to_string();
    assert!(shown.contains("without `clock.read`"), "{shown}");
}

#[test]
fn provider_mode_of_a_helper_must_be_declared_by_its_caller() {
    for (mode, base) in MODES {
        let both = format!("{mode}, {base}");
        let caller = format!("uses {{ {base} }}");
        let error = refused(&moded(&both, &both, &caller), "SPX-E102");
        let shown = error.to_string();
        assert!(shown.contains("call to `held`"), "{shown}");
        assert!(shown.contains(&format!("`{mode}`")), "{shown}");
        assert!(shown.contains("add it to `main`"), "{shown}");
        let help = error.help.as_deref().unwrap();
        // The help writes the row in order.
        let mut row = [mode, base];
        row.sort_unstable();
        let row = row.join(", ");
        assert!(help.contains(&format!("uses {{ {row} }}")), "{help}");

        let uses = format!("uses {{ {both} }}");
        let shown = refused(&moded(base, &both, &uses), "SPX-E101").to_string();
        assert!(shown.contains(&format!("uses `{mode}`")), "{shown}");
    }
}

#[test]
fn provider_mode_of_a_callback_reaches_the_caller_of_the_helper() {
    let source = r#"module demo.modes;
permit { clock.pinned, clock.read }
@id("demo.apply") fn apply(f: fn(i64) -> i64, x: i64) -> i64 uses { callback.f } { f(x) }
@id("demo.now") fn now(x: i64) -> i64 uses { clock.pinned, clock.read } { clock_read() + x }
@id("demo.main") fn main() -> i64 uses { clock.pinned, clock.read } { apply(now, 1) }
"#;
    semaprax::check(source, "modes.spx").unwrap();
    let graph = graph_of(source);
    let rows = graph["effect_instances"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_eq!(rows[0]["callback_id"], "demo.now");
    assert_eq!(rows[0]["effects"], json!(["clock.pinned", "clock.read"]));
    assert_eq!(rows[0]["helper_effects"], json!([]));

    let narrow = changed(
        source,
        "main() -> i64 uses { clock.pinned, clock.read }",
        "main() -> i64 uses { clock.read }",
    );
    let error = refused(&narrow, "SPX-E102");
    let shown = error.to_string();
    assert!(shown.contains("`apply(now)`"), "{shown}");
    assert!(shown.contains("`clock.pinned`"), "{shown}");
    let help = error.help.as_deref().unwrap();
    assert_eq!(
        help,
        "replace `uses { clock.read }` with `uses { clock.pinned, clock.read }`"
    );
}

#[test]
fn provider_mode_is_kept_by_the_formatter_and_the_graph() {
    let path = Path::new("modes.spx");
    for (mode, base) in MODES {
        let both = format!("{mode}, {base}");
        // A caller without a `uses` line gains the mode with the capability.
        let source = moded(&both, &both, "");
        semaprax::check(&source, path).unwrap();
        let canonical = format::canonical(&parse(&source, path).unwrap());
        assert!(
            canonical.contains(&format!("permit {{ {both} }}")),
            "{canonical}"
        );
        let uses = canonical.matches("uses {").count();
        let kept = canonical.matches(mode).count();
        assert_eq!((uses, kept), (2, 3), "{canonical}");
        let again = parse(&canonical, path).unwrap();
        assert_eq!(format::canonical(&again), canonical);

        let graph = graph_of(&source);
        assert_eq!(graph["permits"], json!([mode, base]));
        assert_eq!(effects_of(&graph, "demo.held"), &json!([mode, base]));
        assert_eq!(effects_of(&graph, "demo.plain"), &json!([]));
        let main = effects_of(&graph, "demo.main").as_array().unwrap();
        assert_eq!(main.len(), 2, "{main:?}");
        assert!(main.contains(&json!(mode)) && main.contains(&json!(base)));
        assert_eq!(graph_of(&canonical), graph);
    }
}

#[test]
fn vector_helpers_keep_scalar_callbacks_and_separate_grants() {
    let source = include_str!("../../examples/effectful-list/src/list.spx").replace(
        "module effectful.list;",
        "module effectful.list;\npermit { process.stdout.write, process.stderr.write }",
    ) + r#"
@id("demo.show") fn show(x: i64) -> i64 uses { process.stdout.write } { println("map"); x }
@id("demo.keep") fn keep(x: i64) -> bool uses { process.stderr.write } { eprintln("filter"); x > 0 }
@id("demo.main") fn main() -> i64 uses { process.stdout.write, process.stderr.write } {
    let input = vec_of<i64>(1, -2, 3);
    let mapped = map_effect(input, show);
    let kept = filter_effect(mapped, keep);
    vec_get<i64>(kept, 1usize)
}
"#;
    let program = semaprax::check(&source, "pipeline.spx").unwrap();
    let canonical = format::canonical(&program);
    semaprax::check(&canonical, "pipeline.spx").unwrap();
    let graph = graph_of(&source);
    let rows = graph["effect_instances"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (helper, target, grant) in [
        ("effectful.list.map_effect", "demo.show", STDOUT),
        ("effectful.list.filter_effect", "demo.keep", STDERR),
    ] {
        let facts = rows.iter().find(|r| r["template_id"] == helper).unwrap();
        assert_eq!(facts["callback_id"], target);
        assert_eq!(facts["effects"], json!([grant]));
    }
    refused(
        &changed(
            &source,
            "map_effect(input, show)",
            "map_effect(input, keep)",
        ),
        "SPX-E160",
    );
    refused(
        &changed(
            &source,
            "main() -> i64 uses { process.stdout.write, process.stderr.write }",
            "main() -> i64 uses { process.stderr.write }",
        ),
        "SPX-E102",
    );
    refused(
        &changed(&source, "-> Vec<i64>", "-> Vec<string>"),
        "SPX-E160",
    );
}

#[test]
fn provider_mode_manifest_and_standalone_targets() {
    use semaprax::capability_manifest::{generate, verify_envelope_against_source};
    let dir = TempDir::new("provider-mode-manifest");
    let source = dir.join("modes.spx");
    for (mode, base) in MODES {
        let both = format!("{mode}, {base}");
        std::fs::write(&source, moded(&both, &both, &format!("uses {{ {both} }}"))).unwrap();
        let envelope = generate(&source, &Default::default()).unwrap();
        verify_envelope_against_source(&envelope, &source).unwrap();
        let value: Value = serde_json::from_str(&envelope).unwrap();
        let rows = value["payload"]["language_effects"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let row = rows.iter().find(|row| row["effect"] == mode).unwrap();
        assert_eq!(row["targets"]["interpreter"], "host_bound");
        assert_eq!(row["targets"]["wasm"], "unsupported");
        let native = if mode == "network.http.recorded" {
            "host_bound"
        } else {
            "unsupported"
        };
        assert_eq!(row["targets"]["native"], native);
        for target in ["native", "web"] {
            let result = cli(
                dir.path(),
                &["build", "modes.spx", "--target", target, "-o", "denied"],
            );
            assert!(!result.status.success());
            let errors = text(&result.stderr);
            assert!(errors.contains("SPX-E164"), "{mode} {target} {errors}");
            assert!(!dir.join("denied").exists());
        }
    }
}
