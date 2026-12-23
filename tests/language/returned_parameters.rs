//! `ensures` runs after the body has handed over its result, so an owned
//! parameter that the body returns is gone. It is refused where the program is
//! checked (#2989); before, only `run` or the native program found out.

use super::text_contracts::assert_outcomes;
use semaprax::{hir, parse, verify};
use std::process::Command;

const TYPES: &str = r#"module test.returned;
@id("r.Named") record Named { @id("r.Named.name") name: string, @id("r.Named.k") k: i64 }
@id("r.Items") record Items { @id("r.Items.all") all: Vec<i64>, @id("r.Items.k") k: i64 }
@id("r.pass") fn pass(v: own Vec<i64>) -> Vec<i64> { v }
"#;

const MAIN: &str = "@id(\"r.main\") fn main() -> i64 { 0 }\n";

fn program(function: &str) -> String {
    format!("{TYPES}@id(\"r.f\") {function}\n{MAIN}")
}

#[test]
fn a_postcondition_cannot_read_what_the_body_returns() {
    for (function, code, read) in [
        ("fn f(v: own Vec<i64>) -> Vec<i64> ensures result.len() == v.len() { v }", "SPX-O101", "`v`"),
        ("fn f(v: own Vec<i64>) -> Vec<i64> ensures result.len() == v.len() { return v; }", "SPX-O101", "`v`"),
        ("fn f(v: own Vec<i64>) -> Vec<i64> ensures result.len() == v.len() { if v.len() > 5usize { v } else { v } }", "SPX-O101", "`v`"),
        ("fn f(v: own Vec<i64>, w: own Vec<i64>, c: bool) -> Vec<i64> ensures v.len() == 1usize { if c { v } else { w } }", "SPX-O107", "`v`"),
        ("fn f(v: own Vec<i64>, w: own Vec<i64>) -> Vec<i64> ensures w.len() == 1usize { let mut i = 0usize; while i < v.len() { if v[i] == 4 { return w; } i += 1usize; } v }", "SPX-O107", "`w`"),
        ("fn f(m: own Map<string, i64>) -> Map<string, i64> ensures map_len(result) == map_len(m) { m }", "SPX-O101", "`m`"),
        ("fn f(p: own Named) -> Named ensures result.k == p.k { p }", "SPX-O101", "`p`"),
        ("fn f(p: own Items) -> Items ensures vec_len<i64>(p.all) == 1usize { p }", "SPX-O101", "`p`"),
        ("fn f(p: own Items) -> Vec<i64> ensures vec_len<i64>(result) == vec_len<i64>(p.all) { p.all }", "SPX-O109", "`p.all`"),
        ("fn f(p: own Items, v: own Vec<i64>, c: bool) -> Vec<i64> ensures vec_len<i64>(p.all) == 1usize { if c { p.all } else { v } }", "SPX-O110", "`p.all`"),
    ] {
        let source = program(function);
        let program = parse(&source, "returned.spx").unwrap();
        let found = verify::verify(&program);
        let [refusal] = found
            .iter()
            .filter(|item| item.severity.is_error())
            .collect::<Vec<_>>()[..]
        else {
            panic!("{function}: {found:?}");
        };
        assert_eq!(refusal.code, code, "{function}");
        assert!(refusal.message.contains(read), "{refusal:?}");
        let span = refusal.span.expect("located");
        let ensures = source.find("ensures").unwrap();
        assert!(span.start > ensures && source[span.start..].starts_with(&read[1..2]), "{refusal:?}");
        let help = refusal.help.as_deref().unwrap();
        assert!(help.contains("`requires vec_len<i64>(items) == size`"), "{help}");
        // A value returned on one path only is refused for that reason.
        let reason = if matches!(code, "SPX-O107" | "SPX-O110") {
            "one path of the body returns this value before `ensures` runs"
        } else {
            "the body returns this value before `ensures` runs"
        };
        assert!(help.starts_with(reason), "{function}: {help}");
        assert_eq!(hir::resolve(&program).unwrap_err()[0].code, code);
    }
}

/// The value passed on by a call was refused before, and keeps its advice.
#[test]
fn a_parameter_that_is_passed_on_keeps_its_refusal() {
    let source = program("fn f(v: own Vec<i64>) -> Vec<i64> ensures v.len() == 1usize { pass(v) }");
    let found = verify::verify(&parse(&source, "returned.spx").unwrap());
    assert!(
        found.iter().any(|item| item.code == "SPX-O101"
            && item
                .help
                .as_deref()
                .unwrap()
                .starts_with("borrow the resource")),
        "{found:?}"
    );
}

const READABLE: &str = r#"
@id("r.same") fn same(v: own Vec<i64>, size: usize) -> Vec<i64>
    requires vec_len<i64>(v) == size
    ensures vec_len<i64>(result) == size
{ v }
@id("r.sizes") fn sizes() -> i64 {
    let mut v = vec_with_capacity<i64>(2usize);
    v.push(4);
    let r = same(v, 1usize);
    i64_from_usize(r.len())
}
"#;

const TEXT: &str = r#"module test.returned;
@id("r.text") fn text(s: string) -> string
    ensures string_len(result) == string_len(s)
    ensures string_contains(s, "b")
{ s }
@id("r.early") fn early(s: string, stop: bool) -> string
    ensures string_len(result) == string_len(s)
{
    if stop { return s; }
    s
}
@id("r.texts") fn texts() -> i64 {
    string_len(text("abc")) + string_len(early("abcd", true)) * 10 + string_len(early("ab", false)) * 100
}
@id("r.wrong") fn wrong() -> i64 { string_len(text("xyz")) }
"#;

/// Returned text is a copy on every engine, and no copy is kept.
#[test]
fn a_postcondition_may_read_returned_text_on_every_engine() {
    assert_outcomes(
        TEXT,
        &[
            ("r.texts", "texts", "243"),
            ("r.wrong", "wrong", "semaprax.contract.v1 2"),
        ],
    );
}

#[test]
fn the_rewrite_and_unrelated_fields_run() {
    let fields = "@id(\"r.key\") fn key(p: own Named) -> i64 ensures result == p.k { p.k }\n@id(\"r.all\") fn all(p: own Items) -> Vec<i64> ensures p.k == 3 { p.all }\n@id(\"r.fields\") fn fields() -> i64 { let mut v = vec_with_capacity<i64>(2usize); v.push(4); let a = all(Items { all: v, k: 3 }); key(Named { name: \"n\", k: 5 }) * 10 + i64_from_usize(vec_len<i64>(a)) }\n";
    let main = format!(
        "{TYPES}{READABLE}{fields}@id(\"r.main\") fn main() -> i64 {{ sizes() * 100 + fields() }}\n"
    );
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(&main, "returned-parameters", native);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "151");
    }
    // The Wasm host refuses a vector that is used twice or kept.
    let wasm = format!(
        "module test.returned;\n{READABLE}@id(\"r.main\") fn main() -> i64 {{ sizes() }}\n"
    );
    if let Some(result) = crate::probes::checked_scalar_wasm(&wasm, "returned", "returned.spx") {
        assert_eq!(result, "1");
    }
}

/// Every command that reads the file agrees with `check`.
#[test]
fn no_command_accepts_what_check_refuses() {
    let directory = crate::temp_dir::TempDir::new("returned-parameters");
    let source = program("fn f(v: own Vec<i64>) -> Vec<i64> ensures result.len() == v.len() { v }");
    std::fs::write(directory.join("returned.spx"), source).unwrap();
    for arguments in [
        "check returned.spx",
        "run returned.spx",
        "build returned.spx --target native -o out",
        "build returned.spx --target web -o web",
        "graph returned.spx",
        "context returned.spx r.f",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments.split(' '))
            .current_dir(directory.path())
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{arguments}");
        assert!(shown.contains("SPX-O101"), "{arguments}: {shown}");
    }
    directory.close().unwrap();
}
