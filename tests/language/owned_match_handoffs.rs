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
fn map_temporary_in_a_loop_condition() {
    case(
        "",
        r#"let mut i = 0;
    while map_len(map_of(i)) > 0usize && i < n { i = i + 1; }
    while map_len(map_of(i)) as i64 + string_len(text_of(i)) > i { i = i + 1; }
    i"#,
        160,
    );
}

#[test]
fn branch_values_that_are_boxes() {
    case(
        r#"
@id("h.boxed")
fn boxed(n: i64) -> Box<i64> { box_new<i64>(n + 4) }

@id("h.pick")
fn pick(left: own Box<i64>, n: i64) -> Box<i64> { if n > 1 { left } else { boxed(n) } }
"#,
        r#"let first = if n > 2 { boxed(7) } else { if n > 1 { boxed(8) } else { boxed(n) } };
    box_into_inner<i64>(if n > 0 { first } else { boxed(20) }) + box_into_inner<i64>(pick(boxed(1), n))"#,
        913,
    );
}

#[test]
fn branch_values_that_are_iterators() {
    case(
        r#"
@id("h.items")
fn items(n: i64) -> Iter<i64> { vec_into_iter<i64>(vec_of<i64>(n, 9)) }
"#,
        r#"let picked = if n > 1 { items(3) } else { items(n) };
    match own iter_next<i64>(if n > 0 { picked } else { items(6) }) {
        IterStep::Done {} => 0,
        IterStep::Yield { item, rest } => item,
    }"#,
        183,
    );
}

#[test]
fn a_lent_box_or_iterator_needs_a_name() {
    for (kind, make) in [
        ("Box<i64>", "box_new<i64>(n)"),
        ("Iter<i64>", "vec_into_iter<i64>(vec_of<i64>(n))"),
    ] {
        for (argument, accepted) in [
            ("make(1)", true),
            ("if n > 1 { make(1) } else { make(2) }", false),
            ("{ let item = make(1); item }", false),
        ] {
            let source = format!(
                "module test.lent;\n@id(\"h.make\")\nfn make(n: i64) -> {kind} {{ {make} }}\n@id(\"h.read\")\nfn read(item: borrow {kind}) -> i64 {{ 2 }}\n@id(\"app.main\")\nfn main() -> i64 {{ let n = 1; read({argument}) }}\n"
            );
            let program = semaprax::parse(&source, std::path::Path::new("lent.spx")).unwrap();
            let diagnostics = semaprax::verify::verify(&program);
            assert_eq!(
                diagnostics.is_empty(),
                accepted,
                "{argument}: {diagnostics:?}"
            );
            assert!(
                diagnostics.iter().all(|item| item.code == "SPX-O118"),
                "{argument}: {diagnostics:?}"
            );
        }
    }
}

/// Without a text operation the Web module has no functions that end the texts
/// of a vector, so the host keeps such a vector. The probes repeat the call.
#[test]
fn text_vector_without_a_text_operation() {
    let source = r#"module test.literal_texts;

@id("h.case")
fn case(n: i64) -> i64 {
    let names = vec_push<string>(vec_push<string>(vec_with_capacity<string>(2usize), "a"), "bc");
    vec_len<string>(names) as i64 + n
}

@id("h.failure")
fn failure() -> i64 {
    let zero = 0;
    case(2) / zero
}

@id("app.main")
fn main() -> i64 { case(1) * 10 + case(2) }
"#;
    agrees(source, "h", 34);
}

/// A by-value `match` or `if let` whose arms yield one owner handle: a map, a
/// set, a `Vec`, `Bytes`, a `Box` and an `Iter`, over a scalar and over an
/// `Option<i64>`, with a guard, a nested `if` and as a `let` initialiser.
const OWNER_ARMS: &str = r#"module test.owner_arms;

@id("p.half")
fn half(n: i64) -> Option<i64>
{
    if n % 2 == 0 { Some(n / 2) } else { None }
}

@id("o.counts")
fn counts(n: i64) -> Map<string, i64>
{
    match half(n) {
        Some(h) => map_set(map_new<string, i64>(4usize), "a", h),
        None => map_new<string, i64>(2usize),
    }
}

@id("o.seen")
fn seen(n: i64) -> Set<i64>
{
    let made = match n {
        0 => set_new<i64>(2usize),
        k if k > 4 => set_insert<i64>(set_new<i64>(4usize), k),
        _ => set_insert<i64>(set_insert<i64>(set_new<i64>(4usize), 7), n),
    };
    made
}

@id("o.items")
fn items(n: i64) -> Vec<i64>
{
    if let Some(h) = half(n) { vec_of<i64>(h, 1) } else { vec_of<i64>(9) }
}

@id("o.raw")
fn raw(n: i64) -> Bytes
{
    match half(n) {
        Some(h) => if h > 2 { bytes_zeroed(3usize) } else { bytes_zeroed(2usize) },
        None => bytes_zeroed(1usize),
    }
}

@id("o.boxed")
fn boxed(n: i64) -> Box<i64>
{
    match half(n) { Some(h) => box_new<i64>(h + 1), None => box_new<i64>(7), }
}

@id("o.steps")
fn steps(n: i64) -> Iter<i64>
{
    match half(n) { Some(h) => vec_into_iter<i64>(vec_of<i64>(h, 1)), None => vec_into_iter<i64>(vec_of<i64>(9)), }
}

@id("o.size")
fn size(v: own Bytes) -> i64
{
    let view = bytes_as_slice(v);
    i64_from_usize(byte_len(view))
}

@id("o.first")
fn first(v: own Iter<i64>) -> i64
{
    match own iter_next<i64>(v) { IterStep::Done {} => 0, IterStep::Yield { item, rest } => item, }
}

@id("o.one")
fn one(n: i64) -> i64
{
    let m = counts(n);
    let s = seen(n);
    let v = items(n);
    let b = box_into_inner<i64>(boxed(n));
    map_get_or(m, "a", 0) + i64_from_usize(map_len(m)) * 10 + i64_from_usize(set_len<i64>(s)) * 100
        + vec_get<i64>(v, 0usize) * 1000 + size(raw(n)) * 10000 + b * 100000 + first(steps(n)) * 1000000
}

@id("app.main")
fn main() -> i64
{
    one(0) + one(5) * 3 + one(8) * 7
}
"#;

#[test]
fn a_by_value_arm_yields_one_owner_handle_on_interpreter_and_native() {
    let interpreted = crate::probes::run_cli(OWNER_ARMS, "owner-arms", false);
    assert!(
        interpreted.status.success(),
        "{}",
        String::from_utf8_lossy(&interpreted.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout).trim(),
        "61016108"
    );
    if crate::backend_tools::command_available("clang") {
        let (success, stdout, stderr) = crate::probes::native_cli(OWNER_ARMS, "owner-arms");
        assert!(success, "{stderr}");
        assert_eq!(stdout, "61016108");
    }
}

/// The Web package of `source` gives `expected` in each of many calls of one
/// instance: 1,000 calls pass the 4,096 live boxes a leaked arm would leave.
pub(super) fn web_repeats(source: &str, expected: i64) {
    let program = semaprax::check(source, "owner-arms.spx").unwrap();
    let root = crate::temp_dir::TempDir::new("owner-arms-web");
    let package = root.path().join("web");
    semaprax::wasm::build_web(&program, &package).unwrap();
    std::fs::write(
        package.join("probe.mjs"),
        format!(
            r#"import {{readFile}} from 'node:fs/promises';
import {{instantiateBytes}} from './semaprax.js';
const {{instance}}=await instantiateBytes(await readFile('./app.wasm'));
for(let i=0;i<1000;i++) {{ const actual=instance.exports.semaprax_main(); if(actual!=={expected}n) throw Error(`call ${{i}}: ${{actual}}`); }}
"#
        ),
    )
    .unwrap();
    let output = std::process::Command::new("node")
        .arg("probe.mjs")
        .current_dir(&package)
        .output()
        .expect("Node is required for the Web package");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
}

#[test]
fn a_by_value_arm_yields_one_owner_handle_on_the_web() {
    web_repeats(OWNER_ARMS, 61_016_108);
}

/// The same handles over a scalar scrutinee, which has a lowering of its own:
/// literals, an or-pattern, a guard, an arm that returns and a nested `if`.
const SCALAR_OWNER_ARMS: &str = r#"module test.scalar_owner_arms;

@id("s.picked")
fn picked(n: i64) -> Box<i64>
{
    match n {
        0 => box_new<i64>(3),
        k if k > 4 => box_new<i64>(k * 2),
        _ => if n > 2 { box_new<i64>(n) } else { box_new<i64>(string_len(string_from_i64(n))) },
    }
}

@id("s.held")
fn held(n: i64) -> Box<Bytes>
{
    let made = match n {
        0 | 1 => box_new<Bytes>(bytes_zeroed(4usize)),
        _ => box_new<Bytes>(bytes_zeroed(2usize)),
    };
    made
}

@id("s.walk")
fn walk(n: i64) -> Iter<i64>
{
    match n {
        0 => vec_into_iter<i64>(vec_of<i64>(8, 1)),
        k if k > 4 => vec_into_iter<i64>(vec_of<i64>(k)),
        _ => vec_into_iter<i64>(vec_of<i64>(9)),
    }
}

@id("s.kept")
fn kept(n: i64) -> Vec<i64>
{
    match n {
        0 => vec_of<i64>(1),
        3 => { return vec_of<i64>(5, 6); },
        _ => vec_of<i64>(n, 2),
    }
}

@id("s.size")
fn size(v: own Bytes) -> i64
{
    let view = bytes_as_slice(v);
    i64_from_usize(byte_len(view))
}

@id("s.first")
fn first(v: own Iter<i64>) -> i64
{
    match own iter_next<i64>(v) { IterStep::Done {} => 0, IterStep::Yield { item, rest } => item, }
}

@id("s.failure")
fn failure() -> i64
{
    let a = picked(0);
    let b = held(1);
    let c = walk(2);
    box_get<i64>(a) / (vec_get<i64>(kept(0), 0usize) - 1)
}

@id("s.one")
fn one(n: i64) -> i64
{
    let v = kept(n);
    let unused = picked(n);
    box_into_inner<i64>(picked(n)) + size(box_into_inner<Bytes>(held(n))) * 10
        + first(walk(n)) * 100 + vec_get<i64>(v, 0usize) * 1000
}

@id("app.main")
fn main() -> i64
{
    one(0) + one(1) * 3 + one(3) * 5 + one(6) * 7
}
"#;

#[test]
fn a_scalar_match_yields_one_owner_handle_on_every_engine() {
    agrees(SCALAR_OWNER_ARMS, "s", 83_705);
    web_repeats(SCALAR_OWNER_ARMS, 83_705);
}

/// An arm that only writes a record with a text is divided over its fields; an
/// arm that binds a name first keeps `SPX-T258`.
#[test]
fn an_arm_that_yields_a_record_with_an_owner_stays_refused() {
    let source = |zero: &str| {
        format!(
            "{DECLARATIONS}
@id(\"h.made\")
fn made(n: i64) -> Text
{{
    match n {{
        0 => {zero},
        _ => Text {{ value: \"b\", n: 1 }},
    }}
}}

@id(\"app.main\")
fn main() -> i64
{{
    0
}}
"
        )
    };
    semaprax::check(&source("Text { value: \"a\", n: 0 }"), "record-arms.spx").unwrap();
    let named = source("{ let made = \"a\"; Text { value: made, n: 0 } }");
    let errors = semaprax::check(&named, "record-arms.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error.code == "SPX-T258"),
        "{errors:?}"
    );
}

/// Replay the original #3030 programs, including inferred matches and the
/// initializer that gave the right value while leaking an owner on the web.
#[test]
fn shape_parity_reproducers_settle_on_every_engine() {
    use super::owned_prelude_strings::settled_web_main;
    use super::owned_text_loop_exits::{
        assert_interpreter, assert_native_settlement, assert_roundtrip, program,
    };

    for (source, expected) in [
        (
            include_str!("../../scripts/shape_parity/reproducers/web_argument.spx"),
            "ok|503",
        ),
        (
            include_str!("../../scripts/shape_parity/reproducers/web_let.spx"),
            "ok|503",
        ),
        (
            include_str!("../../scripts/shape_parity/reproducers/native_scalar_return.spx"),
            "ok|314",
        ),
        (
            include_str!("../../scripts/shape_parity/reproducers/try_owned.spx"),
            "ok|1",
        ),
    ] {
        let cases = &[("app.main", expected, false)];
        assert_roundtrip(source);
        assert_interpreter(source, cases);
        assert_native_settlement(source, cases);
        if crate::backend_tools::command_available("node") {
            assert_eq!(settled_web_main(&program(source)), expected, "{source}");
        }
    }
}
