//! Programs that print, in the real web package under Node: the interpreter
//! and native C11 publish the bytes that a successful call returns (#2958).

use super::owned_string_loops_v1::support::Fixture;
use super::printing_programs::{main_with, printing, HELPERS, RECORDS, REPEATED};
use crate::backend_tools::command_available;
use semaprax::wasm::{self, internal_strings::build_toolkit_web_from_source};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

/// Loads the published package as a Node program does, calls `ids` in order on
/// one instance and prints one JSON line per outcome.
const LOADER: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiate}=await import('./semaprax.js');
const bytes=new Uint8Array(await readFile('./app.wasm'));
const imports=WebAssembly.Module.imports(await WebAssembly.compile(bytes));
if(imports.filter(item=>item.name==='output_write').length!==1)throw Error('output import');
const api=await instantiate(bytes);
const text=value=>value===undefined?null:new TextDecoder('utf-8',{fatal:true}).decode(value);
for(const id of process.argv.slice(2)){
  const {kind,value,domain,code,cause,stdout,stderr}=api.call(id);
  console.log(JSON.stringify({kind,value:String(value),failure:domain===undefined?cause:`${domain} ${code}`,stdout:text(stdout),stderr:text(stderr)}));
}
"#;

/// The page of the package with the few browser objects it uses. Submits the
/// form and prints the transcript.
const PAGE: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const found=new Map();
const element=()=>({selectedIndex:0,on:{},append(){},replaceChildren(){},addEventListener(name,act){this.on[name]=act}});
globalThis.document={createElement:element,querySelector(name){if(!found.has(name))found.set(name,element());return found.get(name)}};
globalThis.fetch=async path=>new Response(await readFile(path));
await import('./app.js');
for(let wait=0;wait<500&&found.get('#call-form')===undefined;wait++)await new Promise(done=>setTimeout(done,10));
found.get('#call-form').on.submit({preventDefault(){}});
process.stdout.write(found.get('#transcript').textContent);
"#;

/// Calls `semaprax_main` of the default package three times on one instance and
/// prints the same lines as `LOADER`.
const MAIN: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const {instantiateBytes,semanticStatus}=await import('./semaprax.js');
const {instance,output}=await instantiateBytes(await readFile('./app.wasm'));
const text=value=>new TextDecoder('utf-8',{fatal:true}).decode(value);
for(let call=0;call<3;call++){
  let line;
  try{
    const value=String(instance.exports.semaprax_main()),{stdout,stderr}=output();
    line={kind:'success',value,stdout:text(stdout),stderr:text(stderr)};
  }catch(error){
    const status=semanticStatus(error),{stdout,stderr}=output();
    if(status===null)throw error;
    line={kind:'failure',failure:`${status.domain_id} ${status.code}`,stdout:text(stdout)||null,stderr:text(stderr)||null};
  }
  console.log(JSON.stringify(line));
}
"#;

/// The script of the default page, with the one browser object it uses.
const DEFAULT_PAGE: &str = r#"import {readFile} from 'node:fs/promises';
import {webcrypto} from 'node:crypto';
if(globalThis.crypto===undefined)Object.defineProperty(globalThis,'crypto',{value:webcrypto});
const result={};
globalThis.document={querySelector:()=>result};
globalThis.fetch=async()=>new Response(await readFile('./app.wasm'));
const script=(await readFile('./index.html','utf8')).split('<script type="module">')[1].split('</script>')[0];
const {writeFile}=await import('node:fs/promises');
await writeFile('./page.mjs',script);
await import('./page.mjs');
process.stdout.write(result.value);
"#;

fn main_package<T>(source: &str, check: impl FnOnce(&Path) -> T) -> T {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let program = semaprax::parse(source, Path::new("printing.spx")).unwrap();
    wasm::build_web(&program, &output).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    let result = check(&output);
    std::fs::remove_dir_all(&output).unwrap();
    fixture.cleanup();
    result
}

fn main_calls(source: &str) -> Vec<Value> {
    main_package(source, |web| node(web, MAIN, &[]))
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn package<T>(source: &str, ids: &[&str], check: impl FnOnce(&Path) -> T) -> T {
    let fixture = Fixture::new(source);
    let output = fixture.root.join("web");
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    build_toolkit_web_from_source(&fixture.source, &output, &ids)
        .unwrap_or_else(|errors| panic!("{errors:?}\n{source}"));
    let result = check(&output);
    std::fs::remove_dir_all(&output).unwrap();
    fixture.cleanup();
    result
}

fn node(directory: &Path, script: &str, arguments: &[&str]) -> String {
    std::fs::write(directory.join("probe.mjs"), script).unwrap();
    let output = Command::new("node")
        .current_dir(directory)
        .arg("probe.mjs")
        .args(arguments)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// The outcomes of calling `ids` in order on one instance.
fn calls(source: &str, exports: &[&str], ids: &[&str]) -> Vec<Value> {
    let lines = package(source, exports, |web| node(web, LOADER, ids));
    lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn run(source: &str, native: bool) -> (Option<i32>, String, String) {
    let output = crate::probes::run_cli(source, "printing-web", native);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn engines() -> Vec<bool> {
    let native = command_available("clang").then_some(true);
    std::iter::once(false).chain(native).collect()
}

/// `main` prints the same bytes on every engine, and again on each call.
fn prints(source: &str, value: i64, stdout: &str) {
    for native in engines() {
        // A program that may only print also prints the value of `main`.
        assert_eq!(
            run(source, native),
            (Some(0), format!("{stdout}{value}\n"), String::new()),
            "native={native}\n{source}"
        );
    }
    if command_available("node") {
        let toolkit = calls(source, &["main"], &["main"; 3]);
        for outcome in toolkit.into_iter().chain(main_calls(source)) {
            assert_eq!(outcome["kind"], "success", "{outcome}\n{source}");
            assert_eq!(outcome["value"], value.to_string(), "{source}");
            assert_eq!(outcome["stdout"], stdout, "{source}");
            assert_eq!(outcome["stderr"], "", "{source}");
        }
    }
}

/// `main` fails the same way on every engine and publishes nothing.
fn fails(source: &str, texts: [&str; 2], failure: &str) {
    for native in engines() {
        let (code, stdout, stderr) = run(source, native);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "native={native}");
        let text = texts[usize::from(native)];
        assert!(stderr.contains(text), "native={native}: {stderr}");
    }
    if command_available("node") {
        let toolkit = calls(source, &["main"], &["main"; 3]);
        for outcome in toolkit.into_iter().chain(main_calls(source)) {
            assert_eq!(outcome["failure"], failure, "{outcome}\n{source}");
            assert_eq!(outcome["stdout"], Value::Null, "{source}");
            assert_eq!(outcome["stderr"], Value::Null, "{source}");
        }
    }
}

fn lines(count: usize) -> String {
    printing(&format!(
        "    let line = \"{}\";\n    for i in 0..{count} {{\n        println(line);\n    }}\n    0",
        "x".repeat(1023)
    ))
}

const ARITHMETIC: [&str; 2] = ["semaprax.arithmetic.v1", "checked arithmetic failure"];
const OVER_BUDGET: &str = "semaprax.command-output.v1";

#[test]
fn printed_lines_agree_on_every_engine() {
    prints(&printing("    println(\"hi é\");\n    0"), 0, "hi é\n");
    prints(
        &printing("    println(\"one\");\n    println(\"two\");\n    println(\"\");\n    println(\"three\");\n    7"),
        7,
        "one\ntwo\n\nthree\n",
    );
    prints(
        &main_with(
            "process.stdout.write",
            RECORDS,
            "    let view = \"=\";\n    println(line(\"sum\", string_as_str(view), Point { x: 1, y: 2 }));\n    0",
        ),
        0,
        "sum=3\n",
    );
    // A loop, writers called from `main`, and explicit writes of a named view.
    prints(REPEATED, 0, "start\n0\n1\none2\na=1\nb=2\nlarge\ntotal 6\n");
    // Array bytes are guest memory, not text.
    prints(
        &printing("    let bytes = [111u8, 107u8];\n    let view = array_as_slice(bytes);\n    let count = stdout_write(view);\n    0"),
        0,
        "ok",
    );
}

#[test]
fn the_output_budget_agrees_on_every_engine() {
    let full = format!("{}\n", "x".repeat(1023)).repeat(64);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64), 0, &full);
    fails(&lines(65), [OVER_BUDGET; 2], "semaprax.command-output.v1 1");
}

/// The appends run in functions below the loop, so no single call and no single
/// pass is over the budget; only the sum of the nested ones is (#2957).
#[test]
fn nested_appends_share_the_budget_on_every_engine() {
    let text = "x".repeat(509);
    let twice = "@id(\"p.twice\")\nfn twice(text: borrow str)\n    uses { process.stdout.write }\n{\n    for i in 0..2 {\n        each(text);\n    }\n}\n\n";
    let lines = |count: usize, more: &str| {
        main_with(
            "process.stdout.write",
            &format!("{HELPERS}{twice}"),
            &format!("    let line = \"{text}\";\n    for i in 0..{count} {{\n        twice(string_as_str(line));\n    }}\n{more}    0"),
        )
    };
    let full = format!("<{text}>\n").repeat(128);
    assert_eq!(full.len(), 65_536);
    prints(&lines(64, ""), 0, &full);
    for source in [
        lines(65, ""),
        // One more byte, written by `main` itself.
        lines(64, "    println(\"\");\n"),
        // The failing append is the first of its pass.
        lines(63, "    println(\"\");\n    twice(string_as_str(line));\n"),
    ] {
        fails(&source, [OVER_BUDGET; 2], "semaprax.command-output.v1 1");
    }
}

#[test]
fn a_failure_after_output_publishes_nothing_on_every_engine() {
    let division = "    println(\"first\");\n    let zero = 0;\n    let bad = 1 / zero;\n    println(\"second\");\n    0";
    fails(&printing(division), ARITHMETIC, "semaprax.arithmetic.v1 4");
    let contract = printing("    println(\"first\");\n    1").replace(
        "    uses { process.stdout.write }\n",
        "    uses { process.stdout.write }\n    ensures result == 0\n",
    );
    fails(&contract, ["ensures"; 2], "semaprax.contract.v1 2");
}

/// Both channels share the budget, and the failing write may be on stderr.
#[test]
fn both_channels_leave_in_one_successful_call() {
    let both = |text: &str| {
        main_with(
            "process.stderr.write, process.stdout.write",
            "",
            &format!("    let note = \"{text}\";\n    println(note);\n    println(note);\n    let bytes = str_as_bytes(string_as_str(note));\n    let count = stderr_write(bytes);\n    0"),
        )
    };
    let (small, large) = (both("e"), both(&"e".repeat(30_000)));
    for native in engines() {
        assert_eq!(
            run(&small, native),
            (Some(0), "e\ne\n".to_owned(), "e".to_owned())
        );
    }
    if command_available("node") {
        let toolkit = calls(&small, &["main"], &["main"; 2]);
        for outcome in toolkit.into_iter().chain(main_calls(&small)) {
            assert_eq!(outcome["stdout"], "e\ne\n");
            assert_eq!(outcome["stderr"], "e");
        }
    }
    fails(&large, [OVER_BUDGET; 2], "semaprax.command-output.v1 1");
}

/// A single write has no checked failure. Where the other engines stop the
/// run, the module reports capacity and stays usable.
#[test]
fn one_text_over_the_limit_is_a_capacity_outcome() {
    let long = |count: usize| {
        printing(&format!(
            "    let mut text = \"\";\n    for i in 0..{count} {{\n        text += \"{}\";\n    }}\n    text += \"{}\";\n    println(text);\n    0",
            "x".repeat(1024),
            "y".repeat(1023)
        ))
    };
    prints(
        &long(63),
        0,
        &format!("{}{}\n", "x".repeat(63 * 1024), "y".repeat(1023)),
    );
    let over = long(63).replace("println(text)", "text += \"z\";\n    println(text)");
    for native in engines() {
        let (code, stdout, _) = run(&over, native);
        assert_ne!(code, Some(0), "native={native}");
        assert_eq!(stdout, "", "native={native}");
    }
    if command_available("node") {
        for outcome in calls(&over, &["main"], &["main"; 2]) {
            assert_eq!(outcome["kind"], "capacity", "{outcome}");
            assert_eq!(outcome["failure"], "value_bytes");
            assert_eq!(outcome["stdout"], Value::Null);
        }
    }
}

/// One instance keeps no byte of an earlier call, whether it succeeded,
/// failed in the source or exceeded the budget.
#[test]
fn one_instance_starts_every_call_with_empty_output() {
    if !command_available("node") {
        return;
    }
    let source = main_with(
        "process.stdout.write",
        &format!(
            "@id(\"p.fail\")\nfn fail(zero: i64) -> i64\n    uses {{ process.stdout.write }}\n{{\n    println(\"lost\");\n    1 / zero\n}}\n\n@id(\"p.divide\")\nfn divide() -> i64\n    uses {{ process.stdout.write }}\n{{\n    fail(0)\n}}\n\n@id(\"p.over\")\nfn over() -> bool\n    uses {{ process.stdout.write }}\n{{\n    let line = \"{}\";\n    for i in 0..70 {{\n        println(line);\n    }}\n    true\n}}\n\n",
            "x".repeat(1023)
        ),
        "    println(\"kept\");\n    println(string_from_i64(2));\n    0",
    );
    let order = ["main", "p.divide", "main", "p.over", "main", "main"];
    let found = calls(&source, &["main", "p.divide", "p.over"], &order);
    let found: Vec<_> = found
        .iter()
        .map(|outcome| outcome["stdout"].as_str().or(outcome["failure"].as_str()))
        .collect();
    let kept = Some("kept\n2\n");
    assert_eq!(
        found,
        [
            kept,
            Some("semaprax.arithmetic.v1 4"),
            kept,
            Some("semaprax.command-output.v1 1"),
            kept,
            kept
        ]
    );
}

#[test]
fn the_package_page_shows_the_output_of_a_call() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    println(\"out\");\n    println(\"more\");\n    let note = \"err\";\n    let bytes = str_as_bytes(string_as_str(note));\n    let count = stderr_write(bytes);\n    3",
    );
    package(&source, &["main"], |web| {
        let read = |name: &str| std::fs::read_to_string(web.join(name)).unwrap();
        let capabilities = "\"capabilities\":[\"process.stderr.write\",\"process.stdout.write\"]";
        assert!(read("semaprax.manifest.json").contains(capabilities));
        assert!(read("semaprax.internal-strings.json").contains(capabilities));
        let declarations = read("semaprax.d.ts");
        assert!(declarations.contains("stdout: Uint8Array; stderr: Uint8Array"));
        assert!(declarations.contains("'semaprax.command-output.v1'"));
        if command_available("node") {
            assert_eq!(
                node(web, PAGE, &[]),
                "err\nout\nmore\n{\n  \"kind\": \"success\",\n  \"value\": \"3\"\n}"
            );
        }
    });
}

/// Vectors, maps and named static views print from the default package, which needs no profile.
#[test]
fn the_default_package_prints_values_outside_the_toolkit() {
    let helpers = "@id(\"p.join\")\nfn join(items: borrow Vec<string>) -> string\n{\n    let mut text = \"\";\n    for item in items {\n        text += item + \";\";\n    }\n    text\n}\n\n";
    let body = "    let fixed = str\"static\";\n    println(fixed);\n    let names: Vec<string> = [\"b\", \"a\"];\n    println(join(names));\n    let mut seen: Map<string, i64> = map_new(4usize);\n    seen[\"k\"] = 5;\n    let five = seen[\"k\"];\n    let numbers = [1, 2, 3];\n    for n in numbers {\n        println(string_from_i64(n) + \"/\" + string_from_i64(n * five));\n    }\n    seen[\"k\"]";
    let source = main_with("process.stdout.write", helpers, body);
    let expected = "static\nb;a;\n1/5\n2/10\n3/15\n";
    for native in engines() {
        assert_eq!(
            run(&source, native),
            (Some(0), format!("{expected}5\n"), String::new()),
            "native={native}"
        );
    }
    if !command_available("node") {
        return;
    }
    for outcome in main_calls(&source) {
        assert_eq!(outcome["value"], "5", "{outcome}");
        assert_eq!(outcome["stdout"], expected, "{outcome}");
    }
    main_package(&source, |web| {
        assert_eq!(node(web, DEFAULT_PAGE, &[]), format!("{expected}5"));
    });
}

/// The checks of a record's `requires` clauses are functions the compiler adds.
/// A program that prints reaches them too.
#[test]
fn a_printing_program_checks_record_invariants_on_every_engine() {
    let records = "@id(\"p.span\")\nrecord Span {\n    @id(\"p.span.low\")\n    low: i64,\n    @id(\"p.span.high\")\n    high: i64,\n}\n    requires low <= high\n\n";
    let source = |end: i64| {
        main_with(
            "process.stdout.write",
            records,
            &format!("    println(\"first\");\n    let mut span = Span {{ low: 1, high: 4 }};\n    span.low = {end};\n    let next = span with {{ high: 9 }};\n    println(string_from_i64(next.high - next.low));\n    span.low"),
        )
    };
    let short = semaprax::parse(&source(3), Path::new("printing.spx")).unwrap();
    let canonical = semaprax::format::canonical(&short);
    let again = semaprax::parse(&canonical, Path::new("printing.spx")).unwrap();
    let graph = |program| semaprax::graph::to_json(program).unwrap();
    assert_eq!(graph(&short), graph(&again));
    let broken = source(5);
    for native in engines() {
        assert_eq!(
            run(&canonical, native),
            (Some(0), "first\n6\n3\n".to_owned(), String::new()),
            "native={native}"
        );
        let (code, stdout, stderr) = run(&broken, native);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "native={native}");
        assert!(stderr.contains("requires low <= high"), "{stderr}");
    }
    if command_available("node") {
        for outcome in main_calls(&canonical) {
            assert_eq!(outcome["value"], "3", "{outcome}");
            assert_eq!(outcome["stdout"], "first\n6\n", "{outcome}");
        }
        for outcome in main_calls(&broken) {
            assert_eq!(outcome["failure"], "semaprax.contract.v1 1", "{outcome}");
            assert_eq!(outcome["stdout"], Value::Null, "{outcome}");
        }
    }
}

/// A program that prints nothing keeps the loader without output.
#[test]
fn a_silent_program_gets_no_output_entry() {
    main_package(&printing("    7"), |web| {
        let loader = std::fs::read_to_string(web.join("semaprax.js")).unwrap();
        assert!(!loader.contains("rogramOutput"));
        let page = std::fs::read_to_string(web.join("index.html")).unwrap();
        assert!(!page.contains("output()"));
    });
}

/// Packages that cannot publish the output refuse the program and name the
/// ones that can; effects outside the profile stay refused by name.
#[test]
fn refused_packages_name_the_profile_that_prints() {
    let source = printing("    println(\"hi\");\n    0");
    let program = semaprax::parse(&source, Path::new("printing.spx")).unwrap();
    let fixture = Fixture::new(&source);
    let output = fixture.root.join("refused");
    let exports = ["main".to_owned()];
    let arguments = main_with(
        "process.args.read, process.stdout.write",
        "",
        "    let count = args_len();\n    println(\"hi\");\n    0",
    );
    let arguments = semaprax::parse(&arguments, Path::new("printing.spx")).unwrap();
    for error in [
        wasm::build_web(&arguments, &output).unwrap_err(),
        wasm::build_web_with_scalar_exports(&program, &output, &exports).unwrap_err(),
    ] {
        assert_eq!(error.code, "SPX-W116");
        let help = error.help.unwrap();
        assert!(
            help.contains("--profile text-toolkit-v1 --export"),
            "{help}"
        );
    }
    assert!(!output.exists());
    fixture.cleanup();

    // Each stays refused before any module exists.
    for (permits, body, help) in [
        (
            "process.args.read, process.stdout.write",
            "    let count = args_len();\n    println(\"hi\");\n    0",
            Some("`process.args.read`"),
        ),
        (
            "process.stdout.write",
            "    let fixed = str\"static\";\n    println(fixed);\n    0",
            None,
        ),
        (
            "process.stdout.write",
            "    let names: Vec<string> = vec_of<string>(\"a\", \"b\");\n    println(vec_str_at(names, 1usize));\n    0",
            None,
        ),
    ] {
        let source = main_with(permits, "", body);
        let program = semaprax::parse(&source, Path::new("printing.spx")).unwrap();
        let error = wasm::internal_strings::emit_text_toolkit_module(
            &program,
            &exports,
            Default::default(),
        )
        .unwrap_err();
        assert_eq!(error.code, "SPX-W111", "{error:?}");
        if let Some(part) = help {
            assert!(error.help.unwrap().contains(part), "{source}");
        }
    }
}

/// Methods that print, take text and return text, called from a loop.
#[test]
fn methods_in_loops_print_on_every_engine() {
    let classes = r#"@id("p.pen")
class Pen {
    @id("p.pen.width")
    width: i64,

    @id("p.pen.wrap")
    fn wrap(self: Pen, text: string) -> string
    {
        "<" + text + ">"
    }

    @id("p.pen.fits")
    fn fits(self: Pen, text: borrow str) -> bool
    {
        string_len(string_from_str(text)) < self.width
    }

    @id("p.pen.put")
    fn put(self: Pen, text: borrow str) -> i64
        uses { process.stdout.write }
    {
        println(text);
        self.width
    }
}

@id("p.brush")
class Brush : Pen {
    @id("p.brush.coats")
    coats: i64,

    @id("p.brush.paint")
    fn paint(self: Brush, text: borrow str) -> i64
        uses { process.stdout.write }
    {
        let mut sum = 0;
        for i in 0..self.coats {
            sum += super.put(text);
        }
        sum
    }
}

"#;
    let source = |body: &str| main_with("process.stdout.write", classes, body);
    prints(
        &source("    let pen = Pen { width: 6 };\n    let mut text = \"a\";\n    let mut sum = 0;\n    while pen.fits(string_as_str(text)) {\n        sum += pen.put(string_as_str(text));\n        text = pen.wrap(text);\n    }\n    println(text);\n    sum"),
        18,
        "a\n<a>\n<<a>>\n<<<a>>>\n",
    );
    // The budget is the one of the call.
    let line = "x".repeat(1023);
    let lines = |count: usize| {
        source(&format!("    let pen = Pen {{ width: 0 }};\n    let line = \"{line}\";\n    let mut sum = 0;\n    for i in 0..{count} {{\n        sum += pen.put(string_as_str(line));\n    }}\n    sum"))
    };
    prints(&lines(64), 0, &format!("{line}\n").repeat(64));
    fails(&lines(65), [OVER_BUDGET; 2], "semaprax.command-output.v1 1");
    // Inherited methods and `super`: the interpreter refuses every upcast.
    let inherited = source("    let brush = Brush { width: 2, coats: 2 };\n    let text = \"b\";\n    let mut sum = 0;\n    for i in 0..2 {\n        sum += brush.put(string_as_str(text)) + brush.paint(string_as_str(text));\n    }\n    sum");
    let written = "b\n".repeat(6);
    if command_available("clang") {
        assert_eq!(
            run(&inherited, true),
            (Some(0), format!("{written}12\n"), String::new())
        );
    }
    if command_available("node") {
        for outcome in calls(&inherited, &["main"], &["main"; 2]) {
            assert_eq!(outcome["value"], "12", "{outcome}");
            assert_eq!(outcome["stdout"], written);
        }
    }
}
