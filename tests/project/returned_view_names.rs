//! A linker-generated name must not authorize a borrowed result (#4184).
use crate::image_project::ProjectFixture;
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
