//! `record with { field: owner }` for an owner that a place or a branch hands
//! over: the field receives it once, and the replaced owner is released once.
use super::owned_record_outcomes::{agrees, backends_agree};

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

/// The interpreter does not admit an update of a record of `Bytes` only.
#[test]
fn a_replaced_bytes_field_is_released_on_both_backends() {
    backends_agree(FLAT, "pair", FLAT_VALUE);
}
