//! `record Cell<T> { found: Option<T> }`: a generic record holds `Option` and
//! `Result` of Copy scalars and of its own type parameters.

use crate::copy_try_engines::engines_return;
use std::path::Path;

const TYPES: &str = r#"module app.cells;

@id("app.cell")
record Cell<T> {
    @id("app.cell.key")
    key: i64,
    @id("app.cell.found")
    found: Option<T>,
    @id("app.cell.byte")
    byte: Option<u8>,
}

@id("app.both")
record Both<A, B> {
    @id("app.both.state")
    state: Result<A, B>,
    @id("app.both.other")
    other: Result<B, A>,
}
"#;

const BODY: &str = r#"
@id("app.fill")
fn fill<T>(cell: Cell<T>, value: T) -> Cell<T>
{
    Cell<T> { key: cell.key + 1, found: Option<T>::Some { value: value }, byte: cell.byte }
}

@id("app.number")
fn number(cell: Cell<i64>) -> i64
{
    let byte = match cell.byte {
        Option::Some { value } => if value == 9u8 { 9 } else { 1 },
        Option::None {} => 0,
    };
    match cell.found {
        Option::Some { value } => value * 100 + byte * 10 + cell.key,
        Option::None {} => 0 - cell.key,
    }
}

@id("app.flag")
fn flag(cell: Cell<bool>) -> i64
{
    match cell.found {
        Option::Some { value } => if value { 2 } else { 1 },
        Option::None {} => 0,
    }
}

@id("app.sides")
fn sides(both: Both<i64, bool>) -> i64
{
    let first = match both.state {
        Result::Ok { value } => value,
        Result::Err { error } => if error { 3 } else { 4 },
    };
    let second = match both.other {
        Result::Ok { value } => if value { 5 } else { 6 },
        Result::Err { error } => error,
    };
    first * 10 + second
}

@id("app.main")
fn main() -> i64
{
    let empty = Cell<i64> { key: 2, found: Option<i64>::None {}, byte: Option<u8>::Some { value: 9u8 } };
    let mut full = fill<i64>(empty, 7);
    let first = number(full);
    full.found = Option<i64>::Some { value: 8 };
    full.byte = Option<u8>::None {};
    let flags = Cell<bool> { key: 0, found: Option<bool>::None {}, byte: Option<u8>::None {} };
    let marks = flag(flags) * 10 + flag(fill<bool>(flags, true));
    let both = Both<i64, bool> {
        state: Result<i64, bool>::Err { error: false },
        other: Result<bool, i64>::Err { error: 8 },
    };
    let swapped = both with { state: Result<i64, bool>::Ok { value: 1 } };
    ((number(empty) + 2) * 1000 + first) * 10000000 + number(full) * 10000 + marks * 1000 + sides(both) * 10 + sides(swapped)
}
"#;

#[test]
fn a_generic_record_holds_outcomes_on_every_engine() {
    // 7, 9 and key 3: 793; then 8, nothing and 3: 803; marks 2; sides 48 and 18.
    engines_return(
        &format!("{TYPES}{BODY}"),
        "generic-outcome",
        793 * 10_000_000 + 803 * 10_000 + 2_000 + 480 + 18,
    );
}

fn codes(source: &str) -> Vec<&'static str> {
    let program = semaprax::parse(source, Path::new("cells.spx")).unwrap();
    let report = semaprax::verify(&program);
    report.iter().map(|item| item.code).collect()
}

/// An owning argument and any deeper payload stay refused by `check`.
#[test]
fn owning_and_nested_outcomes_of_a_generic_record_stay_refused() {
    let main = "@id(\"app.main\") fn main() -> i64 { 0 }\n";
    assert_eq!(codes(&format!("{TYPES}{main}")), [] as [&str; 0]);
    for held in [
        "Option<Option<T>>",
        "Option<string>",
        "Result<T, Bytes>",
        "Option<Other>",
    ] {
        let source =
            format!("{TYPES}{main}").replace("found: Option<T>", &format!("found: {held}"));
        assert!(!codes(&source).is_empty(), "{held}");
    }
    let owning = format!(
        "{TYPES}{main}@id(\"app.take\") fn take(cell: own Cell<Bytes>) -> i64 {{ cell.key }}\n"
    );
    assert!(!codes(&owning).is_empty());
}
