//! SPX-LINT020: a literal argument that a `requires` clause refuses.
use super::*;

const ARGUMENTS: &str = r#"module p.n020;
@id("div") fn div(a: i64, b: i64) -> i64 requires b != 0 requires a >= 0 - 5 { a / b }
@id("low") fn low(a: i64, b: i64) -> i64 requires a < b { a }
@id("pos") fn pos(n: i64) -> i64 requires n > 0 && n < 10 { n }
@id("no") fn no(n: i64) -> i64 requires n > 5 requires n < 3 { n }
@id("x") fn x(n: i64) -> i64 { div(4, 0) } //!
@id("y") fn y(n: i64) -> i64 { if n > 0 { pos(-1) } else { 1 } } //!
@id("z") fn z(n: i64) -> i64 { pos(10) } //!
@id("o") fn o() -> bool { true || pos(0) == 1 }
@id("n") fn n() -> bool { false && pos(0) == 1 }
@id("i") fn i() -> i64 { if false { pos(0) } else { 1 } }
@id("g") fn g(n: i64) -> i64 { div(4, 2) + div(0, n) + low(3, 2) + pos(9) + pos(n) }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_only_arguments_that_a_contract_refuses() {
    marked_findings(
        ARGUMENTS,
        "SPX-LINT020",
        &["div", "pos"],
        &["refused argument of div", "refused argument of pos"],
    );
}

/// `verified` must not stand alone beside a clause that a run refutes.
#[test]
fn check_and_lint_warn_of_a_clause_that_a_run_refutes() {
    const REFUTED: &str = r#"module p.s114;
@id("zero") fn zero(n: i64) -> i64 requires n >= 0 && n <= 10 ensures result > 100 { n + 1 }
@id("y") fn y() -> i64 { zero(0 - 1) }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    fs::write(root.join("lint.spx"), REFUTED).unwrap();
    for arguments in [
        &["lint.spx", "--json"][..],
        &["lint.spx", "--lint", "--json"],
    ] {
        let result = cli(&root, arguments);
        assert!(result.status.success(), "{result:?}");
        let text = String::from_utf8(result.stdout).unwrap();
        let found: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &serde_json::Value| row["code"] == "SPX-S114")
            .collect();
        assert_eq!(found.len(), 2, "{text}");
        assert_eq!(found[0]["severity"], "warning");
        assert_eq!(
            found[0]["message"],
            "a run refutes this contract clause: `y` calls `zero` with n = -1; \
             to reproduce, call `y()`"
        );
        assert_eq!(
            found[1]["message"],
            "a run refutes this contract clause: n = 0 gives result = 1; \
             to reproduce, call `zero(0)`"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

/// #3071: a `main` that always stops is told so, with the call and the
/// value; `requires` proves the divisor; an ordinary file gets one line.
#[test]
fn a_stop_that_is_certain_is_a_warning_and_the_verdict_counts_the_sites() {
    const STOPS: &str = r#"module p.stops;
@id("avg") fn avg(total: i64, count: i64) -> i64 { total / count }
@id("app.main") fn main() -> i64 { let args = 0; avg(10, args) }
"#;
    const GUARDED: &str = r#"module p.stops;
@id("avg") fn avg(total: i64, count: i64) -> i64 requires count > 0 { total / count }
@id("app.main") fn main() -> i64 { avg(10, 2) }
"#;
    const ORDINARY: &str = r#"module p.stops;
@id("add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("app.main") fn main() -> i64 { add(1, 2) }
"#;
    let root = fixture();
    let warnings = |source: &str, arguments: &[&str]| {
        fs::write(root.join("lint.spx"), source).unwrap();
        let result = cli(&root, arguments);
        assert!(result.status.success(), "{result:?}");
        let text = String::from_utf8(result.stdout).unwrap();
        let found: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &serde_json::Value| row["code"] == "SPX-S114")
            .collect();
        found
    };
    let verdict = |source: &str, json: bool| {
        fs::write(root.join("lint.spx"), source).unwrap();
        let flags: &[&str] = if json {
            &["lint.spx", "--contract-verdict", "--json"]
        } else {
            &["lint.spx", "--contract-verdict"]
        };
        String::from_utf8(cli(&root, flags).stdout).unwrap()
    };
    let stop = "every run of `main` stops here in the call `avg(10, 0)`: `10 / 0` divides by zero";
    for arguments in [
        &["lint.spx", "--json"][..],
        &["lint.spx", "--lint", "--json"],
    ] {
        let found = warnings(STOPS, arguments);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["severity"], "warning");
        assert_eq!(
            found[0]["message"],
            format!("this operation stops the program: {stop}")
        );
        assert!(warnings(GUARDED, arguments).is_empty());
        assert!(warnings(ORDINARY, arguments).is_empty());
    }

    let text = verdict(STOPS, false);
    assert!(
        text.contains(
            "run-time checks: 1 division, index and arithmetic sites: 0 proved never to stop, \
             1 refuted by a run, 0 guarded at run time\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(&format!("lint.spx:2 `total / count`: {stop}\n")),
        "{text}"
    );
    let report: serde_json::Value = serde_json::from_str(&verdict(STOPS, true)).unwrap();
    let row = &report["sites"]["rows"][0];
    assert_eq!(row["kind"], "division");
    assert_eq!(row["status"], "refuted");
    assert_eq!(row["certain"], true);
    assert_eq!(row["line"], 2);

    // `requires count > 0` proves the divisor nonzero.
    let text = verdict(GUARDED, false);
    assert!(
        text.contains("1 proved never to stop, 0 refuted by a run, 0 guarded at run time\n"),
        "{text}"
    );
    assert!(!text.contains("always stops"), "{text}");

    // An addition of two unbounded numbers overflows for some: one line, no
    // warning and nothing listed.
    let text = verdict(ORDINARY, false);
    assert_eq!(text.matches("run-time checks: ").count(), 1, "{text}");
    assert!(
        text.contains("0 proved never to stop, 1 refuted by a run, 0 guarded at run time\n"),
        "{text}"
    );
    assert!(!text.contains("always stops"), "{text}");
    let report: serde_json::Value = serde_json::from_str(&verdict(ORDINARY, true)).unwrap();
    assert_eq!(report["sites"]["rows"][0]["certain"], false);
    assert!(report["sites"]["rows"][0]["evidence"]
        .as_str()
        .is_some_and(|text| text.contains("does not fit its type")));

    const INDEXED: &str = "module p.at;\n@id(\"p.at.of\") pub fn of(xs: borrow Vec<i64>, i: usize) -> i64 { xs[i] }\n@id(\"p.at.main\") fn main() -> i64 { of([1], 0usize) }\n";
    let report: serde_json::Value = serde_json::from_str(&verdict(INDEXED, true)).unwrap();
    let rows = report["sites"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["kind"], "index");
    assert_eq!(rows[0]["status"], "guarded");
    fs::remove_dir_all(root).unwrap();
}

/// A refuting argument is the smallest found, not the end of its type.
#[test]
fn a_refuting_argument_is_moved_toward_zero() {
    const REFUTED: &str = r#"module p.s114;
@id("low") fn low(n: i64) -> i64 requires n >= 0 { n }
@id("y") fn y(a: i64, b: i64) -> i64 { low(a) }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    fs::write(root.join("lint.spx"), REFUTED).unwrap();
    let result = cli(&root, &["lint.spx", "--json"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains(
            "`y` with a = -1, b = 0 calls `low` with n = -1; to reproduce, call `y(-1, 0)`"
        ),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// A record or variant of scalars is written as its constructor.
#[test]
fn a_record_or_variant_argument_is_written_as_its_constructor() {
    const FAILING: &str = r#"module p.records;
record Pair { a: i64, b: bool }
variant Shape { Square { side: i64 }, Point }
@id("f") fn f(pair: Pair, shape: Shape) -> i64 ensures result > 0 { pair.a }
@id("test_f") fn test_f() -> i64 { f(Pair { a: 0, b: true }, Shape::Square { side: 2 }) }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    fs::write(root.join("lint.spx"), FAILING).unwrap();
    let result = cli(&root, &["lint.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    let call = "f(Pair { a: 0, b: true }, Shape::Square { side: 2 })";
    assert!(
        text.contains(&format!("to reproduce, call `{call}`")),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// SARIF carries the rows of the command without `--sarif`.
#[test]
fn sarif_carries_the_refuted_clause_of_check_and_lint() {
    const REFUTED: &str = r#"module p.s114;
@id("next") fn next(n: i64) -> i64 requires n >= 0 && n <= 10 ensures result > 100 { n + 1 }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    fs::write(root.join("lint.spx"), REFUTED).unwrap();
    for arguments in [
        &["lint.spx", "--sarif"][..],
        &["lint.spx", "--lint", "--sarif"],
    ] {
        let result = cli(&root, arguments);
        assert!(result.status.success(), "{result:?}");
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let rows = report["runs"][0]["results"].as_array().unwrap();
        assert!(
            rows.iter()
                .any(|row| row["ruleId"] == "SPX-S114" && row["level"] == "warning"),
            "{report}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

/// A Project that states no contract still hears of one that its calls break.
#[test]
fn check_warns_of_a_requires_that_only_a_dependency_states() {
    let root = fixture();
    let command = |arguments: &[&str]| {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output
    };
    command(&["new", "app"]);
    command(&["add", "app", "std.core", "^0.1.0"]);
    let app = r#"module app.app;
use function @id("app.add") from app.core as add;
use function @id("std.core.clamp") from std.core as clamp;

@id("app.app.main")
fn main() -> i64
{
    clamp(add(19, 23), 5, 0)
}
"#;
    fs::write(root.join("app/src/app.spx"), app).unwrap();
    let result = command(&["check", "app", "--json"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains("SPX-S114")
            && text.contains("calls `std.core.clamp` with value = 42, low = 5, high = 0"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// The arms that give the same `bool` are one path after the `let`.
#[test]
fn an_ensures_behind_a_long_match_into_a_bool_is_proved() {
    let root = fixture();
    let source = r#"module p.join;

@id("p.join.at")
fn at(input: borrow Slice<u8>, index: usize) -> bool
{
    match byte_get(input, index) { Option::Some { value: byte } => byte == 92u8, Option::None {} => false, }
}

@id("p.join.kind")
fn kind(input: borrow Slice<u8>, start: usize) -> i64
    ensures result >= 0 && result <= 3
{
    let simple = match byte_get(input, start) { Option::Some { value: byte } => match byte { 34u8 => true, 92u8 => true, 47u8 => true, 98u8 => true, 102u8 => true, 110u8 => true, 114u8 => true, 116u8 => true, _ => false, }, Option::None {} => false, };
    let high = at(input, start + 1usize);
    let low = at(input, start + 2usize);
    let other = at(input, start + 3usize);
    if simple { 1 } else { if high { 3 } else { if low { 2 } else { if other { 2 } else { 0 } } } }
}

@id("p.join.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("join.spx"), source).unwrap();
    let result = cli(&root, &["join.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("1 proved statically"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

/// A dependency function that the Project never calls is judged as well.
#[test]
fn include_dependencies_proves_a_clause_of_a_function_that_nothing_calls() {
    let root = fixture();
    let command = |arguments: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .unwrap()
    };
    assert!(command(&["new", "app"]).status.success());
    let manifest = root.join("app/semaprax.toml");
    let text = fs::read_to_string(&manifest)
        .unwrap()
        .replacen(
            "version = \"0.1.0\"\n",
            "version = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n",
            1,
        )
        .replace("web = [\"app.add\"]", "web = []");
    fs::write(&manifest, text).unwrap();
    assert!(command(&["add", "app", "std.bytes", "^0.1.0"])
        .status
        .success());
    let result = command(&[
        "check",
        "app",
        "--contract-verdict",
        "--include-dependencies",
    ]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.lines()
            .any(|line| { line.starts_with("proved statically: std.bytes.trim_start ensures[0]") }),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// A predicate or a named constant says what it does in its body.
#[test]
fn a_callee_without_ensures_is_walked_in_place_of_its_call() {
    let root = fixture();
    let source = r#"module p.inline;

@id("p.inline.valid")
fn valid(state: usize) -> bool
{
    state <= 5usize
}

@id("p.inline.depth")
fn max_depth() -> i64
{
    64
}

@id("p.inline.next")
fn next(state: usize) -> usize
    ensures result <= 5usize
{
    if valid(state) { state } else { 2usize }
}

@id("p.inline.admit")
fn admit(depth: i64) -> i64
    requires depth >= 0
    requires depth <= max_depth()
    ensures result >= 0 && result <= max_depth()
{
    if depth < max_depth() { depth + 1 } else { depth }
}

@id("p.inline.wide")
fn wide(byte: u8) -> i64
    ensures result >= 0 && result <= 255
{
    i64_from_u8(byte)
}

@id("p.inline.digit")
fn digit(byte: u8) -> i64
    ensures result >= -1 && result <= 9
{
    if byte >= 48u8 && byte <= 57u8 { wide(byte) - 48 } else { -1 }
}

@id("p.inline.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("inline.spx"), source).unwrap();
    let result = cli(&root, &["inline.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("4 proved statically"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

/// Every run of `same` breaks its clause, which no interval says.
#[test]
fn check_warns_of_a_counterexample_that_only_a_sample_finds() {
    let root = fixture();
    let source = r#"fn same(x: i64) -> i64
    ensures result > x
{
    x
}
fn main() {
    println("{same(8)}");
}
"#;
    fs::write(root.join("same.spx"), source).unwrap();
    let result = cli(&root, &["same.spx", "--json"]);
    assert!(result.status.success(), "{result:?}");
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains("SPX-S114")
            && text.contains("property sample with x = 0; to reproduce, call `same(0)`"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Which of two numbers is larger bounds their difference.
#[test]
fn a_known_order_bounds_a_difference() {
    let root = fixture();
    let source = r#"module p.order;

@id("p.order.remaining")
fn remaining(now: i64, deadline: i64) -> i64
    requires now >= 0 && deadline >= 0
    ensures result >= 0
{
    if now >= deadline { 0 } else { deadline - now }
}

@id("p.order.gap")
fn gap(low: i64, high: i64) -> i64
    requires low >= 0
    requires low < high
    ensures result >= 1
{
    high - low
}

@id("p.order.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("order.spx"), source).unwrap();
    let result = cli(&root, &["order.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("2 proved statically"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

/// `get_or` promises `-1..255`, and with the fallback `0` it gives `0..255`.
#[test]
fn a_leaf_callee_says_what_it_does_with_these_arguments() {
    let root = fixture();
    let source = r#"module p.bytes;

@id("p.bytes.get_or")
fn get_or(view: borrow Slice<u8>, index: usize, fallback: i64) -> i64
    requires fallback >= -1 && fallback <= 255
    ensures result >= -1 && result <= 255
{
    match byte_get(view, index) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => fallback, }
}

@id("p.bytes.read_u16")
fn read_u16(view: borrow Slice<u8>, offset: usize) -> i64
    requires offset + 2usize <= byte_len(view)
    ensures result >= 0 && result <= 65535
{
    get_or(view, offset, 0) + get_or(view, offset + 1usize, 0) * 256
}

@id("p.bytes.read_u32")
fn read_u32(view: borrow Slice<u8>, offset: usize) -> i64
    requires offset + 4usize <= byte_len(view)
    ensures result >= 0 && result <= 4294967295
{
    read_u16(view, offset) + read_u16(view, offset + 2usize) * 65536
}

@id("p.bytes.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("bytes.spx"), source).unwrap();
    let result = cli(&root, &["bytes.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("3 proved statically"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

/// A costly function takes its share of the sample and no more.
#[test]
fn a_costly_function_leaves_the_sample_its_share_for_a_later_one() {
    let root = fixture();
    let source = r#"module p.share;

@id("p.share.busy")
fn busy(x: i64) -> i64
    ensures result >= 0
{
    let mut i = 0;
    while i < 100000 {
        i = i + 1;
        i < 100000
    }
    i
}

@id("p.share.same")
fn same(x: i64) -> i64
    ensures result > x
{
    x
}

@id("p.share.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("share.spx"), source).unwrap();
    let result = cli(&root, &["share.spx", "--json"]);
    assert!(result.status.success(), "{result:?}");
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("to reproduce, call `same(0)`"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_remainder_is_smaller_than_its_divisor() {
    let root = fixture();
    let source = r#"module p.rem;

@id("p.rem.padded")
fn padded(n: usize) -> usize
    requires n <= 1000usize
    ensures result % 4usize == 0usize
{
    (n + 2usize) / 3usize * 4usize
}

@id("p.rem.rem_euclid")
fn rem_euclid(dividend: i64, divisor: i64) -> i64
    requires divisor != 0
    requires dividend != -9223372036854775807 - 1 || divisor != -1
    ensures result >= 0
{
    let remainder = dividend % divisor;
    if remainder < 0 { if divisor > 0 { remainder + divisor } else { remainder - divisor } } else { remainder }
}

@id("p.rem.below")
fn below(value: i64, upper: i64) -> i64
    requires value >= 0 && upper > 0
    ensures result >= 0 && result < upper
{
    value % upper
}

@id("p.rem.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("rem.spx"), source).unwrap();
    let result = cli(&root, &["rem.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("3 proved statically"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

/// One loop, run twice through two calls read in place, ends in two values.
#[test]
fn two_calls_of_a_looping_callee_are_not_taken_as_equal() {
    let root = fixture();
    let source = r#"module p.twice;

@id("p.twice.count")
fn count(n: i64) -> i64
    requires n >= 0 && n <= 10
{
    let mut i = 0;
    while i < n {
        i = i + 1;
        i < n
    }
    i
}

@id("p.twice.same")
fn same(x: i64, y: i64) -> bool
    requires x >= 0 && x <= 10 && y >= 0 && y <= 10
    ensures result
{
    count(x) == count(y)
}

@id("p.twice.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("twice.spx"), source).unwrap();
    let result = cli(&root, &["twice.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains("no contract clause is proved statically"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Equal sums are one value; a sum that may overflow is still not proved.
#[test]
fn a_linear_clause_is_proved_whatever_the_order_of_its_terms() {
    let root = fixture();
    let source = r#"module p.linear;

@id("p.linear.double")
fn double(value: i64) -> i64
    requires 0 <= value && value <= 1000
    ensures result == value * 2
{
    value + value
}

@id("p.linear.cancel")
fn cancel(a: i64, b: i64) -> i64
    requires 0 <= a && a <= 1000 && 0 <= b && b <= 1000
    ensures result == 3 * a + b
{
    a + b + a * 4 - 2 * a
}

@id("p.linear.unbounded")
fn unbounded(value: i64) -> i64
    ensures result == value * 2
{
    value + value
}

@id("p.linear.wrong")
fn wrong(value: i64) -> i64
    requires 0 <= value && value <= 1000
    ensures result == value * 3
{
    value + value
}

@id("p.linear.main")
fn main() -> i64
{
    0
}
"#;
    fs::write(root.join("linear.spx"), source).unwrap();
    let result = cli(&root, &["linear.spx", "--contract-verdict"]);
    let text = String::from_utf8(result.stdout).unwrap();
    for proved in ["double", "cancel"] {
        let line = format!("proved statically: p.linear.{proved} ensures[0]");
        assert!(text.contains(&line), "{text}");
    }
    for open in ["unbounded", "wrong"] {
        let line = format!("proved statically: p.linear.{open}");
        assert!(!text.contains(&line), "{text}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// #3071: a `main` that prints is run too, with the prints stepped over
/// after their operands, also when a line was printed before the stop. One
/// that ends normally gets no warning.
#[test]
fn a_main_that_prints_is_told_of_a_certain_stop() {
    const HEAD: &str = "module p.stops;\n\npermit { process.stdout.write }\n\n\
        @id(\"avg\") fn avg(total: i64, count: i64) -> i64 { total / count }\n";
    let root = fixture();
    let warnings = |main: &str| {
        fs::write(root.join("lint.spx"), format!("{HEAD}{main}\n")).unwrap();
        let result = cli(&root, &["lint.spx", "--json"]);
        assert!(result.status.success(), "{result:?}");
        let text = String::from_utf8(result.stdout).unwrap();
        let found: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &serde_json::Value| row["code"] == "SPX-S114")
            .collect();
        found
    };
    let found = warnings("@id(\"app.main\") fn main() -> i64 { println(avg(10, 0)); 0 }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0]["message"],
        "this operation stops the program: every run of `main` stops here in the call \
         `avg(10, 0)`: `10 / 0` divides by zero"
    );
    // The stop comes after a line was printed: the run still reaches it.
    let found = warnings(
        "@id(\"app.main\") fn main() -> i64 { println(\"start\"); let n = avg(10, 0); println(n); 0 }",
    );
    assert_eq!(found.len(), 1, "{found:?}");

    // A printing `main` that ends normally.
    let found = warnings(
        "@id(\"app.main\") fn main() -> i64 { println(avg(10, 2)); println(\"done\"); 0 }",
    );
    assert!(found.is_empty(), "{found:?}");
    fs::remove_dir_all(root).unwrap();
}
