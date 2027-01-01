//! Lint warnings and quick fixes beside the output of `check --lint --json`.
use super::*;

#[path = "joined.rs"]
mod joined;

/// `😀` moves the UTF-16 columns away from the byte offsets.
const SOURCE: &str = r#"module demo;
@id("demo.half") fn half(n: i64) -> i64 requires n >= 0 { n / 2 }
@id("demo.busy") fn busy(n: i64) -> i64 {
    let mut total = 0;
    n;
    let _kept = 5;
    let sign = "😀"; total = half(-1);
    if n > 1 && n < 0 { total += 1; }
    if sign == "x" { total } else { total + _kept }
}
@id("demo.idle") fn idle(n: i64) -> i64 {
    let spare = 4;
    n
}
@id("demo.main") fn main() -> i64 { 0 }
"#;

/// The rows of `check --lint --json` in the form of published diagnostics.
fn printed(path: &Path, source: impl Fn(&str) -> String) -> Vec<(String, Value)> {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(path)
        .args(["--lint", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8([output.stderr, output.stdout].concat()).unwrap();
    let rows = text.lines().map(|line| serde_json::from_str(line).unwrap());
    rows.filter(|row: &Value| row["code"].is_string())
        .map(|row| {
            let path = row["path"].as_str().unwrap().to_owned();
            let text = source(&path);
            let at = |offset: &Value| {
                let before = &text[..offset.as_u64().unwrap() as usize];
                let line = before.matches('\n').count();
                let start = before.rfind('\n').map_or(0, |index| index + 1);
                json!({"line": line, "character": before[start..].encode_utf16().count()})
            };
            let message = match row["help"].as_str() {
                Some(help) => format!("{}\nhelp: {help}", row["message"].as_str().unwrap()),
                None => row["message"].as_str().unwrap().to_owned(),
            };
            let place = &row["location"];
            let shown = json!({
                "range": {"start": at(&place["start"]), "end": at(&place["end"])},
                "severity": 2, "code": row["code"], "source": "semaprax", "message": message,
            });
            (path, shown)
        })
        .collect()
}

fn quick_fixes(session: &mut Session, uri: &str, rows: &Value) -> Vec<Value> {
    let everything = json!({"start": {"line": 0, "character": 0},
        "end": {"line": 9999, "character": 0}});
    let params = json!({"textDocument": {"uri": uri}, "range": everything,
        "context": {"diagnostics": rows}});
    let mut answer = session.ask("textDocument/codeAction", params);
    let Value::Array(actions) = answer["result"].take() else {
        panic!("{answer}")
    };
    actions
}

#[test]
fn language_server_lints_a_file_like_the_command_line() {
    let folder = TempDir::new("language-server lint");
    let file = folder.join("demo.spx");
    std::fs::write(&file, SOURCE).unwrap();
    let expected: Vec<_> = printed(&file, |_| SOURCE.to_owned())
        .into_iter()
        .map(|(_, row)| row)
        .collect();
    let codes: Vec<_> = expected.iter().map(|row| row["code"].clone()).collect();
    for code in ["001", "002", "003", "016", "020"] {
        assert!(
            codes.contains(&json!(format!("SPX-LINT{code}"))),
            "{codes:?}"
        );
    }
    let mut session = Session::start(None);
    let rows = session.open(URI, SOURCE);
    assert_eq!(rows, json!(expected));

    // Each fix removes its own finding and leaves the others.
    let actions = quick_fixes(&mut session, URI, &rows);
    assert_eq!(actions.len(), 3, "{actions:#?}");
    for (version, (action, (code, before, after))) in (2..).zip(actions.iter().zip([
        ("SPX-LINT001", "    n;\n", ""),
        ("SPX-LINT002", "_kept", "kept"),
        ("SPX-LINT003", "let spare", "let _spare"),
    ])) {
        assert_eq!(action["kind"], "quickfix");
        assert_eq!(action["diagnostics"][0]["code"], code);
        let mut fixed = SOURCE.to_owned();
        // From the last edit to the first, so no range moves.
        let edits = action["edit"]["changes"][URI].as_array().unwrap();
        for edit in edits.iter().rev() {
            fixed = apply(&fixed, edit);
        }
        assert_eq!(fixed, SOURCE.replace(before, after));
        let left = session.change(URI, version, &fixed);
        assert_eq!(left.as_array().unwrap().len(), expected.len() - 1);
    }
    session.stop();
}

#[test]
fn language_server_lints_a_project_like_the_command_line() {
    let folder = TempDir::new("language-server lint project");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    std::fs::create_dir(folder.join("src")).unwrap();
    for file in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(file), folder.join(file)).unwrap();
    }
    // One finding in each of two files; the second one follows an import.
    let core = folder.join("src/core.spx");
    let provider = std::fs::read_to_string(&core).unwrap()
        + "\n@id(\"calculator.spare\")\nfn spare(n: i64) -> i64\n{\n    n;\n    n\n}\n";
    std::fs::write(&core, &provider).unwrap();
    let app = folder.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap()
        + "\n@id(\"calculator.broken\")\nfn broken() -> i64\n{\n    divide(1, 0)\n}\n";
    std::fs::write(&app, &source).unwrap();

    let read = |path: &str| std::fs::read_to_string(folder.join(path)).unwrap();
    let expected = printed(&folder.join("semaprax.toml"), read);
    // The two findings, and `divide`'s clause that `broken` is run into.
    assert_eq!(expected.len(), 3, "{expected:#?}");
    let mut session = Session::start(Some(folder.path()));
    let (app, core) = (uri(&app), uri(&core));
    let mut shown = vec![("src/app.spx", session.open(&app, &source))];
    shown.push(("src/core.spx", session.diagnostics(&core)));
    for (path, rows) in &shown {
        let own = expected.iter().filter(|(place, _)| place == path);
        let own: Vec<_> = own.map(|(_, row)| row.clone()).collect();
        assert_eq!(*rows, json!(own), "{path}");
    }

    let rows = session.open(&core, &provider);
    let actions = quick_fixes(&mut session, &core, &rows);
    assert_eq!(actions.len(), 1, "{actions:#?}");
    let edit = &actions[0]["edit"]["changes"][&core][0];
    let fixed = apply(&provider, edit);
    assert_eq!(fixed, provider.replace("    n;\n", ""));
    let refuted: Vec<_> = expected
        .iter()
        .filter(|(_, row)| row["code"] == "SPX-S114")
        .map(|(_, row)| row.clone())
        .collect();
    assert_eq!(refuted.len(), 1, "{expected:#?}");
    assert_eq!(session.change(&core, 2, &fixed), json!(refuted));
    session.stop();
}

/// A clause that a run refutes is published beside the lint findings.
#[test]
fn language_server_warns_of_a_refuted_clause_like_the_command_line() {
    const REFUTED: &str = r#"module demo;
@id("demo.next") fn next(n: i64) -> i64 requires n >= 0 && n <= 10 ensures result > 100 { n + 1 }
@id("demo.main") fn main() -> i64 { 0 }
"#;
    let folder = TempDir::new("language-server refuted");
    let file = folder.join("demo.spx");
    std::fs::write(&file, REFUTED).unwrap();
    let expected: Vec<_> = printed(&file, |_| REFUTED.to_owned())
        .into_iter()
        .map(|(_, row)| row)
        .collect();
    assert!(
        expected.iter().any(|row| row["code"] == "SPX-S114"),
        "{expected:?}"
    );
    let mut session = Session::start(None);
    assert_eq!(session.open(URI, REFUTED), json!(expected));
    session.stop();
}
