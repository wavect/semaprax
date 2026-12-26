//! A tuple that a function of one module hands to another (#3057, item 1).

use crate::cli_fixture::cli;
use crate::standalone_cli::{stderr, stdout};
use crate::temp_dir::TempDir;
use std::fs;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "pairs"
version = "0.1.0"

[modules]
entry = "pairs.app"
sources = ["src/app.spx", "src/core.spx", "src/more.spx", "src/tests.spx"]
tests = ["pairs.tests"]

[exports]
web = ["pairs.twice"]
"#;

const APP: &str = r#"module pairs.app;
use function @id("pairs.pair") from pairs.core as pair;
use function @id("pairs.other") from pairs.more as other;
use function @id("pairs.size") from pairs.more as size;

@id("pairs.main")
fn main() -> i64 {
    let (a, t): (i64, string) = pair(3);
    let (b, u) = other(a);
    let v: (i64, string) = (b, t);
    size(v) + string_len(u)
}
"#;

const CORE: &str = r#"module pairs.core;

@id("pairs.pair")
fn pair(n: i64) -> (i64, string) { (n, "abc") }

@id("pairs.twice")
fn twice(n: i64) -> i64 { n * 2 }
"#;

const MORE: &str = r#"module pairs.more;

@id("pairs.other")
fn other(n: i64) -> (i64, string) { (n + 1, "de") }

@id("pairs.size")
fn size(t: (i64, string)) -> i64 { t.0 * 10 + string_len(t.1) }
"#;

const TESTS: &str = r#"module pairs.tests;

@id("pairs.tests.main")
fn main() -> i64 { 0 }
"#;

fn project(label: &str, app: &str, core: &str) -> TempDir {
    let root = TempDir::new(label);
    fs::create_dir(root.join("src")).unwrap();
    for (name, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/app.spx", app),
        ("src/core.spx", core),
        ("src/more.spx", MORE),
        ("src/tests.spx", TESTS),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    root
}

#[test]
fn a_tuple_crosses_modules_on_every_engine() {
    let root = project("tuple-modules", APP, CORE);
    let formatted = cli(root.path(), &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let checked = cli(root.path(), &["fmt", ".", "--check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));

    for arguments in [&["run", "."][..], &["run", ".", "--native"][..]] {
        let ran = cli(root.path(), arguments);
        assert!(ran.status.success(), "{arguments:?}: {}", stderr(&ran));
        assert_eq!(stdout(&ran), "45\n", "{arguments:?}");
    }
    let built = cli(
        root.path(),
        &["build", ".", "--target", "web", "-o", "web-package"],
    );
    assert!(built.status.success(), "{}", stderr(&built));
    assert!(root.join("web-package/app.wasm").is_file());

    // The toolkit above exports only twice. Build the program page too, so
    // both the annotated and inferred calls actually execute in WebAssembly.
    fs::write(
        root.join("semaprax.toml"),
        MANIFEST.replace("pairs.twice", "pairs.main"),
    )
    .unwrap();
    let page = cli(
        root.path(),
        &["build", ".", "--target", "web", "-o", "page"],
    );
    assert!(page.status.success(), "{}", stderr(&page));
    let script = r#"import { readFileSync } from "node:fs";
import { instantiateBytes } from "./page/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("page/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"#;
    assert_eq!(crate::program_main::node(root.path(), script), "45\n");
}

/// A variant belongs to its file, so a tuple with one is imported by hand.
#[test]
fn a_tuple_with_a_variant_names_the_import_it_needs() {
    let core = CORE.replace(
        "@id(\"pairs.twice\")",
        "@id(\"pairs.light\")\nvariant Light {\n    @id(\"pairs.light.red\")\n    Red,\n}\n\n\
         @id(\"pairs.lit\")\nfn lit(n: i64) -> (Light, i64) { (Light::Red, n) }\n\n\
         @id(\"pairs.twice\")",
    );
    let app = "module pairs.app;\nuse function @id(\"pairs.lit\") from pairs.core as lit;\n\n\
         @id(\"pairs.main\")\nfn main() -> i64 {\n    let (_, n) = lit(3);\n    n\n}\n";
    let root = project("tuple-modules-variant", app, &core);
    let formatted = cli(root.path(), &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let ran = cli(root.path(), &["run", "."]);
    assert!(!ran.status.success());
    let report = stderr(&ran);
    assert!(report.contains("SPX-G172"), "{report}");
    assert!(
        report.contains(
            "use type @id(\"pairs.core.tuple_Light_i64\") from pairs.core as TupleOfLight_I64;"
        ),
        "{report}"
    );
}
