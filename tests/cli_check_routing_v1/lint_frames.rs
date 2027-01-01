//! `check --lint --frames`: the self calls that keep a frame, and what the
//! interpreter does with the same functions at depth.
use super::*;
use serde_json::Value;

const FUNCTIONS: &str = r#"
@id("f.total") fn total(n: i64, acc: i64) -> i64 { if n == 0 { acc } else { total(n - 1, acc + n) } }
@id("f.sum") fn sum(n: i64) -> i64 { if n == 0 { 0 } else { n + sum(n - 1) } }
@id("f.kept") fn kept(n: i64, acc: i64) -> i64 ensures result >= acc { if n == 0 { acc } else { kept(n - 1, acc + n) } }
@id("f.inner") fn inner(n: i64, acc: i64) -> i64 { if n == 0 { acc } else { inner(n - 1, inner(0, acc + n)) } }
@id("f.pair") fn pair(n: i64) -> i64 { if n < 2 { n } else { pair(n - 1) + pair(n - 2) } }
@id("f.owned") fn owned(n: i64) -> i64 { let text = "ab"; if n == 0 { string_len(text) } else { owned(n - 1) } }
"#;

fn report(root: &Path, input: &str) -> Value {
    let arguments = [input, "--lint", "--frames", "--json"];
    let result = cli(root, &arguments);
    let text = String::from_utf8(result.stdout.clone()).unwrap();
    assert!(result.status.success(), "{text}");
    assert!(result.stderr.is_empty());
    assert!(!text.contains("SPX-"), "{text}");
    same_result(&result, &cli(root, &arguments));
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["schema"], "semaprax.frame-advice.v1");
    assert_eq!(report["frame_limit"], 256);
    report
}

fn of_source(root: &Path, source: &str) -> Value {
    fs::write(root.join("main.spx"), source).unwrap();
    report(root, "main.spx")
}

/// The function, the reason and the marked text of each call.
fn calls(root: &Path, report: &Value) -> Vec<(String, String, String)> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let rows = report["calls"].as_array().unwrap().iter();
    rows.map(|row| {
        let source = fs::read_to_string(root.join(row["path"].as_str().unwrap())).unwrap();
        let at = |name: &str| row["location"][name].as_u64().unwrap() as usize;
        let before = &source[..at("start")];
        assert_eq!(before.matches('\n').count() + 1, at("line"), "{row}");
        let marked = source[at("start")..at("end")].to_owned();
        (text(&row["function"]), text(&row["reason"]), marked)
    })
    .collect()
}

fn expect(rows: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    let owned = |&(id, reason, call): &(&str, &str, &str)| (id.into(), reason.into(), call.into());
    rows.iter().map(owned).collect()
}

#[test]
fn lint_frames_name_each_retaining_call_and_its_reason() {
    let root = fixture();
    let source = format!(
        "module p.frames;\npermit {{ process.args.read }}\n{FUNCTIONS}\
         @id(\"f.act\") fn act(n: i64) -> i64 uses {{ process.args.read }} {{ if n == 0 {{ 0 }} else {{ act(n - 1) }} }}\n\
         @id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let found = of_source(&root, &source);
    assert_eq!(
        calls(&root, &found),
        expect(&[
            ("f.sum", "after_call", "sum(n - 1)"),
            ("f.kept", "postcondition", "kept(n - 1, acc + n)"),
            ("f.inner", "after_call", "inner(0, acc + n)"),
            ("f.pair", "after_call", "pair(n - 1)"),
            ("f.pair", "after_call", "pair(n - 2)"),
            ("f.owned", "owned_value", "owned(n - 1)"),
            ("f.act", "effects", "act(n - 1)"),
        ])
    );
    let human = cli(&root, &["main.spx", "--lint", "--frames"]);
    assert!(human.status.success() && human.stderr.is_empty());
    let human = String::from_utf8(human.stdout).unwrap();
    assert_eq!(human.matches("advice[after_call]").count(), 4, "{human}");
    assert!(human.contains("self calls that keep a frame 7, shown 7, omitted 0\n"));
    assert!(human.contains(
        "all active calls share a budget of 256 frames, so a deep input can exhaust the budget"
    ));
    // No other report mentions the advice.
    let plain = cli(&root, &["main.spx", "--lint"]);
    let plain = String::from_utf8([plain.stdout, plain.stderr].concat()).unwrap();
    assert!(!plain.contains("advice") && !plain.contains("keep a frame"));
    assert_eq!(fs::read_to_string(root.join("main.spx")).unwrap(), source);
    fs::remove_dir_all(root).unwrap();
}

/// A reported call costs a frame only while it is active: `inner` is reported,
/// but its retaining call never nests, so it runs at any depth.
#[test]
fn lint_frames_agree_with_the_depth_that_the_interpreter_reaches() {
    let root = fixture();
    let path = root.join("run.spx");
    let run = |call: &str| {
        let main = format!("@id(\"app.main\") fn main() -> i64 {{ {call} }}\n");
        fs::write(&path, format!("module p.run;\n{FUNCTIONS}{main}")).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.arg("run").arg(&path).output().unwrap()
    };
    let value = |call: &str| {
        let result = run(call);
        assert!(result.status.success(), "{call}: {result:?}");
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    for call in ["total(10, 0)", "sum(10)", "kept(10, 0)", "inner(10, 0)"] {
        assert_eq!(value(call), "55", "{call}");
    }
    assert_eq!(value("pair(10)"), "55");
    assert_eq!(value("owned(10)"), "2");
    assert_eq!(value("total(1000, 0)"), "500500");
    assert_eq!(value("inner(1000, 0)"), "500500");
    for call in ["sum(1000)", "kept(1000, 0)", "pair(1000)", "owned(1000)"] {
        let result = run(call);
        assert!(!result.status.success(), "{call}");
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains("256"), "{call}: {error}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// Missing progress is `SPX-LINT018`; the frame advice says nothing about it.
#[test]
fn lint_frames_stay_apart_from_missing_progress() {
    let root = fixture();
    for (argument, endless) in [("n", 1), ("n - 1", 0)] {
        let source = format!(
            "module p.r;\n@id(\"r\") fn r(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ 1 + r({argument}) }} }}\n\
             @id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
        );
        let rows = lint_rows(&root, &source);
        let found = rows.iter().filter(|row| row["code"] == "SPX-LINT018");
        assert_eq!(found.count(), endless);
        let found = of_source(&root, &source);
        let call = format!("r({argument})");
        assert_eq!(
            calls(&root, &found),
            expect(&[("r", "after_call", call.as_str())])
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_frames_bound_the_output_and_refuse_misuse() {
    let root = fixture();
    let mut source = String::from("module p.many;\n");
    for index in 0..70 {
        source += &format!(
            "@id(\"f{index}\") fn f{index}(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ 1 + f{index}(n - 1) }} }}\n"
        );
    }
    source += "@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let found = of_source(&root, &source);
    assert_eq!(
        (&found["total"], &found["shown"], &found["omitted"]),
        (&70.into(), &64.into(), &6.into())
    );
    assert_eq!(found["calls"].as_array().unwrap().len(), 64);
    for arguments in [
        &["main.spx", "--lint", "--frames", "--fatal-warnings"][..],
        &["main.spx", "--lint", "--json", "--frames"][..],
    ] {
        assert_eq!(cli(&root, arguments).status.code(), Some(2));
    }
    let broken = source.replace("fn main() -> i64 { 0 }", "fn main() -> i64 { true }");
    fs::write(root.join("main.spx"), broken).unwrap();
    let refused = cli(&root, &["main.spx", "--lint", "--frames", "--json"]);
    assert_eq!(refused.status.code(), Some(1));
    let refused = String::from_utf8(refused.stdout).unwrap();
    assert!(refused.contains("\"code\":\"SPX-") && !refused.contains("frame-advice"));
    fs::remove_dir_all(root).unwrap();
}

/// `walk` of `frames.app` calls a function of another module with the same
/// name, which is no self call. The second Project runs as one joined program.
#[test]
fn lint_frames_follow_identities_across_a_project() {
    let manifest = r#"schema = "semaprax.manifest.v1"

[package]
name = "frames"
version = "0.1.0"

[modules]
entry = "frames.app"
sources = ["src/app.spx", "src/steps.spx", "src/tests.spx"]
tests = ["frames.tests"]

[exports]
web = ["frames.app.main"]
"#;
    let app = r#"module frames.app;
use function @id("frames.steps.walk") from frames.steps as step;

@id("frames.app.walk")
fn walk(n: i64) -> i64
{
    1 + step(n)
}

@id("frames.app.main")
fn main() -> i64
{
    walk(3)
}
"#;
    let steps = r#"module frames.steps;

@id("frames.steps.walk")
fn walk(n: i64) -> i64
{
    if n == 0 { 0 } else { 1 + walk(n - 1) }
}
"#;
    let vector = r#"
@id("frames.steps.first")
fn first(entries: borrow Vec<i64>) -> i64
{
    vec_get<i64>(entries, 0usize)
}
"#;
    let tests =
        "module frames.tests;\n\n@id(\"frames.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    for steps in [steps.to_owned(), format!("{steps}{vector}")] {
        let root = fixture();
        fs::create_dir(root.join("src")).unwrap();
        for (path, text) in [
            ("semaprax.toml", manifest),
            ("src/app.spx", app),
            ("src/steps.spx", steps.as_str()),
            ("src/tests.spx", tests),
        ] {
            fs::write(root.join(path), text).unwrap();
        }
        let fmt = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["fmt", "."])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(fmt.status.success(), "{fmt:?}");
        let found = report(&root, "semaprax.toml");
        assert_eq!(
            calls(&root, &found),
            expect(&[("frames.steps.walk", "after_call", "walk(n - 1)")])
        );
        assert_eq!(found["calls"][0]["path"], "src/steps.spx");
        assert_eq!(found["calls"][0]["name"], "walk");
        assert_eq!(report(&root, ".")["calls"], found["calls"]);
        // A file with imports is read through its Project, alone.
        assert_eq!(report(&root, "src/app.spx")["total"], 0);
        fs::remove_dir_all(root).unwrap();
    }
}
