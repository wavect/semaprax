//! A linker-generated name must not authorize a borrowed result (#4184), and
//! an entry join without applications drops only its unused helpers (#4223).
use crate::image_project::ProjectFixture;
use crate::standalone_cli::{cli, stderr};
use semaprax::project::ProjectProgram;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "view"
version = "0.1.0"

[modules]
entry = "view.app"
sources = ["src/app.spx", "src/payload.spx", "src/tests.spx"]
tests = ["view.tests"]

[exports]
web = ["view.app.choose"]
"#;

const APP: &str = r#"module view.app;
use function @id("view.payload.select") from view.payload as select_bytes;
@id("view.app.choose") fn choose(value: i64) -> i64 { value }
@id("view.app.main") fn main() -> i64 {
    let owner = [1u8, 2u8];
    let bytes = array_as_slice(owner);
    let part = select_bytes(bytes);
    if byte_len(part) == 2usize { choose(42) } else { 0 }
}
"#;

const PAYLOAD: &str = r#"module view.payload;
@id("view.payload.select")
fn view_choose(input: borrow Slice<u8>) -> Slice<u8> { input }
"#;

const TESTS: &str = r#"module view.tests;
@id("view.tests.main") fn main() -> i64 { 0 }
"#;

#[test]
fn view_module_prefix_does_not_promote_an_ordinary_function() {
    let fixture = ProjectFixture::from_sources(
        "returned-view-names",
        MANIFEST,
        &[
            ("src/app.spx", APP),
            ("src/payload.spx", PAYLOAD),
            ("src/tests.spx", TESTS),
        ],
    );
    ProjectProgram::load(&fixture.manifest()).unwrap();

    // The clash with view.app's choose used to yield view_payload_choose.
    fixture.write_source("src/payload.spx", &PAYLOAD.replace("view_choose", "choose"));
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("ordinary borrowed result admitted after linking");
    assert!(
        errors.iter().any(|error| error.code == "SPX-T264"
            && error
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("src/payload.spx"))),
        "{errors:?}"
    );
}

/// The entry module calls only the ordinary `size` of the helper's module.
const SIZE_APP: &str = r#"module view.app;
use function @id("view.payload.size") from view.payload as size;
@id("view.app.choose") fn choose(value: i64) -> i64 { value }
@id("view.app.main") fn main() -> i64 {
    let owner = [1u8, 2u8];
    let bytes = array_as_slice(owner);
    if size(bytes) == 2 { choose(42) } else { 0 }
}
"#;

const SIZE_PAYLOAD: &str = r#"module view.payload;
@id("view.payload.select")
fn view_choose(input: borrow Slice<u8>) -> Slice<u8> { input }
@id("view.payload.size")
fn size(input: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(input)) }
"#;

/// The only application of the helper in the Project.
const VIEW_TESTS: &str = r#"module view.tests;
use function @id("view.payload.select") from view.payload as select_bytes;
@id("view.tests.main") fn main() -> i64 {
    let owner = [1u8, 2u8];
    let bytes = array_as_slice(owner);
    let part = select_bytes(bytes);
    if byte_len(part) == 2usize { 0 } else { 1 }
}
"#;

fn size_project(label: &str, app: &str, payload: &str, tests: &str) -> ProjectFixture {
    ProjectFixture::from_sources(
        label,
        MANIFEST,
        &[
            ("src/app.spx", app),
            ("src/payload.spx", payload),
            ("src/tests.spx", tests),
        ],
    )
}

fn refused(fixture: &ProjectFixture, code: &str, file: Option<&str>) {
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .unwrap_or_else(|| panic!("{code} was not refused"));
    assert!(
        errors.iter().any(|error| error.code == code
            && file.is_none_or(|file| error
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with(file)))),
        "{errors:?}"
    );
    let checked = cli(fixture.path(), &["check"]);
    assert!(!checked.status.success());
    assert!(stderr(&checked).contains(code), "{}", stderr(&checked));
}

#[test]
fn entry_join_without_applications_drops_only_its_unused_helper() {
    let fixture = size_project("returned-view-unused", SIZE_APP, SIZE_PAYLOAD, VIEW_TESTS);
    let root = fixture.path();
    let before = fixture.inventory();
    let success = |args: &[&str]| {
        let output = cli(root, args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        output.stdout
    };
    success(&["check"]);
    assert_eq!(success(&["run", "."]), b"42\n");
    success(&["test"]);
    // No route rewrites the authored sources.
    assert_eq!(fixture.inventory(), before);

    let program = ProjectProgram::load(&fixture.manifest()).unwrap();
    let declares = |functions: &[semaprax::ast::Function], id: &str| {
        functions.iter().any(|function| function.stable_id == id)
    };
    // Only the entry projection loses the helper. The authored revision and
    // its checked form keep the declaration and its application.
    assert!(!declares(
        &program.program().functions,
        "view.payload.select"
    ));
    assert!(declares(&program.program().functions, "view.payload.size"));
    assert!(declares(&program.joined().functions, "view.payload.select"));
    assert_eq!(
        program.revision(),
        semaprax::graph::revision(program.joined())
    );
}

#[test]
fn unused_helper_removal_keeps_every_refusal() {
    // No module applies the helper: the whole Project is refused as before.
    let fixture = size_project("returned-view-zero", SIZE_APP, SIZE_PAYLOAD, TESTS);
    refused(&fixture, "SPX-T264", Some("src/payload.spx"));

    // A malformed helper is refused although the entry join never calls it.
    let cycle = SIZE_PAYLOAD.replace("{ input }", "{ view_choose(input) }");
    assert_ne!(cycle, SIZE_PAYLOAD);
    let fixture = size_project("returned-view-malformed", SIZE_APP, &cycle, VIEW_TESTS);
    refused(&fixture, "SPX-Y107", Some("src/payload.spx"));

    // The entry join references the helper in a shape that is no application.
    let nested = APP.replace(
        "    let part = select_bytes(bytes);\n    if byte_len(part) == 2usize",
        "    if byte_len(select_bytes(bytes)) == 2usize",
    );
    assert_ne!(nested, APP);
    let fixture = size_project("returned-view-nested", &nested, SIZE_PAYLOAD, VIEW_TESTS);
    refused(&fixture, "SPX-Y108", Some("src/app.spx"));

    // A single file with a helper and no application keeps its refusal.
    let solo = format!("{SIZE_PAYLOAD}@id(\"view.payload.main\") fn main() -> i64 {{ 0 }}\n");
    fixture.write_source("solo.spx", &solo);
    let checked = cli(fixture.path(), &["check", "solo.spx"]);
    assert!(!checked.status.success());
    assert!(
        stderr(&checked).contains("SPX-Y108"),
        "{}",
        stderr(&checked)
    );
}
