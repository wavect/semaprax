//! Records and variants of another module in a scalar Project, on every engine.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};
use std::fs;

const SHAPES: &str = r#"module shop.shapes;

@id("shop.point")
record Point {
    @id("shop.point.x")
    x: i64,
    @id("shop.point.y")
    y: i64,
}

@id("shop.line")
record Line {
    @id("shop.line.count")
    count: i64,
    @id("shop.line.at")
    at: Point,
}

@id("shop.state")
variant State {
    @id("shop.state.open")
    Open {
        @id("shop.state.open.sum")
        sum: i64,
        @id("shop.state.open.hot")
        hot: bool,
    },
    @id("shop.state.closed")
    Closed {
        @id("shop.state.closed.code")
        code: i64,
    },
    @id("shop.state.done")
    Done,
}

@id("shop.zero")
fn zero() -> i64
{
    0
}
"#;

/// The importer uses another name for each type.
const APP: &str = r#"module shop.app;
use type @id("shop.line") from shop.shapes as Row;
use type @id("shop.point") from shop.shapes as Spot;
use type @id("shop.state") from shop.shapes as Mode;

@id("shop.book")
class Book {
    @id("shop.book.row")
    row: Row,

    @id("shop.book.moved")
    fn moved(self: Book, by: i64) -> Row
{
        self.row with { count: self.row.count + by }
    }

    @id("shop.book.read")
    fn read(self: Book, mode: Mode) -> i64
{
        match mode {
            Mode::Open { sum, hot } => if hot { sum + self.row.count } else { sum },
            Mode::Closed { code } => code,
            Mode::Done {} => 0,
        }
    }
}

@id("shop.records")
fn records(count: i64) -> i64
{
    let row = Row { count: count, at: Spot { x: 3, y: 4 } };
    let mut more = row with { at: Spot { x: 5, y: row.at.y } };
    more.count = more.count + 1;
    let moved = Book { row: more }.moved(10);
    moved.count * 100 + moved.at.x * 10 + moved.at.y
}

@id("shop.variants")
fn variants(code: i64) -> i64
{
    let book = Book { row: Row { count: 1, at: Spot { x: 0, y: 0 } } };
    let open = Mode::Open { sum: 2, hot: true };
    let shut = if code > 5 { Mode::Closed { code: code } } else { Mode::Done };
    book.read(open) * 100 + book.read(shut) * 10 + book.read(Mode::Done)
}
"#;

const MAIN: &str = r#"module shop.main;
use function @id("shop.records") from shop.app as records;
use function @id("shop.variants") from shop.app as variants;

@id("shop.main")
fn main() -> i64
{
    records(1) * 1000 + variants(7)
}
"#;

const TESTS: &str = r#"module shop.tests;
use type @id("shop.point") from shop.shapes as Point;
use function @id("shop.records") from shop.app as records;

@id("shop.tests.main")
fn main() -> i64
{
    let point = Point { x: 1254, y: 0 };
    records(1) - point.x
}
"#;

/// 12 rows at (5, 4), then an open 3, a closed 7 and a finished 0.
const RETURNED: i64 = 1_254_370;

fn project(label: &str, shapes: &str, app: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    let manifest = "schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.main\"\nsources = [\"src/app.spx\", \"src/main.spx\", \"src/shapes.spx\", \"src/tests.spx\"]\nweb_exports = [\"shop.zero\"]\ntests = [\"shop.tests\"]\n";
    fs::write(fixture.root.join("semaprax.toml"), manifest).unwrap();
    for (file, source) in [
        ("app.spx", app),
        ("main.spx", MAIN),
        ("shapes.spx", shapes),
        ("tests.spx", TESTS),
    ] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

#[test]
fn imported_records_and_variants_run_on_every_engine() {
    let fixture = project("type-imports", SHAPES, APP);
    let root = fixture.root.path();
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), RETURNED.to_string());
        }
    }
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let emit = |program| codegen::emit_hir_c(program).map_err(|error| vec![error]);
        let entry = emit(snapshot.entry_program())?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&entry, root, optimization, &RETURNED.to_string());
        }
        compile_and_run_c(&emit(snapshot.test_program())?, root, "-O1", "0");
        let entry = wasm::emit_resolved_module(snapshot.entry_program());
        run_internal_wasm(&entry.map_err(|error| vec![error])?, root, RETURNED);
        run_internal_wasm(&snapshot.test_wasm_module()?, root, 0);
        Ok(())
    })
    .unwrap();
}

/// Records of another module inside the body of a web export, called from Node.
/// The export reaches no variant, so `main` must not reach one either.
#[test]
fn imported_records_run_inside_a_web_export() {
    let fixture = project("type-imports-web", SHAPES, APP);
    let manifest = fixture.root.join("semaprax.toml");
    let exports = replace_exactly_once(
        &fs::read_to_string(&manifest).unwrap(),
        "[\"shop.zero\"]",
        "[\"shop.main\", \"shop.records\"]",
    );
    fs::write(&manifest, exports).unwrap();
    // `Book` has a method that takes a variant; keep records alone.
    let app = &APP[..APP.find("@id(\"shop.book\")").unwrap()];
    let app = replace_exactly_once(
        app,
        "use type @id(\"shop.state\") from shop.shapes as Mode;\n",
        "",
    );
    let app = format!(
        "{app}{}",
        r#"@id("shop.moved")
fn moved(count: i64, by: i64) -> i64
{
    let row = Row { count: count, at: Spot { x: 3, y: 4 } };
    let more = row with { count: row.count + by };
    more.count * 100 + more.at.x * 10 + more.at.y
}

@id("shop.records")
fn records(count: i64) -> i64
{
    let row = Row { count: count, at: Spot { x: 5, y: 4 } };
    if row.count > 100 { 0 } else { moved(row.count + 1, 10) + (row.at.x - 3) * 10 }
}
"#
    );
    let main = "module shop.main;\nuse function @id(\"shop.records\") from shop.app as records;\n\n@id(\"shop.main\")\nfn main() -> i64\n{\n    records(1) * 10000 + records(2)\n}\n";
    for (file, source) in [("app.spx", app.as_str()), ("main.spx", main)] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    let root = fixture.root.path();
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), "12541354");
        }
    }
    let web = fixture.root.join("web");
    project::with_authenticated_project(&manifest, |snapshot| {
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&c, root, optimization, "12541354");
        }
        snapshot.build_web(&web)?;
        Ok(())
    })
    .unwrap();
    fs::write(
        web.join("verify.mjs"),
        r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./semaprax.bindings.js";
const runtime = await instantiateBytes(await readFile("./app.wasm"));
const returned = (value) => ({ok:true,value});
assert.deepEqual(runtime.call("shop.main"), returned(12541354n));
assert.deepEqual(runtime.call("shop.records", 1n), returned(1254n));
assert.deepEqual(runtime.call("shop.records", 2n), returned(1354n));
assert.deepEqual(runtime.call("shop.records", 101n), returned(0n));
"#,
    )
    .unwrap();
    let node = std::process::Command::new("node")
        .arg("verify.mjs")
        .current_dir(&web)
        .output()
        .unwrap();
    assert!(node.status.success(), "{}", stderr(&node));
}

/// What stays outside: an owned member, a type parameter, and a record whose
/// invariant only its own module can check. An npm package needs the scalar
/// profile; `check` accepts such a Project, which runs as one program.
#[test]
fn other_imported_types_are_refused_with_a_rewrite() {
    for (label, declaration, help) in [
        (
            "string",
            "@id(\"shop.team\")\nrecord Team {\n    @id(\"shop.team.name\")\n    name: string,\n}\n",
            "whose members are Copy scalars",
        ),
        (
            "generic",
            "@id(\"shop.team\")\nrecord Team<T> {\n    @id(\"shop.team.name\")\n    name: T,\n}\n",
            "whose members are Copy scalars",
        ),
        (
            "invariant",
            "@id(\"shop.team\")\nrecord Team {\n    @id(\"shop.team.size\")\n    size: i64,\n}\n    requires size >= 0\n",
            "through functions of its own module",
        ),
    ] {
        let shapes = replace_exactly_once(
            SHAPES,
            "@id(\"shop.zero\")\n",
            &format!("{declaration}\n@id(\"shop.zero\")\n"),
        );
        let app = replace_exactly_once(
            APP,
            "from shop.shapes as Mode;\n",
            "from shop.shapes as Mode;\nuse type @id(\"shop.team\") from shop.shapes as Team;\n",
        );
        let fixture = project(&format!("type-imports-{label}"), &shapes, &app);
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
        assert!(checked.status.success(), "{label}: {}", stderr(&checked));
        let built = crate::cli_fixture::cli(fixture.root.path(), &["build", "--target", "npm"]);
        assert!(!built.status.success(), "{label}");
        let report = stderr(&built);
        assert!(report.contains("SPX-G172"), "{label}: {report}");
        assert!(report.contains(help), "{label}: {report}");
    }
}

#[test]
fn imported_derived_equality_keeps_opt_in_without_class_parent() {
    let shapes = SHAPES.replace("record Point {", "record Point : Eq {");
    let app = APP.replace(
        "moved.count * 100 + moved.at.x * 10 + moved.at.y",
        "let expected = Spot { x: 5, y: 4 }; if moved.at == expected { moved.count * 100 + 54 } else { 0 }",
    );
    assert_ne!(app, APP);
    let fixture = project("derived-equality-import", &shapes, &app);
    let output = crate::cli_fixture::cli(fixture.root.path(), &["run"]);
    assert!(output.status.success(), "run: {}", stderr(&output));
    assert_eq!(stdout(&output).trim(), RETURNED.to_string());
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let graph: serde_json::Value = serde_json::from_str(snapshot.semantic_graph()).unwrap();
        assert!(graph.to_string().contains("shop.point"));
        let entry = snapshot.entry_program();
        let point = entry
            .types
            .iter()
            .find(|ty| ty.id.as_str() == "shop.point")
            .unwrap();
        assert!(point.derives_equality);
        assert!(entry.declarations.derives_equality(&point.id));
        assert!(entry.declarations.class_parent(&point.id).is_none());
        Ok(())
    })
    .unwrap();
}
