//! What a file may leave out: the identity of `main`, its header, and the
//! width of `i64`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, formatted, graph, hir, parse, verify, write_main_identity};

/// `short` and `explicit` print the same text, that text has the graph of
/// `short` with a named `main`, and no warning remains.
fn same(short: &str, explicit: &str, path: &str) {
    let path = Path::new(path);
    let named = |source: &str| {
        let mut program = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
        let found = verify::verify(&program);
        assert!(found.is_empty(), "{found:?}");
        write_main_identity(&mut program);
        program
    };
    let written = named(short);
    let canonical = format::canonical(&written);
    assert_eq!(canonical, format::canonical(&named(explicit)));
    let printed = parse(&canonical, path).unwrap();
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&printed).unwrap()
    );
    // The formatter adds the comments to this text and is then done.
    let text = formatted(short, path).unwrap();
    assert_eq!(format::canonical(&parse(&text, path).unwrap()), canonical);
    assert_eq!(formatted(&text, path).unwrap(), text);
}

/// The program answers 7 on the interpreter, as native code and in Wasm.
fn answers(source: &str, stem: &str) {
    let directory = crate::temp_dir::TempDir::new(&format!("file-defaults-{stem}"));
    let path = directory.join("tool.spx");
    std::fs::write(&path, source).unwrap();
    let run = |arguments: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{error}");
        String::from_utf8(output.stdout).unwrap()
    };
    let input = path.to_str().unwrap();
    assert_eq!(run(&["run", input]), "7\n");
    if command_available("clang") {
        assert_eq!(run(&["run", input, "--native"]), "7\n");
    }
    if command_available("node") {
        let package = directory.join("web");
        run(&[
            "build",
            input,
            "--target",
            "web",
            "-o",
            package.to_str().unwrap(),
        ]);
        let script = "import(require('node:url').pathToFileURL(process.argv[1]).href).then(async m=>{const b=new Uint8Array(\
                      require('fs').readFileSync(process.argv[2]));\
                      const r=await m.instantiateBytes(b);\
                      console.log(String(r.instance.exports.semaprax_main()))})";
        let output = std::process::Command::new("node")
            .args(["-e", script])
            .args([package.join("semaprax.js"), package.join("app.wasm")])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "7\n", "{error}");
    }
}

#[test]
fn main_without_an_identity_needs_none() {
    let path = Path::new("tool.spx");
    let short = "module app.tool;\nfn main() -> i64 { 7 }\n";
    let explicit = "module app.tool;\n@id(\"app.tool.main\")\nfn main() -> i64 { 7 }\n";
    same(short, explicit, "tool.spx");
    answers(short, "main");
    // A written identity wins, and only `main` may leave it out.
    let source = "module app.tool;\n@id(\"other\") fn main() -> i64 { f() }\nfn f() -> i64 { 7 }\n";
    let named = parse(source, path).unwrap();
    let printed = formatted(source, path).unwrap();
    assert_eq!(printed, format::canonical(&named));
    for found in [
        verify::verify(&named),
        verify::analyze(&named).diagnostics,
        hir::analyze(&named).diagnostics,
    ] {
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, "SPX-S103");
        assert!(found[0].message.contains("`f`"), "{found:?}");
    }
    // A file that gave the identity to another function is not changed.
    let taken = "module app.tool;\n@id(\"app.tool.main\") fn old() -> i64 { 7 }\nfn main() -> i64 { old() }\n";
    let program = parse(taken, path).unwrap();
    assert_eq!(formatted(taken, path).unwrap(), format::canonical(&program));
    assert!(verify::verify(&program).is_empty());
}

/// The program and the revisions that the compiler gave it before `main` could
/// leave out its identity without a warning.
const STORED: &str = r#"module app.tool;

@id("app.tool.helper")
fn helper(value: i64) -> i64
{
    value + 1
}

fn main() -> i64
{
    helper(1)
}
"#;
const STORED_REVISION: &str =
    "sha256:346e280f1ee3bb730394d559229de1207be3abfd7bee9f5bc814d376489bd091";
const STORED_CANDIDATE: &str =
    "sha256:ee529ff6c02d59e0c065358496e0581d8310dccd5e3a664722d87f157f0605bf";

#[test]
fn files_stored_before_still_fit_a_main_without_an_identity() {
    let directory = crate::temp_dir::TempDir::new("file-defaults-stored");
    let source = directory.join("tool.spx");
    let patch = directory.join("rename.spatch");
    std::fs::write(&source, STORED).unwrap();
    std::fs::write(
        &patch,
        format!(
            "base {STORED_REVISION}\nrename app.tool.helper to better\nrequire no-new-effects\n"
        ),
    )
    .unwrap();
    let run = |command: &str| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg(command)
            .args([&source, &patch])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{command}: {error}");
        String::from_utf8(output.stdout).unwrap()
    };
    let impact: serde_json::Value = serde_json::from_str(&run("impact")).unwrap();
    assert_eq!(impact["base_revision"], STORED_REVISION);
    assert_eq!(impact["candidate_revision"], STORED_CANDIDATE);
    let consumers = impact["changes"][0]["source_consumers"].as_array().unwrap();
    assert!(consumers
        .iter()
        .any(|row| row["id"] == "auto:app.tool.main" && row["identity_origin"] == "automatic"));
    run("patch");
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        STORED.replace("helper(", "better(")
    );
}

const WIDTHS: &str = r#"module app.tool;

@id("app.limit")
const LIMIT: int = 3;

@id("app.point")
record Point {
    @id("app.point.x")
    x: int,
}

@id("app.box")
record Pair<T, U> {
    @id("app.box.left")
    left: T,
    @id("app.box.right")
    right: U,
}

@id("app.shape")
variant Shape {
    @id("app.shape.dot")
    Dot,
    @id("app.shape.line")
    Line {
        @id("app.shape.line.length")
        length: int,
    },
}

@id("app.apply")
fn apply(f: fn(int) -> int, value: int) -> int { f(value) }

@id("app.both")
fn both(n: int) -> (int, bool) { (n, true) }

@id("app.pick")
fn pick(values: borrow Vec<int>, o: Option<int>) -> int
    requires values.len() as int > 0
{
    match o { Some(n) => n, None => values[0], }
}

fn main() -> int
{
    let list: Vec<int> = [1, 2];
    let mut sum: int = 0;
    for item in 0..LIMIT { sum += item; }
    let m: Map<string, int> = map_new(4usize);
    let p: Pair<int, bool> = Pair<int, bool> { left: 1, right: true };
    let t: (int, bool) = both(1);
    let s = Shape::Line { length: 1 };
    let l = match s { Shape::Line { length: n } => n, Shape::Dot {} => 0, };
    let o: Option<int> = None;
    let q = apply(fn(y: int) -> int { y - 1 }, 1) + pick(list, o) - 1;
    if p.right && t.1 { sum + p.left + t.0 + l + q + map_len(m) as int + 1 } else { 0 }
}
"#;

#[test]
fn int_is_i64_wherever_a_type_is_written() {
    let explicit = WIDTHS
        .replace("int", "i64")
        .replace("Poi64", "Point")
        .replace("poi64", "point");
    same_types(WIDTHS, &explicit);
    answers(WIDTHS, "int");
}

/// Like [`same`]; `explicit` still has its other short forms.
fn same_types(short: &str, explicit: &str) {
    same(short, explicit, "tool.spx");
    assert!(!format::canonical(&parse(short, Path::new("tool.spx")).unwrap()).contains(": int"));
}

#[test]
fn a_name_int_keeps_its_meaning() {
    let source = r#"module app.tool;

@id("app.cell")
record Cell {
    @id("app.cell.int")
    int: i64,
}

@id("app.twice")
fn twice(int: int) -> int { int + int }

@id("app.main")
fn main() -> int
{
    let int = 1;
    let cell = Cell { int: int };
    let small: int = twice(int);
    let next = if int < small && small > int { int } else { 0 };
    match Option<int>::Some { value: int } { Some(kept) => kept + cell.int + small + next + int + 1, None => 0, }
}
"#;
    let program = parse(source, Path::new("tool.spx")).unwrap();
    let canonical = format::canonical(&program);
    assert!(
        canonical.contains("fn twice(int: i64) -> i64"),
        "{canonical}"
    );
    assert!(canonical.contains("Cell { int: int }"), "{canonical}");
    assert!(
        canonical.contains("let small: i64 = twice(int);"),
        "{canonical}"
    );
    assert!(canonical.contains("{ value: int }"), "{canonical}");
    let found = verify::verify(&program);
    assert!(found.is_empty(), "{found:?}");
    answers(source, "int-name");

    // A file's own type `int` is that type everywhere in the file.
    for own in [
        "@id(\"t\") record int { @id(\"t.v\") v: i64, }\n@id(\"f\") fn f(a: int) -> i64 { a.v }",
        "@id(\"t\") record Box<int> { @id(\"t.v\") v: int, }\n@id(\"f\") fn f(a: Box<bool>) -> i64 { if a.v { 1 } else { 0 } }",
    ] {
        let source = format!("module app.tool;\n{own}\n@id(\"m\") fn main() -> i64 {{ 7 }}\n");
        let program = parse(&source, Path::new("tool.spx")).unwrap();
        let found = verify::verify(&program);
        assert!(found.is_empty(), "{found:?}");
        assert!(format::canonical(&program).contains(": int"));
    }
}

const HEADERLESS: &str =
    "// A tool.\nfn main() -> i64 { helper() }\n@id(\"tool.helper\") fn helper() -> i64 { 7 }\n";

#[test]
fn a_file_without_a_header_is_named_after_itself() {
    let source = |module: &str| {
        format!(
            "module {module};\n{}",
            HEADERLESS.replace("fn main", &format!("@id(\"{module}.main\") fn main"))
        )
    };
    for (path, module) in [
        ("tool.spx", "tool"),
        ("some/where/tool.spx", "tool"),
        ("C:\\work\\tool.spx", "tool"),
        ("my-tool.v2.spx", "my_tool_v2"),
        ("2048.spx", "_2048"),
        ("gr\u{fc}\u{df}e.spx", "gr__e"),
        ("module.spx", "module"),
    ] {
        same(HEADERLESS, &source(module), path);
        assert_eq!(parse(HEADERLESS, Path::new(path)).unwrap().module, module);
    }
    answers(HEADERLESS, "header");
    // Without a source file name, and for anything that is not a SEMAPRAX
    // declaration, the header is still required.
    for (text, path) in [
        (HEADERLESS, "tool"),
        (HEADERLESS, ".spx"),
        ("def main(): return 1", "tool.spx"),
        ("", "tool.spx"),
    ] {
        let error = parse(text, Path::new(path)).unwrap_err();
        assert_eq!(
            (error.code, &*error.message),
            ("SPX-P104", "expected `module`")
        );
        assert!(error.help.unwrap().contains("module dotted.name;"));
    }
    // An import names no header either.
    let import = "use function @id(\"m.f\") from m as f;\nfn main() -> i64 { f() }\n";
    assert_eq!(
        parse(import, Path::new("tool.spx"))
            .unwrap()
            .module_uses
            .len(),
        1
    );
}

#[test]
fn a_project_source_still_needs_its_header() {
    let directory = crate::temp_dir::TempDir::new("file-defaults-project");
    let root = directory.join("app");
    let cli = |arguments: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .arg(&root)
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    assert!(cli(&["new"]).0);
    let core = root.join("src/core.spx");
    let text = std::fs::read_to_string(&core).unwrap();
    let (header, rest) = text.split_once('\n').unwrap();
    assert!(header.starts_with("module "));
    std::fs::write(&core, rest).unwrap();
    for (command, code) in [("check", "SPX-G170"), ("fmt", "SPX-P104")] {
        let (done, error) = cli(&[command]);
        assert!(!done);
        assert!(
            error.contains(code) && error.contains("module dotted.name;"),
            "{command}: {error}"
        );
        assert_eq!(std::fs::read_to_string(&core).unwrap(), rest);
    }
}
