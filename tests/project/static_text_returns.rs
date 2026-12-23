//! A match-arm `return` beside `str` literals in an `owned-data-api.v1` Project,
//! when the module or an imported helper is more than a closed scalar one.

use crate::cli_fixture::Fixture;
use crate::owned_data_outcomes::owned_data_project;
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};

const TESTS: &str = r#"module shop.tests;
use function @id("shop.half") from shop.parts as half;

@id("shop.tests.main")
fn main() -> i64
{
    half(0) - half(0)
}
"#;

const HALF: &str = r#"@id("shop.half") fn half(value: i64) -> i64 { value / 2 }"#;

fn fixture(label: &str, own: &str, word: &str, parts: &str) -> Fixture {
    let main = format!(
        r#"module shop.main;
use function @id("shop.half") from shop.parts as half;
{own}
@id("shop.size") fn size(text: borrow str) -> i64 {{ if str_len_bytes(text) == 2 {{ 2 }} else {{ 9 }} }}
@id("shop.word") fn word(count: i64) -> i64 {{ {word} }}
@id("shop.main") fn main() -> i64 {{ word(0) * 100 + word(8) }}
"#
    );
    let parts = format!("module shop.parts;\n{parts}\n");
    owned_data_project(label, [&parts, &main, TESTS], "")
}

/// Label, own declarations, body of `word`, imported module, result, and
/// whether C and Core Wasm run it too.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i64,
    bool,
);

const OWN: [Row; 7] = [
    (
        "own-option",
        r#"@id("shop.find") fn find(n: i64) -> Option<i64> { if n > 3 { Option<i64>::Some { value: n } } else { Option<i64>::None {} } }"#,
        r#"match find(count) { Option::Some { value } => value + half(count), Option::None {} => { return size(str"ab"); }, }"#,
        HALF,
        212,
        true,
    ),
    (
        "own-result",
        r#"@id("shop.find") fn find(n: i64) -> Result<i64, i64> { if n > 3 { Result<i64, i64>::Ok { value: n } } else { Result<i64, i64>::Err { error: n + 5 } } }"#,
        r#"match find(count) { Result::Ok { value } => { return size(str"ab") + value; }, Result::Err { error } => half(error), }"#,
        HALF,
        210,
        true,
    ),
    (
        "own-variant",
        r#"@id("shop.v") variant V { @id("shop.v.a") A, @id("shop.v.b") B { @id("shop.v.b.n") n: i64, }, }"#,
        r#"match V::B { n: count } { V::A => { return size(str"ab"); }, V::B { n } => half(n) + 1, }"#,
        HALF,
        105,
        true,
    ),
    (
        "own-record",
        r#"@id("shop.pt") record Pt { @id("shop.pt.x") x: Option<i64>, }"#,
        r#"let p = Pt { x: Option<i64>::Some { value: count } }; match p.x { Option::Some { value } => { return size(str"ab") + value; }, Option::None {} => half(count), }"#,
        HALF,
        210,
        true,
    ),
    (
        "own-generic",
        r#"@id("shop.keep") fn keep<T>(value: T) -> T { value }"#,
        r#"match count { 0 => { return size(str"ab"); }, _ => keep<i64>(half(count)), }"#,
        HALF,
        204,
        true,
    ),
    (
        "own-class",
        r#"@id("shop.pt") class Pt { @id("shop.pt.x") x: i64, @id("shop.pt.get") fn get(self: Pt) -> i64 { self.x } }"#,
        r#"let p = Pt { x: half(count) }; match count { 0 => { return size(str"ab"); }, _ => p.get(), }"#,
        HALF,
        204,
        true,
    ),
    (
        "own-function-value",
        r#"@id("shop.more") fn more(n: i64) -> i64 { n + 1 }
@id("shop.apply") fn apply(f: fn(i64) -> i64, n: i64) -> i64 { f(n) }"#,
        r#"match count { 0 => { return size(str"ab"); }, _ => apply(more, half(count)), }"#,
        HALF,
        205,
        true,
    ),
];

const ARM: &str = r#"match count { 0 => { return size(str"ab"); }, _ => half(count), }"#;

const IMPORTED: [Row; 7] = [
    (
        "imported-return",
        "",
        ARM,
        r#"@id("shop.half") fn half(n: i64) -> i64 { match n { 0 => { return 1; }, _ => n / 2, } }"#,
        204,
        true,
    ),
    (
        "imported-loop",
        "",
        ARM,
        r#"@id("shop.half") fn half(n: i64) -> i64 { let mut i = 0; while i < n { i = i + 1; if i == 3 { return 7; } else { 0 } } i }"#,
        207,
        true,
    ),
    (
        "imported-literal",
        "",
        ARM,
        r#"@id("shop.wide") fn wide(text: borrow str) -> i64 { str_len_bytes(text) }
@id("shop.half") fn half(n: i64) -> i64 { wide(str"abcd") + n }"#,
        212,
        true,
    ),
    (
        "imported-recursion",
        "",
        ARM,
        r#"@id("shop.half") fn half(n: i64) -> i64 { if n < 1 { 0 } else { 1 + half(n - 2) } }"#,
        204,
        true,
    ),
    (
        "imported-generic",
        "",
        ARM,
        r#"@id("shop.keep") fn keep<T>(n: T) -> T { n }
@id("shop.half") fn half(n: i64) -> i64 { keep<i64>(n) }"#,
        208,
        true,
    ),
    (
        "imported-record",
        "",
        ARM,
        r#"@id("shop.q") record Q { @id("shop.q.n") n: Option<i64>, }
@id("shop.half") fn half(n: i64) -> i64 { let q = Q { n: Option<i64>::Some { value: n } }; match q.n { Option::Some { value } => value, Option::None {} => 0, } }"#,
        208,
        true,
    ),
    (
        "imported-string",
        "",
        ARM,
        r#"@id("shop.half") fn half(n: i64) -> i64 { let s = "abc"; string_len(s) + n }"#,
        211,
        false,
    ),
];

fn runs(row: Row) {
    let (label, own, word, parts, returned, every_engine) = row;
    let fixture = fixture(label, own, word, parts);
    let root = fixture.root.path();
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(
            output.status.success(),
            "{label}: {command}: {}",
            stderr(&output)
        );
        if command == "run" {
            assert_eq!(stdout(&output).trim(), returned.to_string(), "{label}");
        }
    }
    if !every_engine {
        return;
    }
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&c, root, optimization, &returned.to_string());
        }
        let entry = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        run_internal_wasm(&entry, root, returned);
        Ok(())
    })
    .unwrap_or_else(|errors| panic!("{label}: {errors:?}"));
}

#[test]
fn a_return_beside_text_runs_with_own_declarations_of_every_kind() {
    OWN.into_iter().for_each(runs);
}

#[test]
fn a_return_beside_text_runs_with_an_imported_helper_of_every_kind() {
    IMPORTED.into_iter().for_each(runs);
}
