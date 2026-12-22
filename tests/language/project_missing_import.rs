//! A Project import whose provider no longer declares the `@id` is reported at
//! its `use` line, also when an earlier function import also derives the
//! private type layout (#2908).

use crate::temp_dir::TempDir;
use std::process::Command;

const CORE: &str = r#"module demo.core;

@id("demo.point")
record Point {
    @id("demo.point.x")
    x: i64,
}

@id("demo.make")
fn make() -> Point
{
    Point { x: 1 }
}

@id("demo.sum")
fn add(left: i64, right: i64) -> i64
{
    left + right
}
"#;

fn check(identity: &str) -> String {
    let directory = TempDir::new("project-missing-import");
    std::fs::create_dir(directory.join("src")).unwrap();
    std::fs::write(
        directory.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"demo.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"demo.tests\"]\n\n[exports]\nweb = [\"demo.app.main\"]\n",
    )
    .unwrap();
    let app = format!(
        "module demo.app;\nuse type @id(\"demo.point\") from demo.core as Point;\nuse function @id(\"demo.make\") from demo.core as make;\nuse function @id({identity:?}) from demo.core as add;\n\n@id(\"demo.app.main\")\nfn main() -> i64\n{{\n    add(19, 23) + make().x\n}}\n"
    );
    let tests = "module demo.tests;\n\n@id(\"demo.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    for (name, source) in [("app", app.as_str()), ("core", CORE), ("tests", tests)] {
        let path = directory.join(format!("src/{name}.spx"));
        let program = semaprax::parse(source, &path).unwrap();
        std::fs::write(&path, semaprax::format::canonical(&program)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(directory.join("."))
        .output()
        .unwrap();
    assert!(!output.status.success(), "{identity}");
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    directory.close().unwrap();
    text
}

#[test]
fn a_dropped_identity_is_named_at_its_use_line() {
    for (identity, nearest) in [("demo.add", false), ("demo.sun", true)] {
        let report = check(identity);
        assert!(
            report.contains("persistent target identity is unknown")
                && report.contains("app.spx:4:1")
                && report.contains(identity),
            "{report}"
        );
        assert!(!report.contains("private layout closure"), "{report}");
        assert_eq!(
            report.contains("the nearest declared identity there is \"demo.sum\""),
            nearest,
            "{report}"
        );
    }
}
