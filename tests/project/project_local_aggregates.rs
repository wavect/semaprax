use std::process::{Command, Output};

fn project(app: &str) -> crate::temp_dir::TempDir {
    let root = crate::temp_dir::TempDir::new("project-local-record");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(
        root.join("semaprax.toml"),
        "schema = \"semaprax.project.v1\"\nname = \"local-record\"\nentry = \"local.record.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\nweb_exports = [\"local.record.web\"]\ntests = [\"local.record.tests\"]\n",
    )
    .unwrap();
    let app = semaprax::parse(app, std::path::Path::new("src/app.spx")).unwrap();
    std::fs::write(root.join("src/app.spx"), semaprax::format::canonical(&app)).unwrap();
    let tests = semaprax::parse(
        "module local.record.tests;\n\n@id(\"local.record.web\")\nfn web() -> i64 { 1 }\n\n@id(\"local.record.tests.main\")\nfn main() -> i64 { 0 }\n",
        std::path::Path::new("src/tests.spx"),
    )
    .unwrap();
    std::fs::write(
        root.join("src/tests.spx"),
        semaprax::format::canonical(&tests),
    )
    .unwrap();
    root
}

fn cli(root: &std::path::Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.args(args).arg(root.join("semaprax.toml"));
    command.output().unwrap()
}

#[test]
fn module_local_copy_record_runs_and_builds() {
    let root = project(
        "module local.record.app;\n\n@id(\"local.record.point\")\nrecord Point {\n    @id(\"local.record.point.x\")\n    x: i64,\n    @id(\"local.record.point.y\")\n    y: i64,\n}\n\n@id(\"local.record.sum\")\nfn sum(x: i64, y: i64) -> i64\n{\n    let point = Point { x: x, y: y };\n    point.x + point.y\n}\n\n@id(\"local.record.main\")\nfn main() -> i64 { sum(2, 3) }\n",
    );
    let checked = cli(&root, &["check"]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let run = cli(&root, &["run"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(run.stdout, b"5\n");
    let built = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["build", "--target", "native", "-o"])
        .arg(root.join("out.c"))
        .arg(root.join("semaprax.toml"))
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    assert!(root.join("out.c").is_file());
    root.close().unwrap();
}

#[test]
fn a_usize_project_signature_names_the_conversion() {
    let source = |ty: &str, value: &str| {
        format!("module local.record.app;\n\n@id(\"local.record.wide\")\nfn wide(n: {ty}) -> i64 {{ 1 }}\n\n@id(\"local.record.main\")\nfn main() -> i64 {{ wide({value}) }}\n")
    };
    let root = project(&source("usize", "3usize"));
    // As one program the Project runs; the scalar profile of an npm package
    // keeps its boundary.
    let run = cli(&root, &["run"]);
    assert_eq!(run.stdout, b"1\n", "{run:?}");
    let checked = cli(&root, &["build", "--target", "npm"]);
    assert!(!checked.status.success());
    let report = String::from_utf8(checked.stderr).unwrap();
    assert!(report.contains("SPX-G174"), "{report}");
    for part in ["except `usize`", "`i64_from_usize(n)`"] {
        assert!(report.contains(part), "{report}");
    }
    root.close().unwrap();
    let root = project(&source("i64", "i64_from_usize(3usize)"));
    let run = cli(&root, &["run"]);
    assert_eq!(
        run.stdout,
        b"1\n",
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    root.close().unwrap();
}

#[test]
fn aggregate_project_signature_has_a_located_actionable_diagnostic() {
    let root = project(
        "module local.record.app;\n\n@id(\"local.record.point\")\nrecord Point {\n    @id(\"local.record.point.x\")\n    x: i64,\n}\n\n@id(\"local.record.read\")\nfn read(point: Point) -> i64 { point.x }\n\n@id(\"local.record.main\")\nfn main() -> i64 { 0 }\n",
    );
    let run = cli(&root, &["run"]);
    assert_eq!(run.stdout, b"0\n", "{run:?}");
    let checked = cli(&root, &["build", "--target", "npm", "--json"]);
    assert!(!checked.status.success());
    let diagnostic = String::from_utf8(checked.stdout).unwrap();
    assert!(diagnostic.contains("\"code\":\"SPX-G174\""), "{diagnostic}");
    assert!(
        diagnostic.contains("\"path\":\"src/app.spx\""),
        "{diagnostic}"
    );
    assert!(!diagnostic.contains("\"location\":null"), "{diagnostic}");
    assert!(
        diagnostic.contains("Project v1 function boundaries admit only Copy scalar values"),
        "{diagnostic}"
    );
    root.close().unwrap();
}
