//! What a file may leave out: the identity of `main`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

/// `short` prints as `explicit`, both have one graph, and no warning remains.
fn same(short: &str, explicit: &str, path: &str) {
    let path = Path::new(path);
    let written = parse(short, path).unwrap_or_else(|error| panic!("{error}\n{short}"));
    let canonical = format::canonical(&parse(explicit, path).unwrap());
    assert_eq!(format::canonical(&written), canonical);
    let printed = parse(&canonical, path).unwrap();
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&printed).unwrap()
    );
    let found = verify::verify(&written);
    assert!(found.is_empty(), "{found:?}");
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
        let script = "import(process.argv[1]).then(async m=>{const b=new Uint8Array(\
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
fn main_without_an_identity_has_a_fixed_one() {
    let short = "module app.tool;\nfn main() -> i64 { 7 }\n";
    let explicit = "module app.tool;\n@id(\"app.tool.main\")\nfn main() -> i64 { 7 }\n";
    same(short, explicit, "tool.spx");
    answers(short, "main");
    // A written identity wins, and only `main` has a default.
    let named = parse(
        "module app.tool;\n@id(\"other\") fn main() -> i64 { f() }\nfn f() -> i64 { 7 }\n",
        Path::new("tool.spx"),
    )
    .unwrap();
    assert_eq!(named.functions[0].stable_id, "other");
    assert_eq!(named.functions[1].stable_id, "auto:app.tool.f");
    let found = verify::verify(&named);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-S103");
    // A file that gave the identity to another function keeps its meaning.
    let taken = parse(
        "module app.tool;\n@id(\"app.tool.main\") fn old() -> i64 { 7 }\nfn main() -> i64 { old() }\n",
        Path::new("tool.spx"),
    )
    .unwrap();
    assert_eq!(taken.functions[1].stable_id, "auto:app.tool.main");
    assert!(verify::verify(&taken)
        .iter()
        .all(|found| found.code == "SPX-S103"));
}
