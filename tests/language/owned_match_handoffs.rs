//! Every transfer and scope exit that the cleanup plan records has one replay
//! in the native and the Wasm emitter. Each row is a position whose replay was
//! missing: the owner stayed behind, was released late or moved twice.
use super::owned_record_outcomes::agrees;

const DECLARATIONS: &str = r#"module test.owned_match_handoffs;

@id("h.text")
record Text {
    @id("h.text.value")
    value: string,
    @id("h.text.n")
    n: i64,
}

@id("h.data")
record Data {
    @id("h.data.value")
    value: Bytes,
    @id("h.data.n")
    n: i64,
}

@id("h.tags")
record Tags {
    @id("h.tags.value")
    value: Map<string, i64>,
    @id("h.tags.n")
    n: i64,
}

@id("h.both")
record Both {
    @id("h.both.left")
    left: Bytes,
    @id("h.both.right")
    right: string,
    @id("h.both.n")
    n: i64,
}

@id("h.text-of")
fn text_of(n: i64) -> string { if n > 1 { string_concat("ab", "c") } else { string_concat("d", "e") } }

@id("h.map-of")
fn map_of(n: i64) -> Map<string, i64> { map_set(map_new<string, i64>(4usize), "k", n) }

@id("h.some")
fn some(n: i64) -> Option<string> {
    if n > 1 { Option<string>::Some { value: text_of(n) } } else { Option<string>::None {} }
}

@id("h.plain")
fn plain(n: i64) -> Option<i64> {
    if n > 1 { Option<i64>::Some { value: n } } else { Option<i64>::None {} }
}

@id("h.size")
fn size(text: string) -> i64 { string_len(text) }

@id("h.length")
fn length(data: own Bytes) -> i64 { byte_len(bytes_as_slice(data)) as i64 }

@id("h.total")
fn total(both: own Both) -> i64 {
    match own both { Both { left, right, n } => length(left) * 10 + string_len(right) + n, }
}
"#;

/// Run `body` as a function of `n` for 0 to 3 on every engine. The probes call
/// the program repeatedly, so an owner that stays behind exhausts a budget.
fn case(declarations: &str, body: &str, expected: i64) {
    let source = format!(
        r#"{DECLARATIONS}{declarations}
@id("h.case")
fn case(n: i64) -> i64 {{
    {body}
}}

@id("h.failure")
fn failure() -> i64 {{
    let zero = 0;
    case(2) / zero
}}

@id("app.main")
fn main() -> i64 {{
    ((case(0) * 3 + case(1)) * 3 + case(2)) * 3 + case(3)
}}
"#
    );
    agrees(&source, "h", expected);
}

#[test]
fn branch_value_of_a_record_arm_bytes() {
    case(
        "",
        r#"let row = Data { value: bytes_zeroed(3usize), n: n };
    let other = bytes_zeroed(5usize);
    length(match own row { Data { value, n: k } => if n > 1 { value } else { other }, })"#,
        192,
    );
}

#[test]
fn branch_value_of_a_record_arm_map() {
    case(
        "",
        r#"let row = Tags { value: map_of(n), n: n };
    let other = map_new<string, i64>(1usize);
    let picked = match own row { Tags { value, n: k } => if n > 1 { value } else { other }, };
    map_len(picked) as i64"#,
        4,
    );
}

#[test]
fn branch_value_of_a_record_arm_text() {
    case(
        "",
        r#"let row = Text { value: text_of(n), n: n };
    size(match own row { Text { value, n: k } => if n > 1 { value } else { "long" }, })"#,
        156,
    );
}

#[test]
fn match_value_of_a_record_arm() {
    case(
        "",
        r#"let row = Text { value: text_of(n), n: n };
    let option = some(n);
    size(match own row { Text { value, n: k } => match own option { Option::Some { value: inner } => inner, Option::None {} => "long", }, })"#,
        156,
    );
}

#[test]
fn match_result_read_in_place() {
    case(
        "",
        r#"let row = Text { value: text_of(n), n: n };
    let other = Text { value: text_of(n), n: n };
    string_len(match own row { Text { value, n: k } => string_concat(value, "!"), }) * 10 + string_compare("de", match own other { Text { value, n: k } => value, })"#,
        1244,
    );
}

#[test]
fn update_of_a_record_with_a_map() {
    case(
        "",
        r#"let row = Tags { value: map_of(n), n: n };
    let next = row with { value: map_set(map_of(n), "j", n) };
    match own next { Tags { value, n: k } => (map_len(value) as i64) * 10 + k, }"#,
        818,
    );
}

#[test]
fn update_as_a_call_argument() {
    case(
        r#"
@id("h.seven")
fn seven(both: own Both) -> i64 { total(both with { n: 7 }) }
"#,
        r#"let both = Both { left: bytes_zeroed(2usize), right: text_of(n), n: n };
    seven(both)"#,
        1164,
    );
}

#[test]
fn shared_arm_in_a_loop_text() {
    case(
        "",
        r#"let option = plain(n);
    let mut sum = 0;
    for i in 0..3 { sum = sum + match option { Option::Some { value } => value + string_len(text_of(i)), Option::None {} => 1, }; }
    sum"#,
        163,
    );
}

#[test]
fn shared_arm_in_a_loop_map() {
    case(
        "",
        r#"let option = plain(n);
    let mut sum = 0;
    for i in 0..3 { sum = sum + match option { Option::Some { value } => value + (map_len(map_of(i)) as i64), Option::None {} => 1, }; }
    sum"#,
        147,
    );
}

#[test]
fn single_arm_in_a_loop() {
    case(
        "",
        r#"let mut sum = 0;
    for i in 0..3 { sum = sum + match i { y => string_len(text_of(y)), }; }
    sum + n"#,
        298,
    );
}

#[test]
fn own_arm_without_an_owner() {
    case(
        "",
        r#"match own some(n) { Option::Some { value } => string_len(value), Option::None {} => string_len(text_of(n)) + 5, }"#,
        264,
    );
}

#[test]
fn borrow_variant_arm() {
    case(
        "",
        r#"let option = some(n);
    let first = match borrow option { Option::Some { value } => string_len(text_of(n)), Option::None {} => string_len(text_of(n)) * 2, };
    first + (match own option { Option::Some { value } => string_len(value), Option::None {} => 0, })"#,
        168,
    );
}

#[test]
fn borrow_record_arm() {
    case(
        "",
        r#"let row = Text { value: text_of(n), n: n };
    let first = match borrow row { Text { value, n: k } => n + string_len(text_of(n)), };
    first + (match own row { Text { value, n: k } => string_len(value), })"#,
        186,
    );
}

#[test]
fn match_result_as_a_call_argument() {
    case(
        "",
        r#"size(match own some(n) { Option::Some { value } => value, Option::None {} => "zz", }) * 10 + string_len(string_concat(match own some(n) { Option::Some { value } => value, Option::None {} => "zz", }, "!"))"#,
        964,
    );
}

#[test]
fn match_result_in_a_binding() {
    case(
        "",
        r#"let text = match own some(n) { Option::Some { value } => value, Option::None {} => "zz", };
    size(text)"#,
        84,
    );
}

#[test]
fn match_result_in_an_assignment() {
    case(
        "",
        r#"let mut text = "a";
    text = match own some(n) { Option::Some { value } => value, Option::None {} => "zz", };
    size(text)"#,
        84,
    );
}

#[test]
fn match_result_in_a_payload_of_the_same_case() {
    case(
        "",
        r#"let option = Option<string>::Some { value: match own some(n) { Option::Some { value } => value, Option::None {} => "zz", } };
    match own option { Option::Some { value } => size(value), Option::None {} => 0, }"#,
        84,
    );
}

#[test]
fn scalar_arm_map() {
    case(
        "",
        r#"match n { 1 => map_len(map_of(n)) as i64, _ => (map_len(map_of(n)) as i64) + 4, }"#,
        164,
    );
}

#[test]
fn scalar_guard_map() {
    case(
        "",
        r#"match n - n { 0 if map_len(map_of(n)) + map_len(map_of(1)) > 3usize => 4, _ => n, }"#,
        18,
    );
}

#[test]
fn variant_guard_map() {
    case(
        "",
        r#"match plain(n + 2) { Option::Some { value } if map_len(map_of(n)) + map_len(map_of(1)) > 1usize => value, Option::Some { value } => 3, Option::None {} => 8, }"#,
        98,
    );
}

#[test]
fn scalar_arm_with_an_early_return() {
    case(
        r#"
@id("h.word")
fn word(n: i64) -> string {
    match n { 0 => "zero", _ => { if n > 2 { return "odd"; }; string_concat(text_of(n), "!") }, }
}
"#,
        "size(word(n))",
        150,
    );
}

#[test]
fn match_result_of_an_owned_result() {
    case(
        r#"
@id("h.read")
fn read(n: i64) -> Result<i64, string> {
    if n > 1 { Result<i64, string>::Ok { value: n } } else { Result<i64, string>::Err { error: text_of(n) } }
}
"#,
        r#"let bound = match own read(n) { Result::Ok { value } => "lit", Result::Err { error } => error, };
    size(match own read(n) { Result::Ok { value } => "lit", Result::Err { error } => error, }) * 10 + size(bound)"#,
        924,
    );
}

#[test]
fn map_temporary_beside_an_early_exit() {
    case(
        "",
        r#"let mut sum = 0;
    for i in 0..4 {
        if map_len(map_of(n)) > 0usize && i == n { break; }
        sum = sum + 1;
    }
    sum"#,
        18,
    );
}

#[test]
fn scalar_guard_that_consumes_a_record() {
    case(
        "",
        r#"let row = Text { value: text_of(n), n: n };
    match n { 2 if size(match own row { Text { value, n: k } => value, }) > 2 => 4, _ => n, }"#,
        24,
    );
}

#[test]
fn false_scalar_guard_that_consumed_a_record() {
    case(
        "",
        r#"let both = Both { left: bytes_zeroed(3usize), right: text_of(n), n: n };
    match n { 1 if total(both) > 90 => 4, 1 => 7, _ => n, }"#,
        72,
    );
}

#[test]
fn scalar_guard_that_consumes_a_field() {
    case(
        "",
        r#"let row = Data { value: bytes_zeroed(3usize), n: n };
    match n { 2 if length(row.value) > 2 => 4, _ => n, }"#,
        24,
    );
}

/// A false guard falls through, so a later arm may miss what the guard moved.
#[test]
fn an_arm_after_a_consuming_guard_cannot_move_the_owner_again() {
    for (owner, consumer) in [
        (
            "Both { left: bytes_zeroed(3usize), right: text_of(n), n: n }",
            "total",
        ),
        ("text_of(n)", "size"),
    ] {
        for arms in [
            "_ => READ(owner),",
            "1 => READ(owner), _ => 5,",
            "1 if READ(owner) > 1 => 7, _ => 5,",
        ] {
            let arms = arms.replace("READ", consumer);
            let source = format!(
                "{DECLARATIONS}\n@id(\"app.main\")\nfn main() -> i64 {{\n    let n = 1;\n    let owner = {owner};\n    match n {{ 1 if {consumer}(owner) > 90 => 4, {arms} }}\n}}\n"
            );
            let program =
                semaprax::parse(&source, std::path::Path::new("guard-moves.spx")).unwrap();
            let diagnostics = semaprax::verify::verify(&program);
            assert!(
                diagnostics.iter().any(|item| item.code == "SPX-O107"),
                "{arms}: {diagnostics:?}"
            );
        }
    }
}
