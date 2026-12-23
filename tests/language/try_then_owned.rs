//! `let first = parse(n)?; let text = "a";`: an early exit of a Copy `?` that
//! leaves before any owned value exists (#2992). `check` ended in the internal
//! `SPX-H006`. An owned value that is live at the `?` keeps `SPX-T218`.

use super::owned_prelude_strings::settled_web_main;
use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::cleanup_plan::{CleanupTransition, ExitContinuation, StagedCopyResultSource};
use semaprax::{hir, parse, verify};
use std::path::Path;

const SOURCE: &str = r#"module test.try_owned;

@id("t.parse")
fn parse(n: i64) -> Result<i64, i64>
{
    if n > 0 { Result<i64, i64>::Ok { value: n } } else { Result<i64, i64>::Err { error: 7 } }
}

@id("t.find")
fn find(n: i64) -> Option<i64>
{
    if n > 0 { Option<i64>::Some { value: n } } else { Option<i64>::None {} }
}

@id("t.after")
fn after(n: i64) -> Result<i64, i64>
    ensures n < 50
{
    let first = parse(n)?;
    let text = "abc";
    Result<i64, i64>::Ok { value: first + string_len(text) }
}

@id("t.twice")
fn twice(n: i64) -> Result<i64, i64>
{
    let first = parse(n)?;
    let second = parse(n - 1)?;
    let text = "ab" + string_from_i64(first);
    if string_len(text) > 3 {
        return Result<i64, i64>::Ok { value: 0 - second };
    }
    Result<i64, i64>::Ok { value: second * 10 + string_len(text) }
}

@id("t.option")
fn option(n: i64) -> Option<i64>
{
    let first = find(n)?;
    let text = string_from_i64(first);
    Option<i64>::Some { value: string_len(text) }
}

@id("t.returns")
fn returns(n: i64) -> Result<i64, i64>
{
    let first = parse(n)?;
    let text = string_from_i64(first);
    return Result<i64, i64>::Ok { value: string_len(text) };
}

@id("t.show")
fn show(outcome: Result<i64, i64>) -> i64
{
    match outcome {
        Result::Ok { value } => value,
        Result::Err { error } => 0 - error,
    }
}

@id("t.show_option")
fn show_option(outcome: Option<i64>) -> i64
{
    match outcome {
        Option::Some { value } => value,
        Option::None {} => 0 - 1,
    }
}

@id("t.after_ok") fn after_ok() -> i64 { show(after(4)) }
@id("t.after_err") fn after_err() -> i64 { show(after(0)) }
@id("t.after_false") fn after_false() -> i64 { show(after(50)) }
@id("t.twice_ok") fn twice_ok() -> i64 { show(twice(4)) }
@id("t.twice_return") fn twice_return() -> i64 { show(twice(12)) }
@id("t.twice_first") fn twice_first() -> i64 { show(twice(0)) }
@id("t.twice_second") fn twice_second() -> i64 { show(twice(1)) }
@id("t.option_ok") fn option_ok() -> i64 { show_option(option(123)) }
@id("t.option_none") fn option_none() -> i64 { show_option(option(0)) }
@id("t.returns_ok") fn returns_ok() -> i64 { show(returns(12)) }
@id("t.returns_err") fn returns_err() -> i64 { show(returns(0)) }
"#;

/// The function without parameters, its outcome, and whether it allocates.
/// An early exit runs before the first text exists.
const CASES: [(&str, &str, &str, bool); 11] = [
    ("t.after_ok", "after_ok", "7", true),
    ("t.after_err", "after_err", "-7", false),
    (
        "t.after_false",
        "after_false",
        "semaprax.contract.v1 2",
        true,
    ),
    ("t.twice_ok", "twice_ok", "33", true),
    ("t.twice_return", "twice_return", "-11", true),
    ("t.twice_first", "twice_first", "-7", false),
    ("t.twice_second", "twice_second", "-7", false),
    ("t.option_ok", "option_ok", "3", true),
    ("t.option_none", "option_none", "-1", false),
    ("t.returns_ok", "returns_ok", "2", true),
    ("t.returns_err", "returns_err", "-7", false),
];

#[test]
fn an_early_exit_before_owned_text_agrees_on_every_engine() {
    for (_, function, expected, _) in CASES {
        let main = format!("{SOURCE}@id(\"app.main\") fn main() -> i64 {{ {function}() }}\n");
        let value = expected.parse::<i64>().is_ok();
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(&main, "try-owned-text", native);
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.success(), value, "{function}: {errors}");
            if value {
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
            } else {
                assert!(errors.contains("contract: ensures "), "{errors}");
            }
        }
        if command_available("node") {
            let program = parse(&main, Path::new("try-owned.spx")).unwrap();
            let found = settled_web_main(&program);
            let wanted = match value {
                true => format!("ok|{expected}"),
                false => expected.replace(' ', "|"),
            };
            assert_eq!(found, wanted, "{function}");
        }
    }
}

/// Three calls each at both optimization levels: every text that is allocated
/// is freed, and the failing paths allocate none.
#[test]
fn an_early_exit_before_owned_text_settles_every_allocation() {
    if !command_available("clang") {
        return;
    }
    let source = format!("{SOURCE}@id(\"app.main\") fn main() -> i64 {{ 0 }}\n");
    let program = parse(&source, Path::new("try-owned.spx")).unwrap();
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    let mut probe = format!(
        "{}\n{}\n{generated}\n#undef malloc\n#undef free\nint main(void) {{\nREQUIRE(fixture_binary_stdout());\nstruct spx_status_entry entries[64]; struct spx_context context={{0}}; REQUIRE(spx_context_init(&context,19,entries,64,NULL,NULL,NULL));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    for (id, _, expected, allocates) in CASES {
        let symbol = crate::native_names::declaration(id);
        let outcome = match expected.parse::<i64>() {
            Ok(value) => format!("REQUIRE(token==0 && value==INT64_C({value}));"),
            Err(_) => "REQUIRE(token!=0 && value==INT64_MIN);".to_owned(),
        };
        probe.push_str(&format!(
            "for(int i=0;i<3;i++) {{ size_t before=fixture_allocations; int64_t value=INT64_MIN; spx_status_token token={symbol}(&context,&value); {outcome} REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees); REQUIRE((fixture_allocations>before)=={}); }}\n",
            u8::from(allocates)
        ));
    }
    probe.push_str("(void)fixture_malloc; (void)fixture_free; return 0; }\n");
    let mut fixture = Fixture::new(&source);
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }
    fixture.cleanup();
}

/// A vector and a record follow the same rule.
#[test]
fn an_early_exit_before_a_vector_or_a_record_runs() {
    let source = r#"module test.try_owned;
@id("t.named") record Named { @id("t.named.name") name: string, @id("t.named.k") k: i64 }
@id("t.parse") fn parse(n: i64) -> Result<i64, i64> { if n > 0 { Result::Ok { value: n } } else { Result::Err { error: 7 } } }
@id("t.vector") fn vector(n: i64) -> Result<i64, i64> {
    let first = parse(n)?;
    let mut v = vec_with_capacity<i64>(2usize);
    v.push(first);
    Result::Ok { value: v[0] + i64_from_usize(v.len()) }
}
@id("t.record") fn record(n: i64) -> Result<i64, i64> {
    let first = parse(n)?;
    let named = Named { name: "abc", k: first };
    Result::Ok { value: named.k + string_len(named.name) }
}
@id("t.show") fn show(outcome: Result<i64, i64>) -> i64 { match outcome { Result::Ok { value } => value, Result::Err { error } => error, } }
@id("t.main") fn main() -> i64 { show(vector(4)) * 1000 + show(vector(0)) * 100 + show(record(1)) * 10 + show(record(0)) }
"#;
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(source, "try-then-owned", native);
        let shown = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{shown}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "5747");
    }
}

/// The plan stages the early result where nothing is live, and the independent
/// replay refuses a plan that says otherwise.
#[test]
fn the_replay_checks_that_the_early_exit_releases_nothing() {
    let source = format!("{SOURCE}@id(\"app.main\") fn main() -> i64 {{ 0 }}\n");
    let resolved = hir::resolve(&parse(&source, Path::new("try-owned.spx")).unwrap()).unwrap();
    hir::validate(&resolved).unwrap();
    let index = resolved
        .functions
        .iter()
        .position(|function| function.id.as_str() == "t.after")
        .unwrap();
    let plan = &resolved.functions[index].cleanup_plan;
    assert!(!plan.slots.is_empty());
    let residual = plan
        .blocks
        .iter()
        .position(|block| {
            block.transitions.iter().any(|transition| {
                matches!(
                    transition,
                    CleanupTransition::StageCopyResult {
                        source: StagedCopyResultSource::TryResidual { .. }
                    }
                )
            })
        })
        .unwrap();
    let continues = |exit: &&semaprax::cleanup_plan::ExitTarget| {
        matches!(exit.continuation, ExitContinuation::Continue(_))
    };
    let releases = plan
        .exits
        .iter()
        .filter(continues)
        .find(|exit| !exit.finalize_in_order.is_empty())
        .expect("the normal path releases its text")
        .finalize_in_order
        .clone();

    // An early exit that releases the later text would free what never lived.
    let mut hostile = resolved.clone();
    let plan = &mut hostile.functions[index].cleanup_plan;
    let semaprax::cleanup_plan::CleanupTerminator::Exit(exit) = plan.blocks[residual].terminator
    else {
        panic!("the early exit leaves the block of the body");
    };
    assert!(plan.exits[exit.0 as usize].finalize_in_order.is_empty());
    plan.exits[exit.0 as usize].finalize_in_order = releases;
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");

    // So would a result that is never staged.
    let mut hostile = resolved.clone();
    let plan = &mut hostile.functions[index].cleanup_plan;
    plan.blocks[residual].transitions.clear();
    assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
}

#[test]
fn an_owned_value_that_is_live_at_the_early_exit_is_refused_where_it_stands() {
    let prelude = r#"module test.try_owned;
@id("t.named") record Named { @id("t.named.name") name: string, @id("t.named.k") k: i64 }
@id("t.parse") fn parse(n: i64) -> Result<i64, i64> { if n > 0 { Result::Ok { value: n } } else { Result::Err { error: 7 } } }
@id("t.main") fn main() -> i64 { 0 }
"#;
    for (function, at) in [
        ("fn f(n: i64) -> Result<i64, i64> { let text = \"a\"; let first = parse(n)?; Result::Ok { value: first } }", "parse(n)?"),
        ("fn f(n: i64) -> Result<i64, i64> { let first = parse(n)?; let text = \"a\"; let second = parse(first)?; Result::Ok { value: second } }", "parse(first)?"),
        ("fn f(s: string, n: i64) -> Result<i64, i64> { let first = parse(n)?; Result::Ok { value: first } }", "parse(n)?"),
        ("fn f(n: i64) -> Result<i64, i64> { let named = Named { name: \"a\", k: 1 }; let first = parse(n)?; Result::Ok { value: first + named.k } }", "parse(n)?"),
    ] {
        let source = format!("{prelude}@id(\"t.f\") {function}\n");
        let found = verify::verify(&parse(&source, Path::new("try-owned.spx")).unwrap());
        let errors: Vec<_> = found.iter().filter(|item| item.severity.is_error()).collect();
        let [refusal] = errors[..] else {
            panic!("{function}: {found:?}");
        };
        assert_eq!(refusal.code, "SPX-T218", "{function}");
        assert_eq!(refusal.span.unwrap().start, source.find(at).unwrap(), "{function}");
    }
}

/// The checker sees no binding here: only the cleanup plan knows that the text
/// of an unfinished expression, or a resource that is gone, meets the `?`.
#[test]
fn an_early_exit_that_only_the_plan_refuses_is_located_too() {
    let text = r#"module test.try_owned;
@id("t.parse") fn parse(n: i64) -> Result<i64, i64> { if n > 0 { Result::Ok { value: n } } else { Result::Err { error: 7 } } }
@id("t.f") fn f(n: i64) -> Result<i64, i64> { let sum = string_len("ab" + string_from_i64(1)) + parse(n)?; Result::Ok { value: sum } }
@id("t.main") fn main() -> i64 { 0 }
"#;
    let resource = r#"module test.try_owned;
@id("t.token") resource Token { @id("t.token.drop") drop import "host.dispose"; }
@id("t.host") interface Host permits {} {
    @id("host.dispose") import fn dispose(token: own Token) -> unit effects {} failure infallible consumes token always;
}
@id("t.take") fn take(token: own Token) -> i64 { 1 }
@id("t.f") fn f(token: own Token, v: Option<i64>) -> Option<i64> { let k = take(token); let x = v?; Option::Some { value: x + k } }
@id("t.main") fn main() -> i64 { 0 }
"#;
    for (source, at, reason) in [
        (text, "parse(n)?", "live owned value"),
        (resource, "v?", "holds a resource"),
    ] {
        let program = parse(source, Path::new("try-owned.spx")).unwrap();
        let refusal = &hir::resolve(&program).unwrap_err()[0];
        assert_eq!(refusal.code, "SPX-T218");
        assert!(refusal.message.contains(reason), "{refusal:?}");
        assert_eq!(refusal.path.as_deref(), Some("try-owned.spx"));
        assert_eq!(refusal.span.unwrap().start, source.find(at).unwrap());
    }
}
