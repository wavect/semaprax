//! Long flat source ends in acceptance or a diagnostic, and shorthand parses
//! in time proportional to its length.

use crate::backend_tools::command_available;
use std::fmt::Write as _;
use std::path::Path;

use semaprax::{ast::Program, diagnostic::Diagnostic, format, graph, parse, verify};

fn read(source: &str) -> Result<Program, Diagnostic> {
    parse(source, Path::new("flat.spx"))
}

fn body(statements: &str) -> String {
    format!(
        "module test.flat;\n@id(\"opt\")\nfn opt(n: i64) -> Option<i64>\n{{\n    Some(n)\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n"
    )
}

fn joined(count: usize, separator: &str, item: impl Fn(usize) -> String) -> String {
    (0..count).map(item).collect::<Vec<_>>().join(separator)
}

/// A command table of `count` arms, one of them with two texts.
fn table(count: usize) -> String {
    let arms = joined(count, "\n        ", |i| match i {
        3 => "\"k3\" | \"three\" => 3,".to_owned(),
        _ => format!("\"k{i}\" => {i},"),
    });
    format!(
        "module test.flat;\n@id(\"code\")\nfn code(name: string) -> i64\n{{\n    match name {{\n        {arms}\n        _ => -1,\n    }}\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n    code(\"k0\") + code(\"three\") * 10 + code(\"k19\") * 100 + code(\"k20\") * 10000 + code(\"k{}\") * 1000000 + code(\"other\")\n}}\n",
        count - 1
    )
}

#[test]
fn a_long_text_match_is_split_and_round_trips() {
    let program = read(&table(80)).unwrap();
    let errors = verify::verify(&program);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&program);
    let explicit = read(&canonical).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    // The bound itself, once as arms and once as alternatives of one arm.
    let arms = |count| {
        let arms = joined(count, " ", |i| format!("\"k{i}\" => 1,"));
        read(&body(&format!(
            "let s = \"a\"; match s {{ {arms} _ => 0, }}"
        )))
    };
    let texts = |count| {
        let texts = joined(count, " | ", |i| format!("\"k{i}\""));
        read(&body(&format!(
            "let s = \"a\"; match s {{ {texts} => 1, _ => 0, }}"
        )))
    };
    assert!(arms(256).is_ok());
    assert!(texts(256).is_ok());
    assert_eq!(arms(257).unwrap_err().code, "SPX-P207");
    assert_eq!(texts(257).unwrap_err().code, "SPX-P207");
}

#[test]
fn a_long_text_match_runs_on_every_engine() {
    let source = table(40);
    // 0 + 30 + 1900 + 200000 + 39000000 - 1
    let expected = "39201929";
    let run = |native| {
        let output = crate::probes::run_cli(&source, "flat-chains", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    assert_eq!(run(false), expected);
    if command_available("clang") {
        assert_eq!(run(true), expected);
    }
    if command_available("node") {
        let directory = crate::temp_dir::TempDir::new("flat-chains-web");
        let path = directory.join("source.spx");
        std::fs::write(&path, format::canonical(&read(&source).unwrap())).unwrap();
        let web = directory.join("web");
        semaprax::wasm::internal_strings::build_web_from_source(&path, &web, &["main".to_owned()])
            .unwrap();
        let script = "const { readFileSync } = await import('node:fs');\nconst web = await import(`file://${process.argv[1]}/semaprax.js`);\nconst run = await web.instantiate(Uint8Array.from(readFileSync(`${process.argv[1]}/app.wasm`)));\nconsole.log(String(run.call('main').value));";
        let output = std::process::Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(&web)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            expected,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// Every chain here once exhausted the native stack.
#[test]
fn flat_chains_are_refused_before_they_exhaust_the_stack() {
    const COUNT: usize = 20_000;
    let long = |item: &str, separator: &str| joined(COUNT, separator, |_| item.to_owned());
    let guarded = joined(1000, " ", |i| format!("\"k{i}\" if 1 == 1 => 1,"));
    for statements in [
        format!("let s = {}; 0", long("\"a\"", " + ")),
        long("1", " + "),
        long("1", " * 1 - "),
        long("1", " | "),
        long("1", " << 1 & "),
        format!("{}1", "~".repeat(COUNT)),
        format!("{} else {{ 0 }}", long("if 1 == 2 { 1 }", " else ")),
        format!("{} 0", long("if 1 == 2 { }", " else ")),
        format!(
            "let r = {} else {{ 0 }}; r",
            long("if 1 == 2 { 1 }", " else ")
        ),
        format!(
            "let o = opt(1); let r = {} else {{ 0 }}; r",
            long("if let Some(v) = o { v }", " else ")
        ),
        format!("let s = 1; s{}", ".a".repeat(COUNT)),
        format!("let s = 1; s{}", ".a()".repeat(COUNT)),
        format!("let s = 1; s{}", "?".repeat(COUNT)),
        format!("let s = 1; s{}", " as f64 as i64".repeat(COUNT)),
        format!(
            "{}1{}",
            format!("{}(", "-".repeat(100)).repeat(100),
            ")".repeat(100)
        ),
        // Each level is short; only their sum is deep.
        format!(
            "{}1{}",
            "(".repeat(100),
            format!("{})", " + 1".repeat(100)).repeat(100)
        ),
        format!("let s = \"a\"; match s {{ {guarded} _ => 0, }}"),
        // The refusal must also survive a later syntax error.
        format!("{} ]", long("1", " + ")),
    ] {
        let error = read(&body(&statements)).unwrap_err();
        assert_eq!(error.code, "SPX-P207", "{}", &statements[..60]);
    }
}

#[test]
fn many_short_chains_do_not_add_up() {
    let source = joined(300, "\n", |i| {
        format!("let a{i} = 1 + 1 + 1 + 1;\nif a{i} == 2 {{ }} else if a{i} == 3 {{ }} else {{ }}\nlet t{i} = -(-1) as f64;")
    });
    let program = read(&body(&format!("{source}\n0")));
    assert!(program.is_ok(), "{:?}", program.err());
    // The longest admitted sum, in each of many functions.
    let mut source = body("0");
    for i in 0..50 {
        let sum = joined(127, " + ", |_| "1".to_owned());
        write!(
            source,
            "@id(\"f{i}\")\nfn f{i}() -> i64\n{{\n    {sum}\n}}\n"
        )
        .unwrap();
    }
    assert!(read(&source).is_ok());
}

/// The size is the bound: a scan of the whole file per closure or per `+`
/// takes minutes here.
#[test]
fn shorthand_in_many_functions_parses_in_linear_time() {
    let mut source =
        body("0") + "@id(\"ap\")\nfn ap(f: fn(i64) -> i64, n: i64) -> i64\n{\n    f(n)\n}\n";
    for i in 0..20_000 {
        write!(
            source,
            "@id(\"f{i}\")\nfn f{i}(n: i64) -> i64\n{{\n    ap(|x| x * 2, n) + n + n\n}}\n"
        )
        .unwrap();
    }
    assert_eq!(read(&source).unwrap().functions.len(), 20_003);
}

#[test]
fn a_closure_parameter_keeps_its_type_only_inside_the_closure() {
    let source = "module test.flat;\n@id(\"on\")\nfn on(f: fn(string) -> i64, n: string) -> i64\n{\n    f(n)\n}\n@id(\"twice\")\nfn twice(x: i64) -> i64\n{\n    let n = on(|x| string_len(x + \"b\"), \"a\");\n    x + n + x\n}\n@id(\"main\")\nfn main() -> i64\n{\n    twice(1)\n}\n";
    let canonical = format::canonical(&read(source).unwrap());
    assert!(canonical.contains("string_concat(x, \"b\")"), "{canonical}");
    assert!(canonical.contains("x + n + x"), "{canonical}");
}
