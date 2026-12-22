//! Diagnostics that name the declaration which set the expectation, through
//! the real command. Diagnostics without one keep their exact bytes.
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output, Stdio};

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
    let human = String::from_utf8(check(&work, &["semaprax.toml"]).stderr).unwrap();
    assert!(
        human.contains("\n  related: src/core.spx:7:19 `right` is declared here\n"),
        "{human}"
    );
}
