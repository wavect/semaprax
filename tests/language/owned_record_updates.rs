//! `record with { field: owner }` for an owner that a place or a branch hands
//! over: the field receives it once, and the replaced owner is released once.
use super::owned_record_outcomes::agrees;
use super::printing_web::{default_fails, ARITHMETIC};
use semaprax::{parse, verify};
use std::path::Path;

const TEXT_VALUE: i64 = 4450;
const TEXT: &str = r#"module test.owned_record_updates;

@id("row")
record Row {
    @id("row.name")
    name: string,
    @id("row.data")
    data: Bytes,
    @id("row.tags")
    tags: Map<string, i64>,
    @id("row.n")
    n: i64,
}

@id("row.tagged")
fn tagged(count: i64) -> Map<string, i64> {
    let tags = map_new<string, i64>(8usize);
    if count > 0 { map_set(tags, "tag", count) } else { tags }
}

@id("row.make")
fn make(n: i64) -> Row {
    Row { name: string_concat("a", "b"), data: bytes_zeroed(2usize), tags: tagged(0), n: n }
}

@id("row.data-from")
fn data_from(row: own Row, data: own Bytes) -> Row {
    row with { data: data }
}

@id("row.tags-from")
fn tags_from(row: own Row, tags: own Map<string, i64>) -> Row {
    row with { tags: tags }
}

@id("row.all-from")
fn all_from(row: own Row, name: string, data: own Bytes, tags: own Map<string, i64>, pick: bool) -> Row {
    row with {
        tags: if pick { tags } else { tagged(3) },
        name: name,
        data: if pick { bytes_zeroed(1usize) } else { data },
    }
}

@id("row.late")
fn late(row: own Row, data: own Bytes, zero: i64) -> Row {
    row with { data: data, n: 1 / zero }
}

@id("row.score")
fn score(row: own Row) -> i64 {
    match own row {
        Row { name, data, tags, n } => string_len(name) + (byte_len(bytes_as_slice(data)) as i64) * 10 + (map_len<string, i64>(tags) as i64) * 100 + n * 1000,
    }
}

@id("row.failure")
fn failure() -> i64 {
    score(late(make(1), bytes_zeroed(4usize), 0))
}

@id("app.main")
fn main() -> i64 {
    score(data_from(make(1), bytes_zeroed(4usize)))
        + score(tags_from(make(1), tagged(5)))
        + score(all_from(make(1), "xyz", bytes_zeroed(7usize), tagged(5), true))
        + score(all_from(make(1), "xyz", bytes_zeroed(7usize), tagged(5), false))
}
"#;

const FLAT_VALUE: i64 = 636;
const FLAT: &str = r#"module test.flat_record_updates;

@id("pair")
record Pair {
    @id("pair.left")
    left: Bytes,
    @id("pair.right")
    right: Bytes,
    @id("pair.n")
    n: i64,
}

@id("pair.make")
fn make(n: i64) -> Pair {
    Pair { left: bytes_zeroed(2usize), right: bytes_zeroed(3usize), n: n }
}

@id("pair.fresh")
fn fresh(pair: own Pair) -> Pair {
    pair with { right: bytes_zeroed(5usize) }
}

@id("pair.from")
fn from(pair: own Pair, right: own Bytes, pick: bool) -> Pair {
    pair with { right: if pick { right } else { bytes_zeroed(1usize) }, n: 2 }
}

@id("pair.late")
fn late(pair: own Pair, right: own Bytes, zero: i64) -> Pair {
    pair with { right: right, n: 1 / zero }
}

@id("pair.score")
fn score(pair: own Pair) -> i64 {
    match own pair {
        Pair { left, right, n } => (byte_len(bytes_as_slice(left)) as i64) + (byte_len(bytes_as_slice(right)) as i64) * 10 + n * 100,
    }
}

@id("pair.failure")
fn failure() -> i64 {
    score(late(make(1), bytes_zeroed(4usize), 0))
}

@id("app.main")
fn main() -> i64 {
    score(fresh(make(1)))
        + score(from(make(1), bytes_zeroed(7usize), true))
        + score(from(make(1), bytes_zeroed(7usize), false))
}
"#;

#[test]
fn a_moved_owner_replaces_a_field_on_every_engine() {
    agrees(TEXT, "row", TEXT_VALUE);
}

#[test]
fn a_replaced_bytes_field_is_released_on_every_engine() {
    agrees(FLAT, "pair", FLAT_VALUE);
}

#[test]
fn a_late_scalar_failure_after_a_bytes_move_keeps_the_division_error() {
    let (prefix, _) = FLAT.split_once("fn main()").unwrap();
    let source = format!("{prefix}fn main() -> i64 {{ failure() }}\n");
    default_fails(&source, ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn a_bytes_owner_cannot_replace_two_fields() {
    let source = FLAT.replace(
        "right: right, n: 1 / zero",
        "left: right, right: right, n: 1 / zero",
    );
    let parsed = parse(&source, Path::new("flat-record-updates.spx")).unwrap();
    let diagnostics = verify::verify(&parsed);
    assert!(
        diagnostics.iter().any(|d| d.code == "SPX-O101"),
        "{diagnostics:?}"
    );
}

#[path = "owned_record_updates/generic_repair.rs"]
mod generic_repair;
#[path = "owned_record_updates/nested_repair.rs"]
mod nested_repair;
#[path = "owned_record_updates/repair_plan.rs"]
mod repair_plan;

fn repair_fixture() -> String {
    let (prefix, _) = FLAT.split_once("@id(\"pair.failure\")").unwrap();
    format!(
        "{prefix}{}",
        r#"
@id("pair.replace")
fn replace(pair: own Pair, replacement: own Bytes) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: replacement };
    score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("pair.reverse")
fn reverse(pair: own Pair) -> i64 {
    let a = pair.left;
    let b = pair.right;
    let reversed = pair with { right: a, left: b };
    score(reversed)
}

@id("pair.swap")
fn swap(pair: own Pair) -> i64 {
    score(pair with { right: pair.left, left: pair.right })
}

@id("pair.both")
fn both(pair: own Pair, zero: i64) -> i64 {
    let old = pair.left;
    let repaired = pair with { left: bytes_zeroed(4usize), right: bytes_zeroed(6usize), n: 1 / zero };
    score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("pair.failure")
fn failure() -> i64 { both(make(1), 0) }

@id("app.main")
fn main() -> i64 {
    replace(make(1), bytes_zeroed(4usize)) + reverse(make(1)) + both(make(1), 1) + swap(make(1))
}
"#
    )
}

#[test]
fn covered_byte_moves_preserve_siblings_and_settle_each_owner_once() {
    let source = repair_fixture();
    agrees(&source, "pair", 136 + 123 + 166 + 123);
    let (prefix, _) = source.split_once("fn main()").unwrap();
    let failure = format!("{prefix}fn main() -> i64 {{ failure() }}\n");
    default_fails(&failure, ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn only_definitely_moved_and_fully_replaced_byte_fields_can_be_repaired() {
    for (body, code) in [
        ("let old = pair.left; score(pair)", "SPX-O109"),
        ("let old = pair.left; let view = bytes_as_slice(pair.right); let fixed = pair with { left: replacement }; score(fixed) + (byte_len(view) as i64)", "SPX-T265"),
        ("let old = pair.left; score(pair with { right: replacement })", "SPX-O109"),
        ("let old = pair.left; let fixed = pair with { left: replacement }; score(pair)", "SPX-O101"),
        ("let old = if pick { pair.left } else { bytes_zeroed(1usize) }; let fixed = pair with { left: replacement }; score(pair)", "SPX-O101"),
        ("let view = bytes_as_slice(pair.right); let old = if pick { pair.left } else { bytes_zeroed(1usize) }; let fixed = pair with { left: replacement }; score(fixed) + (byte_len(view) as i64)", "SPX-T265"),
        // An initializer reading its own base is staged before the update.
        // Moving right into left leaves right missing too.
        ("let old = pair.left; score(pair with { left: pair.right })", "SPX-O109"),
    ] {
        let source = format!("{FLAT}\n@id(\"pair.bad\") fn bad(pair: own Pair, replacement: own Bytes, pick: bool) -> i64 {{ {body} }}\n");
        let parsed = parse(&source, Path::new("repair.spx")).unwrap();
        let diagnostics = verify::verify(&parsed);
        assert!(diagnostics.iter().any(|d| d.code == code), "{body}: {diagnostics:?}");
    }
}

fn conditional_repair_fixture() -> String {
    let (prefix, _) = FLAT.split_once("@id(\"pair.failure\")").unwrap();
    format!(
        "{prefix}{}",
        r#"
@id("pair.optional")
fn optional(pair: own Pair, pick: bool) -> i64 {
    let old = if pick { pair.left } else { bytes_zeroed(1usize) };
    let repaired = pair with { left: bytes_zeroed(4usize) };
    score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("pair.either")
fn either(pair: own Pair, pick: bool, zero: i64) -> i64 {
    let old = if pick { pair.left } else { pair.right };
    let repaired = pair with { left: bytes_zeroed(4usize), right: bytes_zeroed(6usize), n: 1 / zero };
    score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("pair.local")
fn local(pick: bool) -> i64 {
    let pair = make(1);
    let old = if pick { bytes_zeroed(1usize) } else { pair.right };
    let repaired = pair with { right: bytes_zeroed(7usize) };
    score(repaired) + (byte_len(bytes_as_slice(old)) as i64)
}

@id("pair.promoted.optional")
fn promoted_optional(pair: own Pair, replacement: own Bytes, pick: bool) -> i64 {
    let old = if pick { pair.left } else { bytes_zeroed(1usize) };
    score(pair with { left: replacement })
}

@id("pair.promoted.either")
fn promoted_either(pair: own Pair, replacement: own Bytes, pick: bool) -> i64 {
    let old = if pick { pair.left } else { pair.right };
    score(pair with { left: replacement, right: old })
}

@id("pair.failure")
fn failure() -> i64 { either(make(1), true, 0) }

@id("pair.conditional.failure")
fn conditional_failure(pick: bool) -> i64 { either(make(1), pick, 0) }

@id("app.main")
fn main() -> i64 {
    optional(make(1), true) + optional(make(1), false) + local(true) + local(false)
        + either(make(1), true, 1) + either(make(1), false, 1)
}
"#
    )
}

#[test]
fn conditional_byte_holes_are_repaired_on_both_branches() {
    let source = conditional_repair_fixture();
    let parsed = parse(&source, Path::new("conditional-repair.spx")).unwrap();
    let canonical = semaprax::format::canonical(&parsed);
    let round_trip = parse(&canonical, Path::new("conditional-repair.spx")).unwrap();
    assert_eq!(semaprax::format::canonical(&round_trip), canonical);
    assert_eq!(
        semaprax::graph::revision(&parsed),
        semaprax::graph::revision(&round_trip)
    );
    let graph = semaprax::graph::to_json(&round_trip).unwrap();
    semaprax::graph::verify_json(&round_trip, &graph).unwrap();
    agrees(&canonical, "pair", 136 + 135 + 166 + 167 + 173 + 175);

    // Keep each entry below the 32-allocation path budget.
    let (prefix, _) = source.split_once("fn main()").unwrap();
    let direct = format!(
        r#"{prefix}fn main() -> i64 {{
    promoted_optional(make(1), bytes_zeroed(4usize), true)
        + promoted_optional(make(1), bytes_zeroed(4usize), false)
        + promoted_either(make(1), bytes_zeroed(4usize), true)
        + promoted_either(make(1), bytes_zeroed(4usize), false)
}}"#
    );
    agrees(&direct, "pair", 134 + 134 + 124 + 134);
}

#[test]
fn conditional_repair_late_failure_preserves_the_selected_status() {
    let source = conditional_repair_fixture();
    let (prefix, _) = source.split_once("fn main()").unwrap();
    for pick in ["true", "false"] {
        let failure = format!("{prefix}fn main() -> i64 {{ conditional_failure({pick}) }}\n");
        default_fails(&failure, ARITHMETIC, "semaprax.arithmetic.v1 4");
    }
}

#[test]
fn conditional_repair_must_cover_every_possible_hole() {
    let source = conditional_repair_fixture().replace(
        "left: bytes_zeroed(4usize), right: bytes_zeroed(6usize), n: 1 / zero",
        "left: bytes_zeroed(4usize), n: 1 / zero",
    );
    let parsed = parse(&source, Path::new("conditional-uncovered.spx")).unwrap();
    let diagnostics = verify::verify(&parsed);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.code == "SPX-O109" || d.code == "SPX-O110"),
        "{diagnostics:?}"
    );
}
