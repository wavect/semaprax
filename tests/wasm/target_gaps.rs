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

/// The three byte-iterator inputs from the #3021 survey. The feasibility
/// and composition inputs differ only in the name of the module.
#[test]
fn the_survey_byte_iterators_resume_before_break() {
    let one = r#"module lexical.graph.overlay;
@id("app.main") fn main()->i64 {
 let a=vec_push<Bytes>(vec_with_capacity<Bytes>(2usize),bytes_zeroed(1usize));
 let values=vec_push<Bytes>(a,bytes_zeroed(2usize));
 let mut seen=0;
 for own item in vec_into_iter<Bytes>(values) {
  seen=seen+1;
  if seen==1 {continue;} else {0}
  break;
 }
 return seen;
}"#;
    let two = r#"module lexical.iterator.closed;
@id("app.main") fn main()->i64 ensures result==33 {
 let a=vec_push<Bytes>(vec_with_capacity<Bytes>(4usize),bytes_zeroed(1usize));
 let b=vec_push<Bytes>(a,bytes_zeroed(2usize));
 let c=vec_push<Bytes>(b,bytes_zeroed(3usize));
 let values=vec_push<Bytes>(c,bytes_zeroed(4usize));
 let mut seen=0;let mut total=0;
 for own item in vec_into_iter<Bytes>(values) {
  let width=byte_len(bytes_as_slice(item));
  seen=seen+1;
  if seen==1 {continue;} else {0}
  if width==2usize {continue;} else {0}
  total=total+3;
  break;
 }
 return total+seen*10;
}"#;
    same_everywhere(one, "2");
    same_everywhere(two, "33");
    same_everywhere(
        &two.replace("lexical.iterator.closed", "iterator.feasibility"),
        "33",
    );
}

/// The original #3021 case selects one of two existing owners. Each row
/// owns a text and the unselected iterator also has to be dropped.
#[test]
fn an_if_selects_either_owned_iterator_over_rows() {
    let source = r#"module gap.iter;

@id("gap.q")
record Q
{
    @id("gap.q.n")
    n: i64,

    @id("gap.q.t")
    t: string,
}

@id("gap.pick")
fn pick(b: bool, p: own Iter<Q>, q: own Iter<Q>) -> i64
{
    let mut total = 0;
    let rest = if b { p } else { q };
    for own item in rest { total += item.n; }
    total
}

@id("app.main")
fn main() -> i64
{
    let a = vec_push<Q>(vec_with_capacity<Q>(1usize), Q { n: 1, t: "a" });
    let b = vec_push<Q>(vec_with_capacity<Q>(1usize), Q { n: 2, t: "b" });
    pick(true, vec_into_iter<Q>(a), vec_into_iter<Q>(b))
}
"#;
    same_everywhere(source, "1");
    same_everywhere(&source.replace("pick(true,", "pick(false,"), "2");
}

/// Functions that `main` does not reach, in forms that no build lowers.
const UNREACHED: &str = r#"module app.unused;
@id("app.host") interface Host permits {} {
    @id("app.host.invert")
    import rust fn invert(value: bool) -> bool effects {} failure infallible;
}
@id("app.ask") fn ask(value: i64) -> i64 yields i64 -> i64 {
    yield value
}
@id("app.flip") fn flip(value: bool) -> bool { invert(value) }
@id("app.twice") fn twice(value: i64) -> i64 { value * 2 }
@id("app.main") fn main() -> i64 { twice(21) }
"#;

const READER: &str = r#"module app.reader;
permit { process.stdin.read }
@id("app.count") fn count(reader: borrow StdinReader) -> usize { byte_len(stdin_stream_chunk(reader)) }
@id("app.main") fn main() -> i64 { 0 }
"#;

fn build(input: &Path, output: &Path, arguments: &[&str]) -> Output {
    let mut all = vec!["build", input.to_str().unwrap()];
    all.extend(["-o", output.to_str().unwrap()]);
    all.extend(arguments);
    cli(&all)
}

#[test]
fn what_main_does_not_reach_is_left_out_of_a_build() {
    same_everywhere(UNREACHED, "42");

    let root = temporary();
    let input = root.join("input.spx");
    fs::write(&input, READER).unwrap();
    let native = root.join("native");
    accepted(&build(&input, &native, &["--target", "native"]), "native");
    assert!(Command::new(&native).status().unwrap().success());
    let web = root.join("web");
    accepted(&build(&input, &web, &["--target", "web"]), "web");

    // The package names the whole file.
    fs::write(&input, UNREACHED).unwrap();
    let whole = semaprax::check(UNREACHED, input.to_str().unwrap()).unwrap();
    let web = root.join("exports");
    let twice = build(&input, &web, &["--target", "web", "--export", "app.twice"]);
    accepted(&twice, "--export app.twice");
    let manifest = fs::read_to_string(web.join("semaprax.scalar-exports.json")).unwrap();
    assert!(manifest.contains(&semaprax::graph::revision(&whole)));
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_exported_function_is_never_left_out() {
    let root = temporary();
    let input = root.join("input.spx");
    fs::write(&input, UNREACHED).unwrap();
    let output = root.join("web");
    for export in ["app.ask", "app.flip"] {
        let refused = build(&input, &output, &["--target", "web", "--export", export]);
        assert_eq!(refused.status.code(), Some(1), "{export}: {refused:?}");
        assert!(!output.exists(), "{export}");
    }
    // A mistake in a function that would be left out still refuses the file.
    let wrong = UNREACHED.replace("{ invert(value) }", "{ missing(value) }");
    fs::write(&input, wrong).unwrap();
    let refused = build(&input, &output, &["--target", "web"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    fs::remove_dir_all(&root).unwrap();
}

/// One function of each form that no engine runs in a single file.
const FORMS: [&str; 3] = [
    "@id(\"app.form\") fn form(value: i64) -> i64 yields i64 -> i64 { yield value }",
    "@id(\"app.host\") interface Host permits {} {
    @id(\"app.host.invert\")
    import rust fn invert(value: bool) -> bool effects {} failure infallible;
}
@id(\"app.form\") fn form(value: i64) -> i64 { if invert(value > 0) { 1 } else { 0 } }",
    "@id(\"app.form\") fn form(value: i64) -> i64 uses { process.stdin.read } {
    let mut reader = stdin_stream_open();
    while !stdin_stream_eof(reader) { reader = stdin_stream_next(reader); 0 }
    value
}",
];

const SAYS: &str = r#"
@id("app.say") fn say() -> i64 uses { process.stdout.write } { println("hi"); 0 }
@id("app.test") fn test_say() -> i64 uses { process.stdout.write } { say() }
@id("app.main") fn main() -> i64 uses { process.stdin.read, process.stdout.write } { say() }
"#;

fn says(form: &str) -> String {
    format!(
        "module app.says;\npermit {{ process.stdin.read, process.stdout.write }}\n{form}\n{SAYS}"
    )
}

/// `semaprax test --json` of `path` on each engine that is here.
fn tested(path: &str) -> Vec<Output> {
    let mut found = vec![
        cli(&["test", path, "--json"]),
        cli(&["test", path, "--json", "--target", "native"]),
    ];
    if crate::backend_tools::command_available("node") {
        found.push(cli(&["test", path, "--json", "--target", "wasm"]));
    }
    found
}

/// The interpreter leaves out what a build leaves out.
#[test]
fn every_engine_leaves_out_the_same_functions() {
    let root = temporary();
    let input = root.join("input.spx");
    let path = input.to_str().unwrap();
    for (index, form) in FORMS.iter().enumerate() {
        fs::write(&input, says(form)).unwrap();
        for arguments in [&["run", path][..], &["run", "--native", path][..]] {
            let ran = cli(arguments);
            accepted(&ran, form);
            assert_eq!(String::from_utf8(ran.stdout).unwrap(), "hi\n", "{form}");
        }
        let web = root.join(format!("web{index}"));
        accepted(&build(&input, &web, &["--target", "web"]), form);

        // A test needs only what it reaches, also where `main` reaches more.
        let alone = says(form);
        let main_reaches = alone.replace(
            "process.stdin.read, process.stdout.write } { say() }",
            "process.stdin.read, process.stdout.write } { form(0) }",
        );
        assert_ne!(alone, main_reaches);
        for source in [&alone, &main_reaches] {
            fs::write(&input, source).unwrap();
            for ran in tested(path) {
                accepted(&ran, source);
                let report: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
                assert_eq!(report["passed"], true, "{report}");
                assert_eq!(report["tests"][0]["stdout"], "hi\n", "{report}");
            }
        }
    }
    fs::remove_dir_all(&root).unwrap();
}

/// What `main` or a test reaches stays refused, and nothing runs before.
#[test]
fn what_main_or_a_test_reaches_is_refused_on_every_engine() {
    let root = temporary();
    let input = root.join("input.spx");
    let path = input.to_str().unwrap();
    for form in FORMS {
        let calls = says(form)
            .replace(
                "process.stdout.write } { say() }",
                "process.stdout.write } { say() + form(0) }",
            )
            .replace("\"app.test\")", "\"app.test\") @given_stdin(\"\")")
            .replace(
                "test_say() -> i64 uses {",
                "test_say() -> i64 uses { process.stdin.read,",
            );
        semaprax::check(&calls, path).unwrap();
        fs::write(&input, &calls).unwrap();
        for arguments in [&["run", path][..], &["run", "--native", path][..]] {
            let ran = cli(arguments);
            assert_eq!(ran.status.code(), Some(1), "{form}: {ran:?}");
            assert!(ran.stdout.is_empty(), "{form}: {ran:?}");
        }
        for ran in tested(path) {
            assert_eq!(ran.status.code(), Some(1), "{form}: {ran:?}");
        }
    }
    // The last one, a reader, has one code in the interpreter and natively.
    for arguments in [&["run", path][..], &["run", "--native", path][..]] {
        let error = String::from_utf8(cli(arguments).stderr).unwrap();
        assert!(error.contains("SPX-T273"), "{error}");
    }
    fs::remove_dir_all(&root).unwrap();
}

/// Lists that grow on one path behind an owner that stays live: the key that a
/// map read, a list declared later, and a text behind a list that was replaced
/// (#3069). Each was refused with `SPX-H006`.
#[test]
fn a_list_grows_on_one_path_behind_every_live_owner_everywhere() {
    let program = |body: &str| {
        format!("module app.grows;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
    };
    same_everywhere(
        &program(
            r#"    let a: Map<string, i64> = {"q": 4};
    let mut x: Vec<i64> = [];
    let mut y: Vec<i64> = [];
    let w = a["q"];
    if w > 1 { x.push(1); y.push(w); y.push(a["q"] + 1); }
    if w > 9 { y.push(7); }
    x[0] * 100 + y[0] * 10 + y[1]"#,
        ),
        "145",
    );
    same_everywhere(
        &program(
            r#"    let mut y: Vec<i64> = [];
    let z: Vec<i64> = [5];
    if y.len() == 0 { y.push(1); y.push(2); }
    y[0] * 100 + y[1] * 10 + z[0]"#,
        ),
        "125",
    );
    same_everywhere(
        &program(
            r#"    let mut keys: Vec<string> = ["a", "b"];
    let key: string = "a";
    keys = keys.filter(|k| k != key);
    keys.push(key);
    i64_from_usize(keys.len()) * 10 + string_len(keys[1])"#,
        ),
        "21",
    );
    // A value that waits for the operand that changes the list, and a list
    // literal whose element changes another list twice (#3081).
    same_everywhere(
        &program(
            r#"    let mut v: Vec<i64> = [1, 2];
    let text = string_format("{} {}", vec_text_i64(v), if v[1] != 1 { v[0] = v[0] * 2; 1 } else { 1 });
    string_len(text) * 10 + v[0]"#,
        ),
        "82",
    );
    same_everywhere(
        &program(
            r#"    let mut v: Vec<i64> = [1, 2, 3];
    let c: Option<i64> = Some(4);
    let w: Vec<i64> = [3, match c {
        Some(n) => { v[2] = 5; if v[0] != 1 { 0 } else { v[1] = 6; n } },
        None => 1,
    }];
    w[1] * 100 + v[1] * 10 + v[2]"#,
        ),
        "465",
    );
    // An arm that only names a list gives it away, also in two arms.
    same_everywhere(
        &program(
            r#"    let a: Vec<i64> = [1];
    let b: Vec<i64> = [2];
    let c: Vec<i64> = [3];
    let k = 2;
    let d: Vec<i64> = match k { 1 => a, _ => b, };
    let e: Vec<i64> = match k == 2 { true => c, _ => [4], };
    let f: Vec<i64> = match k { 1 => d, 5 => e, _ => d, };
    f[0]"#,
        ),
        "2",
    );
    // Two changes on one path with only a record behind the list (#3081).
    same_everywhere(
        r#"module app.behind;
@id("app.row")
record Row { @id("app.row.n") n: i64, @id("app.row.name") name: string, }
@id("app.size")
fn size(k: i64) -> i64
{
    let mut v: Vec<i64> = [3, 1, 2];
    let x = Row { n: k, name: "ab" };
    if x.n > 1 {
        v[0] = 7;
        if x.n > 2 { v[1] = 8; }
    }
    // A table behind the list that is only read counts too.
    let rows: Vec<Row> = [Row { n: 1, name: "b" }];
    if x.n > 0 {
        v[2] = v[2] + 1;
        if x.n > 2 { v[2] = v[2] - rows[0].n; }
    }
    v[0] * 100 + v[1] * 10 + string_len(x.name) + v[2] - v[2]
}
@id("app.main")
fn main() -> i64
{
    size(1) * 1000000 + size(2) * 1000 + size(3)
}
"#,
        "312712782",
    );
    // A `match` with a range behind a record that gave a field away (#3081).
    same_everywhere(
        r#"module app.guards;
@id("app.shop")
record Shop { @id("app.shop.n") n: i64, @id("app.shop.tags") tags: Vec<i64>, }
@id("app.size")
fn size(s: own Shop, k: i64) -> i64
{
    let mut tags = s.tags;
    tags[0] = 3;
    let z = match k { 1..=4 => 1, _ => 2 };
    tags[0] * 10 + z
}
@id("app.main")
fn main() -> i64
{
    size(Shop { n: 1, tags: [1] }, 4) * 100 + size(Shop { n: 1, tags: [1] }, 5)
}
"#,
        "3132",
    );
    same_everywhere(
        r#"module app.fields;
@id("app.state")
record State { @id("app.state.keys") keys: Vec<string>, @id("app.state.last") last: string, }
@id("app.main")
fn main() -> i64
{
    let mut s = State { keys: ["a", "b"], last: "a" };
    let key: string = "a";
    s.keys = s.keys.filter(|k| k != key);
    s.keys.push(key);
    i64_from_usize(s.keys.len()) * 10 + string_len(s.last)
}
"#,
        "21",
    );
}

#[test]
fn nested_updates_keep_the_outer_lists_cleanup_position() {
    // All paths update v. The two inner paths still have to join the outer
    // path, where v was renewed in front of w (#3081).
    let source = r#"module app.paths;
@id("app.pick")
fn pick(n: i64) -> i64 {
    let mut v: Vec<i64> = [0];
    let w: Vec<i64> = [4];
    if n == 0 {
        v[0] = 1;
    } else {
        v[0] = 2;
        if n == 1 { v[0] = 3; } else { v[0] = 4; }
    }
    v[0] * 10 + w[0]
}
@id("app.main")
fn main() -> i64 { pick(0) * 10000 + pick(1) * 100 + pick(2) }
"#;
    let program = semaprax::check(source, "paths.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let reparsed = semaprax::check(&canonical, "paths.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&reparsed), canonical);
    let graph = semaprax::graph::to_json(&program).unwrap();
    semaprax::graph::verify_json(&program, &graph).unwrap();
    assert_eq!(graph, semaprax::graph::to_json(&reparsed).unwrap());
    let document: serde_json::Value = serde_json::from_str(&graph).unwrap();
    let updates = document["vec_loop_renewal"]["updates"].as_array().unwrap();
    assert_eq!(updates.len(), 4);
    assert!(updates
        .iter()
        .all(|update| update["function"] == "app.pick"));
    same_everywhere(source, "143444");

    let invalid = source.replace("v[0] = 3;", "v = v;");
    let errors = semaprax::check(&invalid, "paths.spx").unwrap_err();
    assert!(errors.iter().any(|d| d.code == "SPX-U105"), "{errors:?}");
}
