//! `p.found = Option<i64>::Some { .. }`: an `Option` or `Result` field of a
//! `let mut` record or class is replaced on every engine.

use crate::copy_try_engines::engines_return;
use std::path::Path;

const SOURCE: &str = r#"module app.fields;

@id("app.row")
record Row {
    @id("app.row.id")
    id: i64,
    @id("app.row.found")
    found: Option<i64>,
    @id("app.row.state")
    state: Result<u8, char>,
    @id("app.row.last")
    last: i64,
}

@id("app.meter")
class Meter {
    @id("app.meter.last")
    last: Option<bool>,

    @id("app.meter.value")
    fn value(self: Meter) -> i64
    {
        match self.last {
            Option::Some { value } => if value { 2 } else { 1 },
            Option::None {} => 0,
        }
    }
}

@id("app.next")
fn next(row: Row) -> Option<i64>
{
    match row.found {
        Option::Some { value } => Option<i64>::Some { value: value + row.id },
        Option::None {} => Option<i64>::Some { value: 1 },
    }
}

@id("app.read")
fn read(row: Row) -> i64
{
    let found = match row.found {
        Option::Some { value } => value,
        Option::None {} => 0 - 1,
    };
    let state = match row.state {
        Result::Ok { value } => if value == 7u8 { 7 } else { 1 },
        Result::Err { error } => if error == 'x' { 5 } else { 2 },
    };
    found * 1000 + state * 100 + row.last * 10 + row.id
}

@id("app.main")
fn main() -> i64
{
    let mut row = Row {
        id: 3,
        found: Option<i64>::None {},
        state: Result<u8, char>::Err { error: 'y' },
        last: 4,
    };
    let kept = row;
    let empty = read(row);
    row.found = next(row);
    let mut turn = 0;
    while turn < 3 {
        turn = turn + 1;
        row.found = Option<i64>::Some { value: turn * 2 + 4 };
        if turn == 2 {
            row.state = Result<u8, char>::Err { error: 'x' };
        }
    }
    let filled = read(row);
    row.state = if filled > 0 { Result<u8, char>::Ok { value: 7u8 } } else { kept.state };
    row.found = kept.found;
    let mut meter = Meter { last: Option<bool>::None {} };
    let before = meter.value();
    meter.last = Option<bool>::Some { value: true };
    empty * 1000000000 + filled * 10000 + (read(row) + 1000) * 10 + meter.value() + before
}
"#;

#[test]
fn an_outcome_field_is_replaced_on_every_engine() {
    // (-1, 'y' is 2, 4, 3): -757. Ten: 3 * 2 + 4, then 'x' is 5: 10543.
    // Reset with 7: -257, so 743.
    engines_return(
        SOURCE,
        "outcome-field",
        -757 * 1_000_000_000 + 105_430_000 + 7_430 + 2,
    );
}

fn codes(source: &str) -> Vec<&'static str> {
    let program = semaprax::parse(source, Path::new("fields.spx")).unwrap();
    let report = semaprax::verify::verify(&program);
    report.iter().map(|item| item.code).collect()
}

/// Every other aggregate field stays refused.
#[test]
fn another_aggregate_field_is_not_replaced() {
    let refused = SOURCE.replace(
        "row.found = kept.found;",
        "row.found = Option<bool>::None {};",
    );
    assert_eq!(codes(&refused), ["SPX-U110"]);
    for (field, value) in [
        ("Pair", "Pair { a: 1 }"),
        ("Either", "Either::Left { a: 1 }"),
    ] {
        let source = format!(
            r#"module app.fields;
@id("app.pair") record Pair {{ @id("app.pair.a") a: i64, }}
@id("app.either") variant Either {{ @id("app.either.left") Left {{ @id("app.either.left.a") a: i64, }}, @id("app.either.none") None, }}
@id("app.row") record Row {{ @id("app.row.held") held: {field}, }}
@id("app.main") fn main() -> i64 {{ let mut row = Row {{ held: {value} }}; row.held = {value}; 0 }}
"#
        );
        assert_eq!(codes(&source), ["SPX-U109"], "{field}");
    }
}
