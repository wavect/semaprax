//! Lint warnings of a Project that runs as one joined program.
use super::*;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "joined-editor"
version = "0.1.0"

[modules]
entry = "joined.app"
sources = ["src/app.spx", "src/parser.spx", "src/tests.spx"]
tests = ["joined.tests"]

[exports]
web = ["joined.app.main"]
"#;
/// The clause of `grow` is false. A multibyte comment precedes the findings.
const APP: &str = r#"module joined.app;
use function @id("joined.parser.field") from joined.parser as field;
use function @id("joined.parser.count") from joined.parser as count;
use function @id("joined.parser.even") from joined.parser as even;
use function @id("joined.parser.same") from joined.parser as same;

// 😀 before every range of this file and of the next one.
@id("joined.app.settings")
record Settings {
    @id("joined.app.settings.retries")
    retries: i64,
    @id("joined.app.settings.delay")
    delay: i64,
}

@id("joined.app.describe")
fn describe(entries: borrow Vec<i64>) -> Result<Settings, i64>
{
    let retries = field(entries, 7);
    match retries {
        Some(found) => Ok(Settings { retries: found, delay: 1 }),
        None => Ok(Settings { retries: 0, delay: 0 }),
    }
}

@id("joined.app.grow")
fn grow(x: i64) -> i64
    ensures '😀' == '😀' && result > x
{
    x
}

@id("joined.app.main")
fn main() -> i64
{
    let entries = vec_of<i64>(3, 4);
    let known = match describe(entries) { Ok(settings) => settings.retries, Err(code) => code, };
    let evens = count<i64>(vec_of<i64>(3, 4), even);
    let flags = count<bool>(vec_of<bool>(true, false), same);
    known + evens + flags
}
"#;
/// Two instances of `count` show its one finding.
const PARSER: &str = r#"module joined.parser;

// 😀
@id("joined.parser.field")
fn field(entries: borrow Vec<i64>, key: i64) -> Option<i64>
{
    let first = vec_get<i64>(entries, 0usize);
    if first == key { Option<i64>::Some { value: vec_get<i64>(entries, 1usize) } } else { Option<i64>::None {} }
}

@id("joined.parser.count")
fn count<T>(values: own Vec<T>, keep: fn(T) -> bool) -> i64
{
    let index = 0usize;
    let unread = index + 1usize;
    if keep(values[index]) { 1 } else { 0 }
}

@id("joined.parser.same")
fn same(value: bool) -> bool
{
    value
}

@id("joined.parser.even")
fn even(value: i64) -> bool
{
    value % 2 == 0
}
"#;
const TESTS: &str =
    "module joined.tests;\n\n@id(\"joined.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";

fn canonical(source: &str) -> String {
    semaprax::formatted_in_project(source, "sample.spx").unwrap()
}

/// `source` with one replacement that must apply, in canonical form.
fn edited(source: &str, from: &str, to: &str) -> String {
    let text = source.replace(from, to);
    assert_ne!(text, source, "{from}");
    canonical(&text)
}

struct Joined {
    folder: TempDir,
    app: String,
    parser: String,
}

impl Joined {
    fn new(label: &str, app: &str, parser: &str) -> Self {
        let folder = TempDir::new(label);
        std::fs::create_dir(folder.join("src")).unwrap();
        for (path, text) in [
            ("semaprax.toml", MANIFEST.to_owned()),
            ("src/app.spx", canonical(app)),
            ("src/parser.spx", canonical(parser)),
            ("src/tests.spx", TESTS.to_owned()),
        ] {
            std::fs::write(folder.join(path), text).unwrap();
        }
        let app = uri(&folder.join("src/app.spx"));
        let parser = uri(&folder.join("src/parser.spx"));
        Self {
            folder,
            app,
            parser,
        }
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.folder.join(path)).unwrap()
    }

    /// What the command line prints for the saved file `path`.
    fn printed(&self, path: &str) -> Value {
        own(
            &printed(&self.folder.join("semaprax.toml"), |path| self.read(path)),
            path,
        )
    }
}

fn own(rows: &[(String, Value)], path: &str) -> Value {
    let own = rows.iter().filter(|(place, _)| place == path);
    json!(own.map(|(_, row)| row.clone()).collect::<Vec<_>>())
}

/// Send a change without waiting for what it publishes.
fn send(session: &mut Session, uri: &str, version: i64, text: &str) {
    session.tell(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
    );
}

fn codes(rows: &Value) -> Vec<&str> {
    let rows = rows.as_array().unwrap().iter();
    rows.filter_map(|row| row["code"].as_str()).collect()
}

fn advises(rows: &Value) -> bool {
    codes(rows).iter().any(|code| code.starts_with("SPX-LINT"))
}

#[test]
fn language_server_lints_a_joined_project_like_the_command_line() {
    let project = Joined::new("language-server joined", APP, PARSER);
    let mut session = Session::start(Some(project.folder.path()));
    let source = project.read("src/app.spx");
    let app = session.open(&project.app, &source);
    assert_eq!(app, project.printed("src/app.spx"));
    let parser = session.diagnostics(&project.parser);
    assert_eq!(parser, project.printed("src/parser.spx"));
    for code in ["SPX-LINT024", "SPX-S114"] {
        let found = codes(&app).into_iter().filter(|own| *own == code);
        assert_eq!(found.count(), 1, "{app:#}");
    }
    let unread = codes(&parser).into_iter().filter(|c| *c == "SPX-LINT014");
    assert_eq!(unread.count(), 1, "{parser:#}");

    // An edit would have to choose between the joined text and the files.
    let provider = project.read("src/parser.spx");
    let rows = session.open(&project.parser, &provider);
    for (uri, rows) in [(&project.app, &app), (&project.parser, &rows)] {
        assert_eq!(quick_fixes(&mut session, uri, rows), Vec::<Value>::new());
    }
    session.stop();
    assert_eq!(project.read("src/app.spx"), source);
    assert_eq!(project.read("src/parser.spx"), provider);
}

#[test]
fn language_server_lints_the_first_match_example_like_the_command_line() {
    let folder = TempDir::new("language-server first match");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/first-match");
    std::fs::create_dir(folder.join("src")).unwrap();
    let sources = [
        "src/app.spx",
        "src/records.spx",
        "src/search.spx",
        "src/tests.spx",
    ];
    for file in sources.iter().chain(&["semaprax.toml"]) {
        std::fs::copy(example.join(file), folder.join(file)).unwrap();
    }
    let read = |path: &str| std::fs::read_to_string(folder.join(path)).unwrap();
    let expected = printed(&folder.join("semaprax.toml"), read);
    let mut session = Session::start(Some(folder.path()));
    for path in sources {
        let rows = session.open(&uri(&folder.join(path)), &read(path));
        assert_eq!(rows, own(&expected, path), "{path}");
    }
    session.stop();
}

#[test]
fn language_server_joins_the_open_texts_and_not_the_saved_ones() {
    let project = Joined::new("language-server joined overlay", APP, PARSER);
    let source = project.read("src/app.spx");
    let provider = project.read("src/parser.spx");
    let mut session = Session::start(Some(project.folder.path()));
    let first = session.open(&project.app, &source);
    let second = session.open(&project.parser, &provider);

    // Of a burst, the last text has the last report.
    let repaired = edited(
        APP,
        "None => Ok(Settings { retries: 0, delay: 0 })",
        "None => Err(1)",
    );
    send(&mut session, &project.app, 2, &source);
    send(&mut session, &project.app, 3, &repaired);
    let last = session.receive(|message| {
        message["params"]["uri"] == project.app.as_str() && message["params"]["version"] == 3
    });
    let rows = &last["params"]["diagnostics"];
    assert!(!codes(rows).contains(&"SPX-LINT024"), "{rows:#}");
    assert!(codes(rows).contains(&"SPX-S114"), "{rows:#}");
    assert_eq!(session.change(&project.app, 4, &source), first);
    assert_eq!(session.diagnostics(&project.parser), second);

    // An unsaved change of a provider refuses the document that imports it.
    for (version, (from, to)) in (2..).step_by(2).zip([
        (
            "fn even(value: i64) -> bool",
            "fn even(value: bool) -> bool",
        ),
        ("@id(\"joined.parser.even\")", "@id(\"joined.parser.odd\")"),
    ]) {
        let mut changed = PARSER.replace(from, to);
        assert_ne!(changed, PARSER);
        if to.starts_with("fn") {
            changed = changed.replace("value % 2 == 0", "value");
        }
        send(&mut session, &project.parser, version, &canonical(&changed));
        let app = session.diagnostics(&project.app);
        let parser = session.diagnostics(&project.parser);
        assert!(!advises(&app) && !advises(&parser), "{app:#}\n{parser:#}");
        let errors = [&app, &parser]
            .into_iter()
            .flat_map(|rows| rows.as_array().unwrap())
            .filter(|row| row["severity"] == 1);
        assert_ne!(errors.count(), 0, "{app:#}\n{parser:#}");
        send(&mut session, &project.parser, version + 1, &provider);
        assert_eq!(session.diagnostics(&project.app), first);
        assert_eq!(session.diagnostics(&project.parser), second);
    }

    // Saved text that the open documents replace has no say.
    std::fs::write(project.folder.join("src/app.spx"), "module joined.app; fn").unwrap();
    std::fs::write(project.folder.join("src/parser.spx"), TESTS).unwrap();
    let saved = json!({"textDocument": {"uri": project.app}});
    session.tell("textDocument/didSave", saved.clone());
    assert_eq!(session.diagnostics(&project.app), first);
    assert_eq!(session.diagnostics(&project.parser), second);

    // Without a usable text of the provider there is no advice on its importer.
    session.tell(
        "textDocument/didChange",
        json!({"textDocument": {"uri": project.parser, "version": 9}, "contentChanges": []}),
    );
    assert_eq!(codes(&session.diagnostics(&project.app)), ["SPX-I001"]);
    assert!(!advises(&session.diagnostics(&project.parser)));
    session.stop();
}

#[test]
fn language_server_says_that_joined_warnings_are_missing() {
    let mut app = APP.to_owned();
    for function in 0..30 {
        app.push_str(&format!(
            "\n@id(\"joined.app.many{function}\")\nfn many{function}(value: i64) -> i64\n{{\n"
        ));
        for name in 0..20 {
            app.push_str(&format!("    let spare{name} = {name};\n"));
        }
        app.push_str("    value\n}\n");
    }
    let project = Joined::new("language-server joined limit", &app, PARSER);
    let mut session = Session::start(Some(project.folder.path()));
    let rows = session.open(&project.app, &project.read("src/app.spx"));
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 512);
    let (last, shown) = rows.split_last().unwrap();
    assert!(shown.iter().all(|row| row["code"].is_string()));
    assert_eq!(last["code"], Value::Null);
    let message = last["message"].as_str().unwrap();
    assert!(message.contains("the rest are not shown"), "{message}");
    session.stop();
}

/// The findings inside a dependency belong to its own Project.
#[test]
fn language_server_lints_a_joined_project_beside_a_library() {
    let folder = TempDir::new("language-server joined library");
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("benchmarks/cross-language-v1/ailang/pipeline/bundled");
    std::fs::create_dir(folder.join("src")).unwrap();
    for file in ["semaprax.toml", "src/app.spx", "src/tests.spx"] {
        std::fs::copy(example.join(file), folder.join(file)).unwrap();
    }
    let path = folder.join("src/app.spx");
    let app = uri(&path);
    let saved = std::fs::read_to_string(&path).unwrap();
    let changed = edited(
        &saved,
        "    value + 1\n",
        "    let spare = 1;\n    value + 1\n",
    );
    let mut session = Session::start(Some(folder.path()));
    assert!(!codes(&session.open(&app, &saved)).contains(&"SPX-LINT003"));
    let rows = session.change(&app, 2, &changed);
    assert!(codes(&rows).contains(&"SPX-LINT003"), "{rows:#}");
    session.stop();

    std::fs::write(&path, &changed).unwrap();
    let read = |path: &str| std::fs::read_to_string(folder.join(path)).unwrap();
    let expected = printed(&folder.join("semaprax.toml"), read);
    assert_eq!(rows, own(&expected, "src/app.spx"));
}
