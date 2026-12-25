//! `grid = step(grid);`: a `let mut` vector takes a whole new vector, and the
//! old one is released once, before the new one takes its place (#3036).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use semaprax::hir;

const SOURCE: &str = r#"module test.owned_vec_replacement;

@id("replace.step")
fn step(grid: borrow Vec<i64>) -> Vec<i64>
{
    let mut out: Vec<i64> = [];
    for x in grid { out.push(x + 1); }
    out
}

@id("replace.words")
fn words(n: i64) -> Vec<string>
{
    let mut out: Vec<string> = [];
    for i in 0..n { out.push("w" + string_from_i64(i)); }
    out
}

@id("replace.longer")
fn longer(list: own Vec<i64>) -> Vec<i64>
{
    let mut out = list;
    out.push(9);
    out
}

@id("replace.shown")
fn shown(list: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for x in list { total = total * 10 + x; }
    total
}

@id("replace.lent")
fn lent() -> i64
{
    let mut grid = [1, 2, 3];
    let kept = [7];
    for _ in 0..3 { grid = step(grid); }
    shown(grid) * 10 + shown(kept)
}

@id("replace.given")
fn given() -> i64
{
    let mut list = [1];
    let later = "later";
    list = longer(list);
    shown(list) + string_len(later)
}

@id("replace.literals")
fn literals(n: i64) -> i64
{
    let mut row: Vec<i64> = [1, 2];
    let mut total = 0;
    for i in 0..n {
        if i > 0 { row = [i, i]; } else { row = []; }
        row.push(5);
        total += shown(row);
    }
    let next = [4];
    row = next;
    total * 10 + shown(row)
}

@id("replace.texts")
fn texts(stop: i64) -> i64
{
    let mut names = ["a", "b"];
    let mut total = 0;
    for i in 0..3 {
        if i != 1 { names = words(i + 2); }
        let held = "ab" + string_from_i64(i);
        total += 12 / (stop - i) + string_len(held);
    }
    for name in names { total += str_len_bytes(name); }
    total
}

@id("replace.left")
fn left(n: i64) -> i64
{
    let mut row = [1];
    let mut i = 0;
    while true {
        row = [i, 2];
        row.push(3);
        if i == n { return shown(row); }
        i += 1;
    }
    0
}

@id("replace.divided")
fn divided(n: i64) -> Vec<i64> { [1, 12 / n] }

@id("replace.failure")
fn failure() -> i64
{
    let mut row = [1];
    row = divided(2);
    row = divided(0);
    shown(row)
}

@id("replace.literals-run") fn literals_run() -> i64 { literals(3) }
@id("replace.texts-kept") fn texts_kept() -> i64 { texts(5) }
@id("replace.texts-failure") fn texts_failure() -> i64 { texts(2) }
@id("replace.left-run") fn left_run() -> i64 { left(4) }

@id("app.main")
fn main() -> i64 { lent() }
"#;

const CASES: &[(&str, &str, bool)] = &[
    // [1, 2, 3] becomes [4, 5, 6].
    ("replace.lent", "ok|4567", false),
    ("replace.given", "ok|24", false),
    // 5, 115 and 225, then the 4 of the last list.
    ("replace.literals-run", "ok|3454", false),
    // 12/5 + 12/4 + 12/3, three texts of three bytes, four of two bytes.
    ("replace.texts-kept", "ok|26", false),
    ("replace.texts-failure", "semaprax.arithmetic.v1|4", false),
    ("replace.left-run", "ok|423", false),
    ("replace.failure", "semaprax.arithmetic.v1|4", false),
];

#[test]
fn a_replaced_vector_roundtrips() {
    assert_roundtrip(SOURCE);
}

#[test]
fn a_replaced_vector_runs_on_the_interpreter() {
    assert_interpreter(SOURCE, CASES);
}

#[test]
fn a_replaced_vector_is_released_once() {
    assert_native_settlement(SOURCE, CASES);
}

#[test]
fn a_replaced_vector_takes_the_replacement_plan() {
    let resolved = hir::resolve(&program(SOURCE)).unwrap();
    let plan = |id: &str| {
        let function = resolved
            .functions
            .iter()
            .find(|item| item.id.as_str() == id);
        function.unwrap().cleanup_plan.schema.to_owned()
    };
    for id in [
        "replace.lent",
        "replace.given",
        "replace.literals",
        "replace.texts",
    ] {
        assert_eq!(plan(id), "semaprax.cleanup-plan.v16", "{id}");
    }
    // An exit in the loop keeps the plan of lexical exits.
    assert_eq!(plan("replace.left"), "semaprax.cleanup-plan.v18");
    // An update that gives the vector back stays what it was.
    assert_ne!(plan("replace.step"), "semaprax.cleanup-plan.v16");
}

#[test]
fn a_plan_without_the_reservation_or_the_release_is_refused() {
    let resolved = hir::resolve(&program(SOURCE)).unwrap();
    hir::validate(&resolved).unwrap();
    let mut forged = 0;
    for function in 0..resolved.functions.len() {
        let blocks = resolved.functions[function].cleanup_plan.blocks.len();
        for block in 0..blocks {
            let count = resolved.functions[function].cleanup_plan.blocks[block]
                .transitions
                .len();
            for at in 0..count {
                let mut hostile = resolved.clone();
                let transitions =
                    &mut hostile.functions[function].cleanup_plan.blocks[block].transitions;
                if !matches!(
                    transitions[at],
                    semaprax::cleanup_plan::CleanupTransition::ReserveRenewal { .. }
                        | semaprax::cleanup_plan::CleanupTransition::Renew { .. }
                ) {
                    continue;
                }
                transitions.remove(at);
                forged += 1;
                assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
            }
        }
    }
    assert!(forged > 8, "{forged}");
}

#[test]
fn other_whole_vector_assignments_stay_refused() {
    for (body, code) in [
        ("let mut v = [1]; v = v; 0", "SPX-U105"),
        (
            "let mut v = [1]; let w = [2]; v = vec_push<i64>(w, 1); 0",
            "SPX-U105",
        ),
        ("let v = [1]; v = [2]; 0", "SPX-U101"),
        ("let mut v = [1]; v = [true]; 0", "SPX-U102"),
        ("let mut v = [1]; let w = v; v = [2]; shown(w)", "SPX-O101"),
        ("let mut v = [1]; let w = [2]; v = w; shown(w)", "SPX-O101"),
    ] {
        let source = format!("{SOURCE}\n@id(\"replace.bad\") fn bad() -> i64 {{ {body} }}\n");
        let errors = match semaprax::parse(&source, std::path::Path::new("bad.spx")) {
            Err(error) => vec![error],
            Ok(program) => semaprax::verify::verify(&program),
        };
        assert!(
            errors.iter().any(|error| error.code == code),
            "{body}: {errors:?}"
        );
    }
}
