//! `record Row { id: i64, note: Option<string> }`: a record owns an `Option` or
//! `Result` that owns text or bytes (`docs/OWNED-STRING-RECORDS-V1.md`).

use super::owned_record_outcomes::backends_agree;
use semaprax::{format, parse, verify};
use std::path::Path;

const TEXT: &str = r#"module app.rows;

@id("row") record Row {
    @id("row.id") id: i64,
    @id("row.note") note: Option<string>,
    @id("row.name") name: string,
}
@id("held") record Held {
    @id("held.row") row: Row,
    @id("held.state") state: Result<string, i64>,
}
@id("row.text") fn text(n: i64) -> Option<string> {
    if n > 0 { Some(string_from_i64(n)) } else { None }
}
@id("row.make") fn make(n: i64) -> Row { Row { id: n, note: text(n), name: "ab" } }
@id("row.size") fn size(note: own Option<string>) -> i64 {
    match own note { Some(x) => string_len(x), None => 0, }
}
@id("row.code") fn code(state: own Result<string, i64>) -> i64 {
    match own state { Ok(x) => string_len(x), Err(e) => e, }
}
@id("row.forward") fn forward(row: own Row) -> Row { row }
@id("row.peek") fn peek(row: borrow Row) -> i64 { row.id + string_len(row.name) }
@id("row.noted") fn noted(row: own Row, n: i64) -> Row { row with { note: text(n) } }
@id("row.named") fn named(row: own Row) -> Row { row with { name: "wide" } }
@id("row.take") fn take(row: own Row) -> i64 {
    match own row { Row { id, note, name } => id * 100 + size(note) * 10 + string_len(name), }
}
@id("row.open") fn open(row: own Row) -> i64 {
    match own row { Row { id, note, name } => match own note {
        Some(x) => string_len(x),
        None => 7,
    }, }
}
@id("row.unpack") fn unpack(held: own Held) -> i64 {
    match own held {
        Held { row: Row { id, note, name }, state } => id + size(note) + code(state),
    }
}
@id("row.once") fn once(n: i64) -> i64 {
    let row = noted(named(forward(make(n))), n - 1);
    let seen = peek(row);
    seen + take(row)
}
@id("row.failure") fn failure() -> i64 {
    let row = make(3);
    let gone = row.id / (row.id - 3);
    gone + take(row)
}
@id("app.main") fn main() -> i64 {
    let mut total = 0;
    for n in 0..4 { total += once(n); }
    let good = Held { row: make(12), state: Err(4) };
    let bad = Held { row: make(0), state: Ok("abc") };
    total + open(make(123)) * 10000 + open(make(0)) * 100000 + (unpack(good) + unpack(bad)) * 1000000
}
"#;

// `once(n)` is `n + 4` and `n * 100 + size * 10 + 4`, where only 2 and 3 keep a
// text of one digit: 8, 109, 220, 321. `open` is 3 and 7, `unpack` 18 and 3.
const TEXT_VALUE: i64 = 658 + 30_000 + 700_000 + 21_000_000;

const DATA: &str = r#"module app.parts;

@id("part") record Part {
    @id("part.key") key: i64,
    @id("part.data") data: Option<Bytes>,
    @id("part.state") state: Result<i64, Bytes>,
}
@id("part.block") fn block(n: i64) -> Option<Bytes> {
    if n > 0 { Some(bytes_zeroed(4usize)) } else { None }
}
@id("part.good") fn good(n: i64) -> Result<i64, Bytes> { Ok(n) }
@id("part.bad") fn bad() -> Result<i64, Bytes> { Err(bytes_zeroed(2usize)) }
@id("part.size") fn size(data: own Option<Bytes>) -> i64 {
    match own data { Some(b) => 3, None => 1, }
}
@id("part.code") fn code(state: own Result<i64, Bytes>) -> i64 {
    match own state { Ok(n) => n, Err(b) => 20, }
}
@id("part.take") fn take(part: own Part) -> i64 {
    match own part { Part { key, data, state } => key * 100 + size(data) * code(state), }
}
@id("part.failure") fn failure() -> i64 {
    let part = Part { key: 0, data: block(5), state: bad() };
    let gone = 1 / part.key;
    gone + take(part)
}
@id("app.main") fn main() -> i64 {
    let first = Part { key: 1, data: block(4), state: good(5) };
    let second = Part { key: 2, data: block(0), state: bad() };
    let third = second with { data: block(1) };
    take(first) + take(third) * 1000
}
"#;

const DATA_VALUE: i64 = 115 + 260_000;

const LIST: &str = r#"module app.lists;

@id("list") record Shelf {
    @id("list.items") items: Vec<i64>,
    @id("list.note") note: Option<string>,
}
@id("list.text") fn text(n: i64) -> Option<string> {
    if n > 0 { Some("four") } else { None }
}
@id("list.make") fn make(n: i64) -> Shelf { Shelf { items: [n, 2], note: text(n) } }
@id("list.size") fn size(note: own Option<string>) -> i64 {
    match own note { Some(x) => string_len(x), None => 0, }
}
@id("list.take") fn take(list: own Shelf) -> i64 {
    match own list { Shelf { items, note } => vec_get<i64>(items, 0usize) * 10 + size(note), }
}
@id("list.failure") fn failure() -> i64 {
    let list = make(3);
    let gone = vec_get<i64>(list.items, 0usize) / 0;
    gone + take(list)
}
@id("app.main") fn main() -> i64 { take(make(3)) + take(make(0)) * 100 }
"#;

const LIST_VALUE: i64 = 34;

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    let program = parse(source, Path::new("rows.spx")).unwrap_or_else(|e| panic!("{source}: {e}"));
    let mut report = verify::verify(&program);
    report.retain(|item| item.severity == semaprax::diagnostic::Severity::Error);
    report
}

fn agrees(source: &str, prefix: &str, value: i64) {
    let report = errors(source);
    assert!(report.is_empty(), "{report:?}");
    let first = parse(source, Path::new("rows.spx")).unwrap();
    let canonical = format::canonical(&first);
    let again = parse(&canonical, Path::new("rows.spx")).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let run = crate::probes::run_cli(source, "owning-record-outcomes", false);
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        value.to_string(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let failing = source
        .replace("fn main() -> i64 {", "fn main() -> i64 { failure() +")
        .replace("failure() +\n    let", "failure();\n    let");
    let failed = crate::probes::run_cli(&failing, "owning-record-outcomes-fail", false);
    assert!(!failed.status.success());
    let message = String::from_utf8_lossy(&failed.stderr);
    assert!(message.contains("division by zero"), "{message}");
    backends_agree(source, prefix, value);
}

#[test]
fn a_record_owns_an_outcome_of_text_on_every_engine() {
    agrees(TEXT, "row", TEXT_VALUE);
}

#[test]
fn a_record_owns_an_outcome_of_bytes_on_every_engine() {
    agrees(DATA, "part", DATA_VALUE);
}

#[test]
fn a_record_owns_a_vector_beside_an_outcome_of_text_on_every_engine() {
    agrees(LIST, "list", LIST_VALUE);
}

const REFUSED: &str = r#"module app.refused;
@id("row") record Row { @id("row.id") id: i64, @id("row.note") note: Option<string>, }
@id("make") fn make(n: i64) -> Row { Row { id: n, note: None } }
@id("size") fn size(note: own Option<string>) -> i64 { match own note { Some(x) => 1, None => 0, } }
"#;

/// Each refused form names its place and what to write instead.
#[test]
fn every_other_use_of_an_owning_outcome_in_a_record_says_what_to_write() {
    let main = "@id(\"main\") fn main() -> i64 { 0 }\n";
    assert!(errors(&format!("{REFUSED}{main}")).is_empty());
    for (form, code, place, help) in [
        (
            "fn f(row: own Row) -> i64 { let x = row.note; 1 }",
            "SPX-O117",
            "row.note",
            "`match own row { Row { id, note } => … }`",
        ),
        (
            "fn f(row: own Row) -> i64 { size(row.note) }",
            "SPX-O117",
            "row.note",
            "`match own row { Row { id, note } => … }`",
        ),
        (
            "fn f(row: borrow Row) -> i64 { size(row.note) }",
            "SPX-O117",
            "row.note",
            "`row: own Row`",
        ),
        (
            "fn f(n: i64) -> i64 { size(make(n).note) }",
            "SPX-O117",
            "make(n).note",
            "`let row = make(n); match own row { Row { id, note } => … }`",
        ),
        (
            "fn f(row: borrow Row) -> i64 { match borrow row { Row { id, note } => id, } }",
            "SPX-O117",
            "note",
            "`match own row { Row { id, note } => … }`",
        ),
        (
            "fn f(row: own Row) -> Option<string> { match own row { Row { id, note } => note, } }",
            "SPX-T216",
            "=> note",
            "match own note",
        ),
        (
            "fn f(rows: borrow Vec<Row>) -> i64 { 0 }",
            "SPX-T223",
            "rows: borrow Vec<Row>",
            "`note: string, has_note: bool`",
        ),
        (
            "fn f(row: own Row) -> Option<Row> { Option<Row>::Some { value: row } }",
            "SPX-T223",
            "Option<Row>",
            "`note: string, has_note: bool`",
        ),
        (
            "variant Kept { @id(\"kept.a\") A { @id(\"kept.a.row\") row: Row, }, @id(\"kept.b\") B, }",
            "SPX-T215",
            "@id(\"kept.a.row\") row: Row",
            "`note: string, has_note: bool`",
        ),
        (
            "variant Kept { @id(\"kept.a\") A { @id(\"kept.a.note\") note: Option<string>, }, @id(\"kept.b\") B, }",
            "SPX-T215",
            "@id(\"kept.a.note\") note: Option<string>",
            "`note: string, has_note: bool`",
        ),
        (
            "record Cell<T> { @id(\"cell.item\") item: T, @id(\"cell.note\") note: Option<string>, }",
            "SPX-T223",
            "@id(\"cell.note\") note: Option<string>",
            "without type parameters",
        ),
        (
            "record Wide { @id(\"wide.data\") data: [u8; 2], @id(\"wide.note\") note: Option<string>, }",
            "SPX-T223",
            "@id(\"wide.note\") note: Option<string>",
            "without type parameters",
        ),
        (
            "fn f(n: i64) -> i64 { let mut row = make(n); row.note = None; 0 }",
            "SPX-U109",
            "row.note = None",
            "row with { note: ",
        ),
    ] {
        let source = format!("{REFUSED}@id(\"tried\") {form}\n{main}");
        let report = errors(&source);
        let found = report.iter().find(|item| {
            item.code == code
                && item.help.as_deref().is_some_and(|text| text.contains(help))
        });
        let found = found.unwrap_or_else(|| panic!("{form}\n{report:?}"));
        let start = found.span.unwrap().start;
        let from = source.rfind(form).unwrap() + form.find(place).unwrap();
        assert!((from..from + place.len()).contains(&start), "{form}: {found:?}");
    }
}

/// `requires` on such a record is refused once, at the clause, whether or not
/// the program has a value of it.
#[test]
fn an_invariant_of_a_record_with_an_owning_outcome_is_not_checked_yet() {
    let source = REFUSED.replace(
        "note: Option<string>, }",
        "note: Option<string>, } requires id > 0",
    );
    let source = format!("{source}@id(\"main\") fn main() -> i64 {{ 0 }}\n");
    let report = errors(&source);
    let [found] = report.as_slice() else {
        panic!("{report:?}")
    };
    assert_eq!(found.code, "SPX-C104");
    let clause = source.find("id > 0").unwrap();
    assert_eq!(found.span.unwrap().start, clause);
    assert!(found
        .help
        .as_deref()
        .is_some_and(|help| help.contains("remove the `requires` of `Row`")));
}
