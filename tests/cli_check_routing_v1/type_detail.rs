//! Type Detail v1: `check <file> --type-detail` writes the expectation chain
//! under each type mismatch, and every name suggestion carries a signature.
use super::*;
use serde_json::Value;

/// Seven type mismatches: a binding, an argument, two `if`s with unlike
/// branches, a condition, a `return` operand and a function value.
const MISMATCHES: &str = r#"module demo.detail;

@id("demo.scale")
fn scale(amount: i64, factor: f64) -> f64 {
    factor
}

@id("demo.pick")
fn pick(flag: bool, count: i64) -> i64 {
    let total: i64 = "abc";
    let ratio = scale(count, count);
    let again: bool = if flag { count } else { false };
    if count { return flag; } else { 0 };
    flag
}

@id("demo.branch")
fn branch(flag: bool) -> i64 {
    if flag { 1 } else { false }
}

@id("demo.main")
fn main() -> i64 {
    pick(true, 1) + branch(true)
}
"#;

/// Misspelled names beside the declarations they mean.
const NAMES: &str = r#"module demo.names;

@id("demo.size")
record Size {
    @id("demo.size.width")
    width: i64,
    @id("demo.size.height")
    height: i64,
}

@id("demo.total_of")
fn total_of(left: i64, right: i64) -> i64 {
    left + right
}

@id("demo.totem")
fn totem() -> i64 {
    0
}

@id("demo.first")
fn first<T>(value: T, fallback: T) -> T {
    fallback
}

@id("demo.main")
fn main() -> i64 {
    let size = Size { width: 1, height: 2 };
    let a = total(1, 2);
    let b = string_length("abc");
    let c = firs<i64>(1, 0);
    size.widht + a + b + c
}
"#;

/// Misspelled values beside the bindings they mean, and a misspelled case.
const VALUES: &str = r#"module demo.values;

@id("demo.shape")
variant Shape {
    @id("demo.shape.empty")
    Empty {},
    @id("demo.shape.square")
    Square {
        @id("demo.shape.square.side")
        side: i64,
    },
}

@id("demo.area")
fn area(shape: Shape, scale: i64) -> i64 {
    let margin: i64 = 2;
    let count = 3;
    let label = "side";
    let base = match shape {
        Shape::Sqare { side: s } => s,
        Shape::Empty {} => 0,
    };
    base + scal + margn + cuont + labl + zz
}

@id("demo.main")
fn main() -> i64 {
    area(Shape::Square { side: 2 }, 3)
}
"#;

fn tool(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The JSON rows of a failing `check`, one diagnostic a line.
fn rows(directory: &Path, arguments: &[&str]) -> Vec<Value> {
    let output = cli(directory, arguments);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{}", text(&output.stderr));
    text(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn help_at<'a>(rows: &'a [Value], code: &str, line: u64) -> &'a str {
    rows.iter()
        .find(|row| row["code"] == code && row["location"]["line"] == line)
        .unwrap_or_else(|| panic!("no {code} at line {line}: {rows:?}"))["help"]
        .as_str()
        .unwrap_or_else(|| panic!("{code} at line {line} carries no help: {rows:?}"))
}

#[test]
fn type_detail_lists_every_step_that_set_the_expected_type() {
    let root = fixture();
    fs::write(root.join("detail.spx"), MISMATCHES).unwrap();
    let rows = rows(&root, &["detail.spx", "--type-detail", "--json"]);
    assert_eq!(rows.len(), 7, "{rows:?}");

    let binding = help_at(&rows, "SPX-T232", 10);
    assert!(
        binding.starts_with(
            "expectation chain:\n    1. initializer of `let total: i64` at 10:9: expects `i64`\n\
             expected type: i64\n    binding count: i64 (value)\n    \
             function branch(flag: bool) -> i64\n    function pick(flag: bool, count: i64) -> i64\n    \
             built-in i64_from_i32(value: i32) -> i64\n"
        ),
        "{binding}"
    );
    assert!(
        binding.ends_with("\n    omitted: 0 bindings, 3 functions"),
        "{binding}"
    );

    let argument = help_at(&rows, "SPX-T205", 11);
    assert!(
        argument.starts_with("expectation chain:\n    1. argument 2 of `scale` at 11:"),
        "{argument}"
    );
    assert!(
        argument.ends_with(
            ", parameter `factor: f64` declared at 4:23: expects `f64`\nexpected type: f64\n    \
             function scale(amount: i64, factor: f64) -> f64\n    \
             built-in f64_from_i64(value: i64) -> f64"
        ),
        "{argument}"
    );

    let branches = help_at(&rows, "SPX-T211", 12);
    assert!(
        branches.starts_with(
            "expectation chain:\n    1. initializer of `let again: bool` at 12:9: expects `bool`\n\
             expected type: bool\n    binding flag: bool (value)\n    built-in str_contains("
        ),
        "{branches}"
    );

    let condition = help_at(&rows, "SPX-T210", 13);
    assert!(
        condition.starts_with(
            "expectation chain:\n    1. condition of `if` at 13:5: expects `bool`\n\
             expected type: bool\n    binding again: bool (value)\n    binding flag: bool (value)\n"
        ),
        "{condition}"
    );

    let returned = help_at(&rows, "SPX-T103", 13);
    assert!(
        returned.starts_with("expectation chain:\n    1. the value of `return` at 13:"),
        "{returned}"
    );
    assert!(
        returned.contains(
            ", in `pick` declared `-> i64` at 9:4: expects `i64`\nexpected type: i64\n    \
             binding count: i64 (value)\n    binding total: i64 (value)\n"
        ),
        "{returned}"
    );

    let function = help_at(&rows, "SPX-T103", 9);
    assert!(
        function.starts_with(
            "expectation chain:\n    1. the value of `pick`, declared `-> i64` at 9:4\n    \
             value: the last expression of the block, at 14:5\nexpected type: i64\n    \
             binding count: i64 (value)\n"
        ),
        "{function}"
    );

    // Two steps: the `if` is the value of the block, the block that of the function.
    let tail = help_at(&rows, "SPX-T211", 19);
    assert!(
        tail.starts_with(
            "expectation chain:\n    1. value of the block at 18:30\n    \
             2. the value of `branch`, declared `-> i64` at 18:4\nexpected type: i64\n    \
             function branch(flag: bool) -> i64\n"
        ),
        "{tail}"
    );
}

#[test]
fn type_detail_is_opt_in_and_keeps_the_ordinary_result() {
    let root = fixture();
    fs::write(root.join("detail.spx"), MISMATCHES).unwrap();
    let plain = rows(&root, &["detail.spx", "--json"]);
    assert_eq!(plain.len(), 7, "{plain:?}");
    let detailed = rows(&root, &["detail.spx", "--type-detail", "--json"]);
    for (plain, detailed) in plain.iter().zip(&detailed) {
        assert!(plain["help"].is_null(), "{plain}");
        for member in ["code", "severity", "message", "path", "location"] {
            assert_eq!(plain[member], detailed[member], "{member}");
        }
    }

    let human = cli(&root, &["detail.spx", "--type-detail"]);
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty(), "{human:?}");
    let shown = text(&human.stderr);
    assert!(
        shown.contains(
            "error[SPX-T210]: `if` condition must be bool at detail.spx:13:8\n  \
             help: expectation chain:\n    1. condition of `if` at 13:5: expects `bool`\n"
        ),
        "{shown}"
    );

    let accepted = "module demo.fine;\n\n@id(\"demo.main\")\nfn main() -> i64 {\n    0\n}\n";
    fs::write(root.join("fine.spx"), accepted).unwrap();
    for json in [false, true] {
        let mut ordinary = vec!["fine.spx"];
        let mut detail = vec!["fine.spx", "--type-detail"];
        if json {
            ordinary.push("--json");
            detail.push("--json");
        }
        let detail = cli(&root, &detail);
        assert_eq!(detail.status.code(), Some(0), "{detail:?}");
        same_result(&cli(&root, &ordinary), &detail);
    }

    for arguments in [
        &["detail.spx", "--type-detail", "--bogus"][..],
        &["detail.spx", "--type-detail", "--json", "more"][..],
        &[".", "--type-detail", "--json", "--lint"][..],
    ] {
        let refused = cli(&root, arguments);
        assert_eq!(refused.status.code(), Some(2), "{arguments:?}");
        let shown = text(&refused.stderr);
        assert!(
            shown.starts_with("check requires <file|project> --type-detail [--json]\n"),
            "{arguments:?}: {shown}"
        );
    }
}

#[test]
fn name_suggestion_carries_the_signature_and_ranks_a_prefix_first() {
    let root = fixture();
    fs::write(root.join("names.spx"), NAMES).unwrap();
    let rows = rows(&root, &["names.spx", "--json"]);
    // `total` is a prefix of `total_of`; `totem` is the nearer name by edits.
    assert_eq!(
        help_at(&rows, "SPX-T203", 29),
        "did you mean `total_of`?\n    function total_of(left: i64, right: i64) -> i64"
    );
    assert_eq!(
        help_at(&rows, "SPX-T203", 30),
        "did you mean `string_len`?\n    built-in string_len(s: string) -> i64"
    );
    assert_eq!(
        help_at(&rows, "SPX-T203", 31),
        "did you mean `first`?\n    function first<T>(value: T, fallback: T) -> T"
    );
    assert_eq!(
        help_at(&rows, "SPX-T214", 32),
        "did you mean the field `width`?\n    field width: i64"
    );
}

#[test]
fn name_suggestion_covers_the_other_modules_of_a_project() {
    let parent = fixture();
    let root = parent.canonicalize().unwrap().join("demo");
    let made = tool(&parent, &["new", root.to_str().unwrap()]);
    assert!(made.status.success(), "{made:?}");
    let app = root.join("src/app.spx");
    let source = fs::read_to_string(&app).unwrap();
    let import = "use function @id(\"demo.add\") from demo.core as add;\n";
    assert!(
        source.contains(import) && source.contains("add(19, 23)"),
        "{source}"
    );

    // A near name that only another module declares.
    let near = source
        .replace(import, "")
        .replace("add(19, 23)", "addd(19, 23)");
    fs::write(&app, near).unwrap();
    let output = tool(&root, &["check", "."]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let shown = text(&output.stderr);
    assert!(
        shown.contains(
            "error[SPX-T203]: unknown function `addd` at src/app.spx:6:5\n  \
             help: did you mean `add` in module `demo.core`? Import it directly after the `module` \
             line: `use function @id(\"demo.add\") from demo.core as add;`\n    \
             function add(left: i64, right: i64) -> i64\n"
        ),
        "{shown}"
    );

    // The exact name of another module's function carries its signature too.
    fs::write(&app, source.replace(import, "")).unwrap();
    let output = tool(&root, &["check", "."]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let shown = text(&output.stderr);
    assert!(
        shown.contains(
            "help: `add` is declared in module `demo.core`; import it directly after the `module` \
             line: `use function @id(\"demo.add\") from demo.core as add;`\n    \
             function add(left: i64, right: i64) -> i64\n"
        ),
        "{shown}"
    );
}

#[test]
fn name_suggestion_names_a_binding_for_an_unknown_value_and_the_fields_of_a_case() {
    let root = fixture();
    fs::write(root.join("values.spx"), VALUES).unwrap();
    let rows = rows(&root, &["values.spx", "--json"]);
    let value = |column: u64| {
        let row = rows
            .iter()
            .find(|row| row["code"] == "SPX-T202" && row["location"]["column"] == column)
            .unwrap_or_else(|| panic!("no unknown value at column {column}: {rows:?}"));
        row["help"].clone()
    };
    // A parameter, a declared `let`, and two `let`s whose literal shows the type.
    assert_eq!(
        value(12),
        "did you mean `scale`?\n    binding scale: i64 (value)"
    );
    assert_eq!(
        value(19),
        "did you mean `margin`?\n    binding margin: i64 (value)"
    );
    assert_eq!(
        value(27),
        "did you mean `count`?\n    binding count: i64 (value)"
    );
    assert_eq!(
        value(35),
        "did you mean `label`?\n    binding label: string (value)"
    );
    // A name of two bytes is not corrected.
    assert!(value(42).is_null(), "{rows:?}");
    assert_eq!(
        help_at(&rows, "SPX-M103", 20),
        "did you mean `Shape::Square { ... }`?\n    case Shape::Square { side: i64 }"
    );
}

/// In a Project the chain reaches the parameter of an imported function.
#[test]
fn type_detail_explains_a_mismatch_of_a_project() {
    let parent = fixture();
    let root = parent.canonicalize().unwrap().join("demo");
    let made = tool(&parent, &["new", root.to_str().unwrap()]);
    assert!(made.status.success(), "{made:?}");
    let ordinary = tool(&root, &["check", "."]);
    let detailed = tool(&root, &["check", ".", "--type-detail"]);
    assert!(ordinary.status.success(), "{ordinary:?}");
    same_result(&ordinary, &detailed);

    let app = root.join("src/app.spx");
    let source = fs::read_to_string(&app).unwrap();
    assert!(source.contains("add(19, 23)"), "{source}");
    fs::write(&app, source.replace("add(19, 23)", "add(19, true)")).unwrap();
    let ordinary = text(&tool(&root, &["check", "."]).stderr);
    assert!(ordinary.contains("error[SPX-T205]"), "{ordinary}");
    assert!(!ordinary.contains("expectation chain"), "{ordinary}");
    for path in [".", "semaprax.toml"] {
        let output = tool(&root, &["check", path, "--type-detail"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let shown = text(&output.stderr);
        assert!(
            shown.contains(
                "expectation chain:\n    1. argument 2 of `add` at 7:5, parameter `right: i64` \
                 of `@id(\"demo.add\")`: expects `i64`\nexpected type: i64\n    \
                 function add(left: i64, right: i64) -> i64\n"
            ),
            "{shown}"
        );
    }
    let json = tool(&root, &["check", ".", "--type-detail", "--json"]);
    let row: Value = serde_json::from_str(text(&json.stdout).lines().next().unwrap()).unwrap();
    assert_eq!(row["code"], "SPX-T205");
    let help = row["help"].as_str().unwrap();
    assert!(help.contains("expectation chain:\n"), "{help}");
}
