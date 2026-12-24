//! Vector updates on one path beside text that a condition read, values moved
//! into a renewed vector, and hostile plans for both (#2954).
use super::owned_text_loop_exits::{
    assert_interpreter, assert_native_settlement, assert_roundtrip, program,
};
use semaprax::cleanup_plan::{CleanupRegionId, ExitContinuation};
use semaprax::hir;

const SOURCE: &str = r#"module test.owned_text_branch_updates;

@id("item.note")
record Note { @id("item.note.text") text: string, @id("item.note.size") size: i64, }

@id("branch.updates")
fn updates(w: string, n: i64) -> i64
{
    let mut v: Vec<i64> = [1, 2];
    if w == "ab" { v[0] = 7; }
    if string_len(w) > 1 && n > 0 { let next = v[1] + 1; v[1] = next; }
    if n > 9 { v[0] = 1; } else if w != "zz" { let next = v[1] * 3; v[1] = next; }
    if n > 0 { if w == "no" { v[0] = 0; } }
    let kind = match string_len(w) { 2 => 1, _ => 0, };
    if kind == 1 { let next = v[0] + string_len(w); v[0] = next; }
    let shown = string_len("n" + string_from_i64(n));
    if shown > 1 { let last = v[1]; v = vec_set<i64>(v, 1usize, last + string_len("n" + string_from_i64(n))); }
    if w == "zz" { return -1; }
    let mut total = 0;
    for x in v { total = total * 10 + x; }
    total
}

@id("branch.taken")
fn taken() -> i64 { updates("ab", 1) }

@id("branch.skipped")
fn skipped() -> i64 { updates("c", 0) }

@id("branch.returned")
fn returned() -> i64 { updates("zz", 0) }

@id("branch.failure")
fn failure() -> i64
{
    let w = "ab";
    let mut v: Vec<i64> = [1, 2];
    if w == "ab" { v[0] = 0; }
    let held = "later";
    1 / v[0] + string_len(held)
}

@id("moved.texts")
fn texts(stop: i64) -> i64
{
    let word = "ab";
    let mut names = vec_push<string>(vec_with_capacity<string>(5usize), "n");
    let mut total = 0;
    for i in 0..3 {
        names = vec_push<string>(names, if word == "ab" { "k" + string_from_i64(i) } else { "z" });
        total += 12 / (stop - i);
    }
    for name in names { total += str_len_bytes(name); }
    total
}

@id("moved.notes")
fn notes(stop: i64) -> i64
{
    let word = "ab";
    let mut items = vec_with_capacity<Note>(3usize);
    let mut total = 0;
    for i in 0..3 {
        items = vec_push<Note>(items, Note { text: "k" + string_from_i64(i), size: string_len(word) });
        total += 12 / (stop - i);
    }
    total + (vec_len<Note>(items) as i64)
}

@id("moved.rows")
fn rows(stop: i64) -> i64
{
    let word = "ab";
    let mut rows = vec_with_capacity<Vec<i64>>(3usize);
    let later = "later";
    if word == "ab" {
        rows = vec_push<Vec<i64>>(rows, vec_of<i64>(string_len("k" + string_from_i64(stop)), 1));
    }
    let shown = 12 / (stop - 2);
    shown + (vec_len<Vec<i64>>(rows) as i64) + string_len(later)
}

@id("moved.branch")
fn branch(stop: i64) -> i64
{
    let word = "ab";
    let mut names = vec_with_capacity<string>(2usize);
    let mut total = 0;
    if string_len(word) > 1 {
        let held = "held" + string_from_i64(stop);
        names = vec_push<string>(names, held);
        total = 12 / (stop - 2);
    }
    for name in names { total += str_len_bytes(name); }
    total
}

@id("moved.texts-kept") fn texts_kept() -> i64 { texts(5) }
@id("moved.texts-failure") fn texts_failure() -> i64 { texts(2) }
@id("moved.notes-kept") fn notes_kept() -> i64 { notes(5) }
@id("moved.notes-failure") fn notes_failure() -> i64 { notes(2) }
@id("moved.rows-kept") fn rows_kept() -> i64 { rows(5) }
@id("moved.rows-failure") fn rows_failure() -> i64 { rows(2) }
@id("moved.branch-kept") fn branch_kept() -> i64 { branch(5) }
@id("moved.branch-failure") fn branch_failure() -> i64 { branch(2) }

@id("app.main")
fn main() -> i64 { taken() }
"#;

const CASES: &[(&str, &str, bool)] = &[
    // [1, 2] becomes [7 + 2, (2 + 1) * 3 + 2].
    ("branch.taken", "ok|101", false),
    // [1, 2] becomes [1, 2 * 3 + 2].
    ("branch.skipped", "ok|18", false),
    ("branch.returned", "ok|-1", false),
    ("branch.failure", "semaprax.arithmetic.v1|4", false),
    ("moved.texts-kept", "ok|16", false),
    ("moved.texts-failure", "semaprax.arithmetic.v1|4", false),
    ("moved.notes-kept", "ok|12", false),
    ("moved.notes-failure", "semaprax.arithmetic.v1|4", false),
    ("moved.rows-kept", "ok|10", false),
    ("moved.rows-failure", "semaprax.arithmetic.v1|4", false),
    ("moved.branch-kept", "ok|9", false),
    ("moved.branch-failure", "semaprax.arithmetic.v1|4", false),
];

#[test]
fn owned_text_branch_updates_roundtrip() {
    assert_roundtrip(SOURCE);
}

#[test]
fn owned_text_branch_updates_interpreter() {
    assert_interpreter(SOURCE, CASES);
}

#[test]
fn owned_text_branch_updates_native_settlement() {
    assert_native_settlement(SOURCE, CASES);
}

/// Run `forge` on every matching place of every function; each must be refused.
fn refused(
    what: &str,
    message: &str,
    mut forge: impl FnMut(&mut semaprax::cleanup_plan::CleanupPlan, usize) -> bool,
) {
    let resolved = hir::resolve(&program(SOURCE)).unwrap();
    hir::validate(&resolved).unwrap();
    let mut forged = 0;
    for function in 0..resolved.functions.len() {
        for site in 0.. {
            let mut hostile = resolved.clone();
            if !forge(&mut hostile.functions[function].cleanup_plan, site) {
                break;
            }
            forged += 1;
            let error = hir::validate(&hostile).unwrap_err();
            assert_eq!(error.code, "SPX-H006", "{what} {function} {site}");
            assert!(error.message.contains(message), "{what}: {error:?}");
        }
    }
    assert!(forged > 8, "{what}: {forged} forged plans");
}

/// Scope exits look up the flags of the storages that leave. A storage outside
/// every region would then never leave, so it must not reach them. Here the
/// comparison with the rebuilt plan refuses first; `validate_regions` of the
/// replay refuses it too ("storage not assigned to exactly one region").
#[test]
fn a_leaf_outside_every_region_is_refused() {
    refused("missing region", "region", |plan, site| {
        let slots: Vec<_> = plan
            .regions
            .iter()
            .enumerate()
            .flat_map(|(region, item)| (0..item.slots.len()).map(move |slot| (region, slot)))
            .collect();
        let Some(&(region, slot)) = slots.get(site) else {
            return false;
        };
        plan.regions[region].slots.remove(slot);
        true
    });
    refused("unknown region", "", |plan, site| {
        let Some(exit) = plan.exits.get_mut(site) else {
            return false;
        };
        exit.leaves_regions.push(CleanupRegionId(9999));
        true
    });
}

/// A renewed vector keeps its place, so a failure releases the text created for
/// the new value first. No other order replays.
#[test]
fn a_failure_after_a_renewal_releases_in_exactly_one_order() {
    refused("release order", "", |plan, site| {
        let exit = plan
            .exits
            .iter_mut()
            .filter(|exit| {
                exit.finalize_in_order.len() > 1
                    && matches!(exit.continuation, ExitContinuation::ReturnFailure { .. })
            })
            .nth(site);
        let Some(exit) = exit else {
            return false;
        };
        exit.finalize_in_order.swap(0, 1);
        true
    });
}
