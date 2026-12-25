//! Programs that `check`, `run` and native took and a Web build refused (#3051).

use crate::legacy_web::temporary;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// `for own` loops whose body has a `continue` and no path to its end.
const LOOPS: &str = r#"module app.loops;
@id("app.row") record Row { @id("app.row.name") name: string, @id("app.row.count") count: i64, }
@id("app.first") fn first(words: own Vec<string>) -> i64 {
    let mut size = 0;
    for own word in vec_into_iter<string>(words) {
        if string_len(word) == 0 { continue; }
        size = string_len(word);
        break;
    }
    size
}
@id("app.found") fn found(words: own Vec<string>) -> string {
    for own word in vec_into_iter<string>(words) {
        if string_len(word) < 3 { continue; }
        return word;
    }
    "none"
}
@id("app.total") fn total(rows: own Vec<Row>) -> i64 {
    let mut sum = 0;
    for own row in vec_into_iter<Row>(rows) {
        if row.count == 9 { break; }
        sum = sum * 10 + row.count + string_len(row.name);
        continue;
    }
    sum
}
@id("app.sizes") fn sizes(parts: own Vec<Bytes>) -> i64 {
    let mut sum = 0;
    for own part in vec_into_iter<Bytes>(parts) {
        if byte_len(bytes_as_slice(part)) < 4usize { sum = sum + 1; continue; } else { break; }
    }
    sum
}
@id("app.twice") fn twice(left: own Vec<string>, right: own Vec<string>) -> i64 {
    let mut sum = 0;
    for own word in vec_into_iter<string>(left) {
        if string_len(word) == 0 { continue; }
        if string_len(word) == 2 { sum = sum + 1; continue; }
        sum = sum + string_len(word);
        break;
    }
    for own word in vec_into_iter<string>(right) {
        if string_len(word) != 1 { sum = sum + 1; continue; }
        return sum * 10;
    }
    sum
}
@id("app.words") fn words() -> Vec<string> {
    let some = vec_push<string>(vec_with_capacity<string>(4usize), "");
    vec_push<string>(vec_push<string>(vec_push<string>(some, "ab"), "abcd"), "z")
}
@id("app.rows") fn rows() -> Vec<Row> {
    let some = vec_push<Row>(vec_with_capacity<Row>(3usize), Row { name: "a", count: 1 });
    vec_push<Row>(vec_push<Row>(some, Row { name: "", count: 3 }), Row { name: "bc", count: 9 })
}
@id("app.parts") fn parts() -> Vec<Bytes> {
    let some = vec_push<Bytes>(vec_with_capacity<Bytes>(3usize), bytes_zeroed(1usize));
    vec_push<Bytes>(vec_push<Bytes>(some, bytes_zeroed(2usize)), bytes_zeroed(5usize))
}
@id("app.main") fn main() -> i64 {
    let none = vec_with_capacity<string>(1usize);
    first(words()) * 1000000
        + string_len(found(words())) * 100000
        + first(none) * 1000000
        + total(rows()) * 1000
        + sizes(parts()) * 100
        + twice(words(), words())
}
"#;

fn cli(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .output()
        .unwrap()
}

fn accepted(output: &Output, what: &str) {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{what}: {error}");
}

/// The result of `main` in the Web package of `input`, if Node is here.
fn web_result(input: &Path, web: &Path) -> Option<String> {
    let built = cli(&[
        "build",
        input.to_str().unwrap(),
        "--target",
        "web",
        "-o",
        web.to_str().unwrap(),
    ]);
    accepted(&built, "build --target web");
    if !crate::backend_tools::command_available("node") {
        return None;
    }
    fs::write(
        web.join("probe.mjs"),
        "import {readFile} from 'node:fs/promises';\n\
         import {instantiateBytes} from './semaprax.js';\n\
         const {instance}=await instantiateBytes(await readFile('./app.wasm'));\n\
         console.log(String(instance.exports.semaprax_main()));\n",
    )
    .unwrap();
    let ran = Command::new("node")
        .arg("probe.mjs")
        .current_dir(web)
        .output()
        .unwrap();
    accepted(&ran, "node");
    Some(String::from_utf8(ran.stdout).unwrap())
}

/// `source` gives `value` in the interpreter, as a native program and on Web.
fn same_everywhere(source: &str, value: &str) {
    let root = temporary();
    let input = root.join("input.spx");
    fs::write(&input, source).unwrap();
    let path = input.to_str().unwrap();
    for arguments in [&["run", path][..], &["run", "--native", path][..]] {
        let ran = cli(arguments);
        accepted(&ran, arguments[1]);
        assert_eq!(String::from_utf8(ran.stdout).unwrap(), format!("{value}\n"));
    }
    if let Some(result) = web_result(&input, &root.join("web")) {
        assert_eq!(result, format!("{value}\n"));
    }
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_owned_loop_with_continue_and_no_path_to_its_end_runs_everywhere() {
    same_everywhere(LOOPS, "2423280");
}
