//! Diagnostics that name the declaration which set the expectation, through
//! the real command. Diagnostics without one keep their exact bytes.
use crate::temp_dir::TempDir;
use semaprax::diagnostic::related::{inspect, Table};
use semaprax::diagnostic::Diagnostic;
use serde_json::{json, Value};
use std::num::NonZeroU32;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

const SOURCE: &str = r#"module demo;

@id("demo.add")
fn add(
    left: i64,
    right: i64
) -> i64 {
    left + right
}

@id("demo.scale")
class Scale {
    @id("demo.scale.by")
    by: i64,
    @id("demo.scale.apply")
    fn apply(
        self: Scale,
        value: i64
    ) -> i64 {
        value * self.by
    }
}

@id("demo.main")
fn main() -> i64 {
    let mut n = 0;
    if n == 0 {
        n = true;
    }
    let total: i64 =
        false;
    let near: i64 = false;
    let scale = Scale { by: 2 };
    add(1, true) + scale.apply(true)
}
"#;

const JSON_REPORT: &str = r#"{"code":"SPX-U102","severity":"error","message":"assigned value type `bool` does not exactly match binding type `i64`","path":"demo.spx","location":{"line":28,"column":13,"start":382,"end":386},"help":null,"related":[{"path":"demo.spx","line":26,"column":13,"label":"`n` is declared here"}]}
{"code":"SPX-T232","severity":"error","message":"declared binding type `i64` does not accept value type `bool`","path":"demo.spx","location":{"line":31,"column":9,"start":423,"end":428},"help":null,"related":[{"path":"demo.spx","line":30,"column":9,"label":"`total` is declared here"}]}
{"code":"SPX-T232","severity":"error","message":"declared binding type `i64` does not accept value type `bool`","path":"demo.spx","location":{"line":32,"column":21,"start":450,"end":455},"help":null}
{"code":"SPX-T205","severity":"error","message":"argument `right` to `add` expects i64, received bool","path":"demo.spx","location":{"line":34,"column":12,"start":501,"end":505},"help":null,"related":[{"path":"demo.spx","line":6,"column":5,"label":"`right` is declared here"}]}
{"code":"SPX-T205","severity":"error","message":"argument `value` to `apply` expects i64, received bool","path":"demo.spx","location":{"line":34,"column":32,"start":521,"end":525},"help":null,"related":[{"path":"demo.spx","line":18,"column":9,"label":"`value` is declared here"}]}
"#;

const HUMAN_REPORT: &str = "\
error[SPX-U102]: assigned value type `bool` does not exactly match binding type `i64` at demo.spx:28:13
\x20 related: 26:13 `n` is declared here
error[SPX-T232]: declared binding type `i64` does not accept value type `bool` at demo.spx:31:9
\x20 related: 30:9 `total` is declared here
error[SPX-T232]: declared binding type `i64` does not accept value type `bool` at demo.spx:32:21
error[SPX-T205]: argument `right` to `add` expects i64, received bool at demo.spx:34:12
\x20 related: 6:5 `right` is declared here
error[SPX-T205]: argument `value` to `apply` expects i64, received bool at demo.spx:34:32
\x20 related: 18:9 `value` is declared here
";

fn check(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(directory)
        .arg("check")
        .args(args)
        .output()
        .unwrap()
}

fn rows(output: &Output) -> Vec<Value> {
    let text = std::str::from_utf8(&output.stdout).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn type_errors_name_the_declaration_that_set_the_expectation() {
    let work = TempDir::new("related-locations");
    std::fs::write(work.join("demo.spx"), SOURCE).unwrap();

    let output = check(&work, &["demo.spx", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let related = |line: usize, column: usize, name: &str| {
        json!([{
            "path": "demo.spx", "line": line, "column": column,
            "label": format!("`{name}` is declared here"),
        }])
    };
    let found: Vec<_> = rows(&output)
        .into_iter()
        .map(|row| (row["code"].clone(), row["related"].clone()))
        .collect();
    assert_eq!(
        found,
        [
            (json!("SPX-U102"), related(26, 13, "n")),
            (json!("SPX-T232"), related(30, 9, "total")),
            // The annotation is on the reported line, so nothing is added.
            (json!("SPX-T232"), Value::Null),
            (json!("SPX-T205"), related(6, 5, "right")),
            (json!("SPX-T205"), related(18, 9, "value")),
        ]
    );

    // Without its related member, a row has its previous bytes.
    let text = String::from_utf8(output.stdout).unwrap();
    for line in text.lines() {
        let row = line
            .split_once(",\"related\":")
            .map_or(line, |(row, _)| row);
        assert!(
            row.trim_end_matches('}').ends_with("\"help\":null"),
            "{line}"
        );
    }

    let human = String::from_utf8(check(&work, &["demo.spx"]).stderr).unwrap();
    assert!(
        human.starts_with(
            "error[SPX-U102]: assigned value type `bool` does not exactly match binding type \
             `i64` at demo.spx:28:13\n  related: 26:13 `n` is declared here\nerror"
        ),
        "{human}"
    );
    assert_eq!(human.matches("\n  related: ").count(), 4, "{human}");
}

/// The exact bytes that the command wrote when the locations were a field of
/// the diagnostic itself.
#[test]
fn reports_keep_the_bytes_of_the_inline_locations() {
    let work = TempDir::new("related-locations-bytes");
    std::fs::write(work.join("demo.spx"), SOURCE).unwrap();
    let json = check(&work, &["demo.spx", "--json"]).stdout;
    assert_eq!(String::from_utf8(json).unwrap(), JSON_REPORT);
    let human = check(&work, &["demo.spx"]).stderr;
    assert_eq!(String::from_utf8(human).unwrap(), HUMAN_REPORT);
}

/// Its rows are closed four-element tuples, so they show no related location.
#[test]
fn brief_rows_keep_four_elements() {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["check", "--brief-json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(SOURCE.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = &reply.as_array().unwrap()[1..];
    assert_eq!(items.len(), 5);
    assert!(items.iter().all(|row| row.as_array().unwrap().len() == 4));
}

/// The parameter is on the same line number of another file.
#[test]
fn an_imported_parameter_names_its_own_file() {
    let work = TempDir::new("related-locations-project");
    std::fs::create_dir(work.join("src")).unwrap();
    std::fs::write(
        work.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"demo.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"demo.tests\"]\n\n[exports]\nweb = [\"demo.add\"]\n",
    )
    .unwrap();
    std::fs::write(
        work.join("src/app.spx"),
        "module demo.app;\nuse function @id(\"demo.add\") from demo.core as plus;\n\n@id(\"demo.main\")\nfn main() -> i64\n{\n    plus(19, true)\n}\n",
    )
    .unwrap();
    std::fs::write(
        work.join("src/core.spx"),
        "module demo.core;\n\n// Adds\n// two\n// numbers.\n@id(\"demo.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n",
    )
    .unwrap();
    std::fs::write(
        work.join("src/tests.spx"),
        "module demo.tests;\n\n@id(\"demo.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    let output = check(&work, &["semaprax.toml", "--json"]);
    let rows = rows(&output);
    assert_eq!(rows[0]["code"], "SPX-T205", "{output:?}");
    assert_eq!(rows[0]["path"], "src/app.spx");
    assert_eq!(rows[0]["location"]["line"], 7);
    assert_eq!(
        rows[0]["related"],
        json!([{"path": "src/core.spx", "line": 7, "column": 19, "label": "`right` is declared here"}])
    );
    // The bytes from before the locations left the diagnostic.
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "{\"code\":\"SPX-T205\",\"severity\":\"error\",\"message\":\"argument `right` to `plus` expects i64, received bool\",\"path\":\"src/app.spx\",\"location\":{\"line\":7,\"column\":14,\"start\":120,\"end\":124},\"help\":null,\"related\":[{\"path\":\"src/core.spx\",\"line\":7,\"column\":19,\"label\":\"`right` is declared here\"}]}\n"
    );
    let human = String::from_utf8(check(&work, &["semaprax.toml"]).stderr).unwrap();
    assert!(
        human.contains("\n  related: src/core.spx:7:19 `right` is declared here\n"),
        "{human}"
    );
}

/// The table of the process is shared, so these tests need a process alone.
fn alone(test: &str) -> bool {
    const MARK: &str = "SEMAPRAX_RELATED_TABLE_ALONE";
    if std::env::var_os(MARK).is_some() {
        return true;
    }
    let test = format!("related_locations::{test}");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test.as_str()])
        .env(MARK, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

fn kept() -> usize {
    inspect(|kept| kept)
}

const BINDINGS: usize = 50;

/// One error per binding: the value is on line `4 + 2 * index`, the binding that
/// it does not fit is on the line before, with a name no other report has.
fn faulty(report: &str) -> Vec<Diagnostic> {
    let mut source = "module demo;\n@id(\"demo.main\") fn main() -> i64 {\n".to_owned();
    for index in 0..BINDINGS {
        source.push_str(&format!("let v{report}_{index}: i64 =\nfalse;\n"));
    }
    source.push_str("0 }\n");
    semaprax::check(&source, format!("{report}.spx")).unwrap_err()
}

/// Every output names the binding of this very diagnostic.
fn verify(diagnostic: &Diagnostic) {
    let report = diagnostic.path.as_deref().unwrap();
    let report = report.strip_suffix(".spx").unwrap();
    let line = diagnostic.span.unwrap().line - 1;
    let label = format!("`v{report}_{}` is declared here", (line - 3) / 2);
    let related = format!("\n  related: {line}:5 {label}");
    let human = diagnostic.to_string();
    assert!(human.ends_with(&related), "{human}\nexpected {related}");
    assert_eq!(human.matches("related: ").count(), 1, "{human}");
    let mut row = String::new();
    diagnostic.write_json_row(&mut row).unwrap();
    let row: Value = serde_json::from_str(&row).unwrap();
    assert_eq!(
        row["related"],
        json!([{"path": format!("{report}.spx"), "line": line, "column": 5, "label": label}])
    );
    let debug = format!("{diagnostic:?}");
    assert_eq!(debug.matches("is declared here").count(), 1, "{debug}");
    assert!(debug.contains(&label), "{debug}");
}

#[test]
fn a_clone_keeps_its_locations_after_the_original() {
    if !alone("a_clone_keeps_its_locations_after_the_original") {
        return;
    }
    let originals = faulty("clone");
    assert_eq!((originals.len(), kept()), (BINDINGS, BINDINGS));
    let shown: Vec<_> = originals.iter().map(ToString::to_string).collect();
    let debug = format!("{originals:?}");
    let clones = originals.clone();
    assert_eq!(kept(), 2 * BINDINGS);
    drop(originals);
    assert_eq!(kept(), BINDINGS);
    // Entries added after the drop do not reach the clones.
    let others = faulty("others");
    clones.iter().chain(&others).for_each(verify);
    assert!(clones.iter().map(ToString::to_string).eq(shown));
    // A second check has other keys and the same bytes.
    assert_eq!(format!("{:?}", faulty("clone")), debug);
    drop((clones, others));
    assert_eq!(kept(), 0);

    // A forgotten diagnostic leaves its entry, and no other one shows it.
    let mut lost = faulty("lost");
    std::mem::forget(lost.pop());
    drop(lost);
    assert_eq!(kept(), 1);
    faulty("after").iter().for_each(verify);
    assert_eq!(kept(), 1);
}

#[test]
fn a_panic_under_the_lock_changes_no_diagnostic() {
    if !alone("a_panic_under_the_lock_changes_no_diagnostic") {
        return;
    }
    let before = faulty("before");
    let held = std::thread::spawn(|| inspect(|_| panic!("while the lock is held")));
    held.join().unwrap_err();
    before.iter().for_each(verify);
    before.clone().iter().for_each(verify);
    faulty("after").iter().for_each(verify);
    // Unwinding drops diagnostics too.
    let unwound = std::thread::spawn(move || {
        let _owned = before;
        panic!("with diagnostics on the stack");
    });
    unwound.join().unwrap_err();
    assert_eq!(kept(), 0);
}

#[test]
fn ten_thousand_diagnostics_on_eight_threads_keep_their_own_locations() {
    if !alone("ten_thousand_diagnostics_on_eight_threads_keep_their_own_locations") {
        return;
    }
    const THREADS: usize = 8;
    const REPORTS: usize = 25;
    let (sender, receiver) = std::sync::mpsc::channel();
    let start = std::sync::Barrier::new(THREADS);
    let received = std::thread::scope(|scope| {
        for thread in 0..THREADS {
            let (sender, start) = (sender.clone(), &start);
            scope.spawn(move || {
                start.wait();
                for report in 0..REPORTS {
                    let errors = faulty(&format!("{thread}_{report}"));
                    assert_eq!(errors.len(), BINDINGS);
                    errors.iter().for_each(verify);
                    let clones = errors.clone();
                    drop(errors);
                    clones.iter().for_each(verify);
                    // The other thread prints and drops them.
                    sender.send(clones).unwrap();
                }
            });
        }
        drop(sender);
        receiver
            .iter()
            .map(|clones| {
                clones.iter().for_each(verify);
                clones.len()
            })
            .sum::<usize>()
    });
    assert_eq!(received, 10_000);
    assert_eq!(kept(), 0);
}

#[test]
fn keys_start_again_without_reaching_a_kept_list() {
    let last = |back: u32| NonZeroU32::new(u32::MAX - back).unwrap();
    let table = Table::starting_after(last(2));
    let keys: Vec<_> = (0..4).map(|n| table.insert(Arc::new(vec![n]))).collect();
    let numbers: Vec<_> = keys.iter().map(|key| key.get()).collect();
    assert_eq!(numbers, [u32::MAX - 1, u32::MAX, 1, 2]);
    for (n, key) in keys.iter().enumerate() {
        assert_eq!(*table.get(*key), [n as i32]);
    }

    // Keys in use are passed over; a removed one is free again.
    let table = Table::starting_after(last(0));
    let one = table.insert(Arc::new(vec!["one"]));
    let two = table.insert(Arc::new(vec!["two"]));
    assert_eq!((one.get(), two.get()), (1, 2));
    table.remove(two);
    assert!(table.get(two).is_empty());
    table.wrap();
    let next = table.insert(Arc::new(vec!["next"]));
    assert_eq!(next.get(), 2);
    assert_eq!(
        (&*table.get(one), &*table.get(next)),
        (&vec!["one"], &vec!["next"])
    );
    assert_eq!(table.inspect(|kept| kept), 2);
}

/// The two conflicting sites must remain visible even when canonical source
/// puts both on the same line. The closed `Diagnostic::json` form is separate
/// from the additive CLI row and continues to omit related information.
#[test]
fn ownership_conflicts_keep_both_columns_in_human_and_json_reports() {
    let prefix = r#"module conflict;
@id("conflict.size") fn size(input: own Bytes) -> i64 {
    i64_from_usize(byte_len(bytes_as_slice(input)))
}
@id("conflict.sum") fn sum(view: borrow Slice<u8>) -> i64 {
    i64_from_usize(byte_len(view))
}
@id("conflict.add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("conflict.main") fn main() -> i64 {
    let first = bytes_zeroed(3usize);
    "#;
    for (code, before, after, earlier, later) in [
        (
            "SPX-T399",
            "tasks { let a = size(first);",
            " let b = size(first); let c = add(a, b); join c }",
            "size(first)",
            "size(first)",
        ),
        (
            "SPX-T265",
            "let view = bytes_as_slice(first);",
            " let count = tasks { let a = size(first); join a }; count + sum(view)",
            "let view",
            "size(first)",
        ),
    ] {
        for split in [false, true] {
            let separator = if split { "\n   " } else { "" };
            let source = format!("{prefix}{before}{separator}{after}\n}}\n");
            let position = |offset: usize| {
                let head = &source[..offset];
                (
                    head.bytes().filter(|b| *b == b'\n').count() + 1,
                    head.rsplit('\n').next().unwrap().len() + 1,
                )
            };
            let earlier_offset = source.find(earlier).unwrap()
                + if code == "SPX-T399" {
                    "size(".len()
                } else {
                    "let ".len()
                };
            let later_offset = source.rfind(later).unwrap() + "size(".len();
            let (related_line, related_column) = position(earlier_offset);
            let (line, column) = position(later_offset);
            assert_eq!(related_line == line, !split);
            assert_ne!((related_line, related_column), (line, column));

            let errors = semaprax::check(&source, "conflict.spx").unwrap_err();
            let diagnostic = errors
                .iter()
                .find(|d| d.code == code)
                .unwrap_or_else(|| panic!("{code}: {errors:?}\n{source}"));
            let primary = diagnostic.span.unwrap();
            assert_eq!(
                (primary.line, primary.column, primary.start),
                (line, column, later_offset)
            );
            let related = diagnostic
                .shown_related()
                .find(|r| r.span.start == earlier_offset)
                .unwrap_or_else(|| panic!("missing earlier site: {diagnostic:?}\n{source}"));
            assert_eq!(
                (related.span.line, related.span.column),
                (related_line, related_column)
            );
            let closed: Value = serde_json::from_str(&diagnostic.json()).unwrap();
            assert!(closed.get("related").is_none());
            assert_eq!(closed.as_object().unwrap().len(), 6);

            let work = TempDir::new("related-ownership-columns");
            std::fs::write(work.join("conflict.spx"), &source).unwrap();
            let output = check(&work, &["conflict.spx", "--json"]);
            assert_eq!(output.status.code(), Some(1));
            let row = rows(&output)
                .into_iter()
                .find(|r| r["code"] == code)
                .unwrap();
            assert_eq!(
                (
                    row["location"]["line"].as_u64().unwrap() as usize,
                    row["location"]["column"].as_u64().unwrap() as usize
                ),
                (line, column)
            );
            assert!(
                row["related"].as_array().unwrap().iter().any(|r| {
                    r["path"] == "conflict.spx"
                        && r["line"] == related_line
                        && r["column"] == related_column
                        && r["label"] == related.label
                }),
                "{row}"
            );
            let output = check(&work, &["conflict.spx"]);
            assert_eq!(output.status.code(), Some(1));
            let human = String::from_utf8(output.stderr).unwrap();
            assert!(
                human.contains(&format!("at conflict.spx:{line}:{column}")),
                "{human}"
            );
            assert!(
                human.contains(&format!(
                    "\n  related: {related_line}:{related_column} {}",
                    related.label
                )),
                "{human}"
            );
        }
    }
}
