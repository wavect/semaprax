//! A plain `match` or `if let` over an owned `Option` or `Result` (#3015): the
//! parser spells it as `match own` where the file declares the scrutinee, and
//! one located `SPX-O111` writes the accepted form everywhere else.

use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::{format, parse, verify};
use std::path::Path;

const DECLARATIONS: &str = r#"module test.owned_match;

@id("t.load") fn load(n: i64) -> Result<i64, string> { if n > 0 { Ok(n) } else { Err("bad" + string_from_i64(n)) } }
@id("t.name") fn name(n: i64) -> Option<string> { if n > 0 { Some("ann" + string_from_i64(n)) } else { None } }
"#;

/// The authored function and the form that canonical text prints.
const FORMS: [(&str, &str); 7] = [
    (
        "fn temporary(n: i64) -> i64 { match load(n) { Ok(v) => v, Err(e) => string_len(e), } }",
        "match own load(n) { Result::Ok { value: v } => v, Result::Err { error: e } => string_len(e), }",
    ),
    (
        "fn binding(n: i64) -> i64 { let r = load(n); match r { Ok(v) => v, Err(e) => string_len(e), } }",
        "match own r { Result::Ok { value: v } => v, Result::Err { error: e } => string_len(e), }",
    ),
    (
        "fn parameter(r: own Result<i64, string>) -> i64 { match r { Ok(v) => v, _ => 9, } }",
        "match own r { Result::Ok { value: v } => v, Result::Err { error: _if1 } => 9, }",
    ),
    (
        "fn value(n: i64) -> i64 { if let Ok(v) = load(n) { v } else { 8 } }",
        "match own load(n) { Result::Ok { value: v } => { v }, Result::Err { error: _if1 } => { 8 }, }",
    ),
    (
        "fn failure(n: i64) -> i64 { if let Err(e) = load(n) { string_len(e) } else { 6 } }",
        "match own load(n) { Result::Err { error: e } => { string_len(e) }, Result::Ok { value: _if1 } => { 6 }, }",
    ),
    (
        "fn some(n: i64) -> i64 { if let Some(v) = name(n) { string_len(v) } else { 7 } }",
        "match own name(n) { Option::Some { value: v } => { string_len(v) }, Option::None {} => { 7 }, }",
    ),
    (
        "fn text(n: i64) -> string { match name(n) { Some(v) => v, None => \"none\", } }",
        "match own name(n) { Option::Some { value: v } => v, Option::None {} => \"none\", }",
    ),
];

const PROBES: &str = r#"
@id("t.statement") fn statement(n: i64) -> i64 { let mut total = 1; if let Ok(v) = load(n) { total = total + v; } total }
@id("t.temporary_ok") fn temporary_ok() -> i64 { temporary(4) }
@id("t.temporary_err") fn temporary_err() -> i64 { temporary(0) }
@id("t.binding_ok") fn binding_ok() -> i64 { binding(4) }
@id("t.binding_err") fn binding_err() -> i64 { binding(0) }
@id("t.parameter_ok") fn parameter_ok() -> i64 { parameter(load(5)) }
@id("t.parameter_err") fn parameter_err() -> i64 { parameter(load(0)) }
@id("t.value_ok") fn value_ok() -> i64 { value(4) }
@id("t.value_err") fn value_err() -> i64 { value(0) }
@id("t.failure_ok") fn failure_ok() -> i64 { failure(4) }
@id("t.failure_err") fn failure_err() -> i64 { failure(0) }
@id("t.some_some") fn some_some() -> i64 { some(12) }
@id("t.some_none") fn some_none() -> i64 { some(0) }
@id("t.text_some") fn text_some() -> i64 { string_len(text(12)) }
@id("t.text_none") fn text_none() -> i64 { string_len(text(0)) }
@id("t.statement_ok") fn statement_ok() -> i64 { statement(4) }
@id("t.statement_err") fn statement_err() -> i64 { statement(0) }
"#;

const CASES: [(&str, i64); 16] = [
    ("temporary_ok", 4),
    ("temporary_err", 4),
    ("binding_ok", 4),
    ("binding_err", 4),
    ("parameter_ok", 5),
    ("parameter_err", 9),
    ("value_ok", 4),
    ("value_err", 8),
    ("failure_ok", 6),
    ("failure_err", 4),
    ("some_some", 5),
    ("some_none", 7),
    ("text_some", 5),
    ("text_none", 4),
    ("statement_ok", 5),
    ("statement_err", 1),
];

fn declared(function: &str) -> String {
    let name = function[3..].split('(').next().unwrap();
    format!("@id(\"t.{name}\") {function}\n")
}

fn source(main: &str) -> String {
    let forms: String = FORMS.iter().map(|(form, _)| declared(form)).collect();
    format!("{DECLARATIONS}{forms}{PROBES}@id(\"app.main\") fn main() -> i64 {{ {main} }}\n")
}

#[test]
fn an_owned_match_prints_and_means_match_own() {
    for (form, expected) in FORMS {
        let text = format!(
            "{DECLARATIONS}{}@id(\"app.main\") fn main() -> i64 {{ 0 }}\n",
            declared(form)
        );
        let program = parse(&text, Path::new("owned-match.spx")).unwrap();
        let canonical = format::canonical(&program);
        assert!(canonical.contains(expected), "{form}\n{canonical}");
        let again = parse(&canonical, Path::new("owned-match.spx")).unwrap();
        assert_eq!(format::canonical(&again), canonical);
    }
}

#[test]
fn an_owned_match_agrees_on_the_interpreter_and_native_code() {
    let sum = CASES
        .iter()
        .enumerate()
        .map(|(index, (name, _))| format!("{name}() * {}", index + 1))
        .collect::<Vec<_>>()
        .join(" + ");
    let expected: i64 = CASES
        .iter()
        .enumerate()
        .map(|(index, (_, value))| value * (index as i64 + 1))
        .sum();
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(&source(&sum), "owned-match", native);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            expected.to_string()
        );
    }
}

/// Every arm at both optimization levels: what a case allocates is freed, also
/// where the arm never names the payload.
#[test]
fn both_arms_of_an_owned_match_settle_every_allocation() {
    if !command_available("clang") {
        return;
    }
    let source = source("0");
    let program = parse(&source, Path::new("owned-match.spx")).unwrap();
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    let mut probe = format!(
        "{}\n{}\n{generated}\n#undef malloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[64]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,64,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    for (name, expected) in CASES {
        let symbol = crate::native_names::declaration(&format!("t.{name}"));
        // The success of `load` and the literal of `text` hold no built text.
        let built = matches!(
            name,
            "temporary_err"
                | "binding_err"
                | "parameter_err"
                | "value_err"
                | "failure_err"
                | "some_some"
                | "text_some"
                | "statement_err"
        );
        let allocates = if built {
            "REQUIRE(fixture_allocations>before);"
        } else {
            ""
        };
        probe.push_str(&format!(
            "for(int i=0;i<3;i++) {{ size_t before=fixture_allocations; int64_t value=INT64_MIN; spx_status_token token={symbol}(&context,&value); REQUIRE(token==0 && value==INT64_C({expected})); REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees); (void)before; {allocates} }}\n"
        ));
    }
    probe.push_str("(void)fixture_malloc; (void)fixture_free; return 0; }\n");
    let mut fixture = Fixture::new(&source);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }
    fixture.cleanup();
}

/// The text runtime is there for an outcome that could hold a text, also in a
/// program that never makes one (#3021).
#[test]
fn an_outcome_with_a_text_that_no_program_makes_builds() {
    if !command_available("clang") {
        return;
    }
    for source in [
        "fn main() -> i64 { let r: Result<char, string> = Ok('a'); match r { Ok(c) => i64_from_char(c), Err(e) => 0, } }",
        "fn f(n: i64) -> Option<string> { None }\n@id(\"app.main\") fn main() -> i64 { match f(1) { Some(c) => 1, None => 97, } }",
    ] {
        let id = if source.starts_with("fn main") { "app.main" } else { "app.f" };
        let source = format!("module app.outcomes;\n@id(\"{id}\") {source}\n");
        let output = crate::probes::run_cli(&source, "outcomes", true);
        assert!(
            output.status.success(),
            "{source}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "97");
    }
}

/// A value the parser cannot decide keeps one error with the whole rewrite.
#[test]
fn a_plain_match_that_stays_plain_has_one_error_with_its_rewrite() {
    for (function, rewrite) in [
        (
            "fn f(r: borrow Result<i64, string>) -> i64 { match r { Ok(v) => v, Err(e) => string_len(\"x\"), } }",
            "match borrow r { Ok(v) => ..., Err(e) => ..., }",
        ),
        (
            "fn f(r: borrow Result<i64, string>) -> i64 { if let Ok(v) = r { v } else { 0 } }",
            "match borrow r { Ok(v) => ..., Err(_error) => ..., }",
        ),
        (
            "fn f(n: i64) -> i64 { let kept = if n > 1 { load(n) } else { load(0) }; match kept { Ok(v) => v, _ => 0, } }",
            "match own kept { Ok(v) => ..., Err(_error) => ..., }",
        ),
    ] {
        let text = format!(
            "{DECLARATIONS}@id(\"t.f\") {function}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
        );
        let found = verify::verify(&parse(&text, Path::new("owned-match.spx")).unwrap());
        let errors: Vec<_> = found.iter().filter(|d| d.severity.is_error()).collect();
        let [error] = errors[..] else {
            panic!("{function}: {found:?}");
        };
        assert_eq!(error.code, "SPX-O111", "{function}");
        let help = error.help.as_deref().unwrap();
        assert!(help.contains(&format!("write `{rewrite}`")), "{help}");
    }
    let advice = semaprax::installed_diagnostics::installed_diagnostic_advice("SPX-O111").unwrap();
    assert!(advice.contains("match own"), "{advice}");
}

/// The match consumes its value, so a later read is refused as after `own`.
#[test]
fn a_value_is_gone_after_an_owned_match() {
    let text = format!(
        "{DECLARATIONS}@id(\"t.f\") fn f(n: i64) -> i64 {{ let r = load(n); let a = match r {{ Ok(v) => v, _ => 0, }}; a + match r {{ Ok(v) => v, _ => 0, }} }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    );
    let found = verify::verify(&parse(&text, Path::new("owned-match.spx")).unwrap());
    assert!(found.iter().any(|d| d.code == "SPX-O101"), "{found:?}");
}
