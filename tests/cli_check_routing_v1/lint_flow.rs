//! SPX-LINT010: direct flows of environment text to an output.
use super::*;

const EFFECTS: &str = "process.environment.read, process.stdout.write, process.stderr.write, fs.write, network.connect, network.write, network.http";

/// One function whose first body line is line 7 of the module.
fn module(body: &str) -> String {
    format!(
        "module app.flow;\npermit {{ {EFFECTS} }}\n\n@id(\"flow.run\")\nfn run(show: bool) -> i64\n    uses {{ {EFFECTS} }} {{\n{body}\n    0\n}}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    )
}

/// The flow findings as `(sink line, message)`, after an ordinary check.
fn flows(root: &Path, source: &str) -> Vec<(u64, String)> {
    let mut rows = lint_rows(root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{source}\n{summary}");
    rows.iter()
        .filter(|row| row["code"] == "SPX-LINT010")
        .map(|row| {
            assert_eq!(row["severity"], "warning");
            assert!(row["help"].as_str().unwrap().contains("secrets"));
            (
                row["location"]["line"].as_u64().unwrap(),
                row["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn found(line: u64, read: &str, at: &str, target: &str, sink: &str) -> (u64, String) {
    (
        line,
        format!("text from `{read}` at {at} reaches {target} through `{sink}`"),
    )
}

#[test]
fn lint_flow_names_the_read_and_every_kind_of_output() {
    let root = fixture();
    let read =
        |name: &str| format!("    let value = {name}(0usize); let bytes = str_as_bytes(value);");
    let handle = "let host = \"example.test\"; let fixed = string_as_str(host); let target = str_as_bytes(fixed);";
    for (write, target, sink) in [
        ("stdout_write(bytes)", "standard output", "stdout_write"),
        ("stdout_append(bytes)", "standard output", "stdout_append"),
        ("stderr_write(bytes)", "standard error", "stderr_write"),
        ("stderr_append(bytes)", "standard error", "stderr_append"),
        (
            "net_send(net_connect(target, 80usize), bytes)",
            "the network",
            "net_send",
        ),
        (
            "https_post(target, bytes, 1usize)",
            "the network",
            "https_post",
        ),
        (
            "file_write_new(target, 5usize, bytes, 1usize)",
            "a file",
            "file_write_new",
        ),
        (
            "file_write_atomic(target, 5usize, bytes, 1usize)",
            "a file",
            "file_write_atomic",
        ),
        (
            "file_write_atomic_checked(target, 5usize, bytes, 1usize)",
            "a file",
            "file_write_atomic_checked",
        ),
    ] {
        for name in ["env_value_utf8", "env_name_utf8"] {
            let source = module(&format!(
                "{}\n    {handle}\n    let done = {write};",
                read(name)
            ));
            assert_eq!(
                flows(&root, &source),
                [found(9, name, "7:17", target, sink)],
                "{write}"
            );
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_follows_text_through_one_function() {
    let root = fixture();
    let out = |line, at| {
        vec![found(
            line,
            "env_value_utf8",
            at,
            "standard output",
            "stdout_write",
        )]
    };
    for (body, expected) in [
        // Joins, both operand orders, and `+=`.
        ("    let value = env_value_utf8(0usize);\n    let mut line = \"token \";\n    line += string_from_str(value);\n    println(line);", out(10, "7:17")),
        ("    let value = env_value_utf8(0usize); let owned = string_from_str(value);\n    println(\"a \" + owned + \" b\");", out(8, "7:17")),
        // Formatting, slices and trimmed copies.
        ("    let value = env_value_utf8(0usize); let owned = string_from_str(value);\n    let line = string_format(\"token {}\", owned);\n    println(line);", out(9, "7:17")),
        ("    let value = env_value_utf8(0usize); let owned = string_from_str(value);\n    let line = string_trim(string_slice(owned, 0, 4));\n    println(line);", out(9, "7:17")),
        // Byte views, copies and ranges.
        ("    let value = env_value_utf8(0usize);\n    let bytes = str_as_bytes(value);\n    let part = byte_range(bytes, 0usize, 1usize);\n    let copy = bytes_copy(part);\n    stdout_write(bytes_as_slice(copy));", out(11, "7:17")),
        // One byte out of the value.
        ("    let value = env_value_utf8(0usize);\n    let byte = match str_byte_at(value, 0usize) { Option::Some { value: found } => found, Option::None {} => 0u8, };\n    println(string_from_char(char_from_u8(byte)));", out(9, "7:17")),
        // Results of `if` and `match`, and assignment in one branch.
        ("    let value = env_value_utf8(0usize);\n    let line: string = if show { string_from_str(value) } else { \"hidden\" };\n    println(line);", out(9, "7:17")),
        ("    let value = env_value_utf8(0usize);\n    let line: string = match show { true => string_from_str(value), _ => \"hidden\", };\n    println(line);", out(9, "7:17")),
        ("    let value = env_value_utf8(0usize);\n    let mut line = \"hidden\";\n    if show { line = string_from_str(value); 0 } else { 0 };\n    println(line);", out(10, "7:17")),
        // A read later in a loop body reaches a write at its start.
        ("    let value = env_value_utf8(0usize);\n    let mut last = '-';\n    for i in 0..2 {\n        let line = string_from_char(last); let view = string_as_str(line); let bytes = str_as_bytes(view); stdout_append(bytes);\n        last = str_char_at(value, 0usize);\n        0\n    }", vec![found(10, "env_value_utf8", "7:17", "standard output", "stdout_append")]),
    ] {
        assert_eq!(flows(&root, &module(body)), expected, "{body}");
    }
    let two = module("    let x = env_value_utf8(0usize); let a = string_from_str(x);\n    let y = env_value_utf8(1usize); let b = string_from_str(y);\n    println(a + b);");
    let rows = flows(&root, &two);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].1.contains("at 7:13"), "{rows:?}");
    assert!(rows[0].1.ends_with("`stdout_write` (and 1 more)"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_is_silent_for_checks_replaced_values_and_documented_gaps() {
    let root = fixture();
    for body in [
        // Lengths, comparisons and searches do not contain the value.
        "    let value = env_value_utf8(0usize);\n    println(string_from_i64(str_len_bytes(value)));",
        "    let value = env_value_utf8(0usize); let owned = string_from_str(value);\n    println(string_from_i64(string_len(owned)));",
        "    let value = env_value_utf8(0usize);\n    if str_is_empty(value) { println(\"missing\"); 0 } else { println(\"set\"); 0 };",
        "    let value = env_value_utf8(0usize); let owned = string_from_str(value);\n    let line: string = if owned == \"debug\" { \"on\" } else { \"off\" };\n    println(line);",
        "    println(string_from_usize(env_len()));",
        // The name is written, the value is only read.
        "    let value = env_value_utf8(0usize);\n    let line = \"HOME has \" + string_from_i64(str_len_bytes(value));\n    println(line);",
        // The environment value was replaced, or its branch left the function.
        "    let value = env_value_utf8(0usize); let mut line = string_from_str(value);\n    line = \"fixed\";\n    println(line);",
        "    let mut line = \"fixed\";\n    let value = env_value_utf8(0usize);\n    if show { line = string_from_str(value); return string_len(line); };\n    println(line);",
        // A path or host is a destination, not written data.
        "    let path = env_value_utf8(0usize);\n    let text = \"x\"; let data = string_as_str(text);\n    file_write_new(str_as_bytes(path), 1usize, str_as_bytes(data), 1usize);",
        "    let host = env_value_utf8(0usize);\n    let handle = net_connect(str_as_bytes(host), 80usize);\n    let text = \"ping\"; let data = string_as_str(text);\n    net_send(handle, str_as_bytes(data));",
    ] {
        assert_eq!(flows(&root, &module(body)), [], "{body}");
    }
    // docs/LINT-V1.md states these gaps: silence is no proof.
    let helper = module("    let value = env_value_utf8(0usize);\n    let line: string = copy(value);\n    println(line);").replace(
        "@id(\"app.main\")",
        "@id(\"flow.copy\") fn copy(text: borrow str) -> string { string_from_str(text) }\n@id(\"app.main\")",
    );
    assert_eq!(flows(&root, &helper), []);
    let vector = module("    let value = env_value_utf8(0usize);\n    let mut items = vec_with_capacity<string>(1usize);\n    items = vec_push<string>(items, string_from_str(value));\n    let first = vec_str_at(items, 0usize); println(first);");
    assert_eq!(flows(&root, &vector), []);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_reaches_the_fatal_review_and_repair_routes() {
    let root = fixture();
    let source =
        module("    let value = env_value_utf8(0usize);\n    stdout_write(str_as_bytes(value));");
    fs::write(root.join("flow.spx"), &source).unwrap();
    let plain = cli(&root, &["flow.spx"]);
    assert!(plain.status.success() && plain.stderr.is_empty());
    let fatal = cli(&root, &["flow.spx", "--lint", "--fatal-warnings"]);
    assert_eq!(fatal.status.code(), Some(1));
    let lines = cli(&root, &["flow.spx", "--lint", "--review", "--lines"]);
    assert!(lines.status.success());
    let lines = String::from_utf8(lines.stdout).unwrap();
    assert!(
        lines.contains("environment text env_value_utf8 to stdout_write"),
        "{lines}"
    );
    let plan = lint_plan(&root, &source, 0);
    assert_eq!(plan["status"], "manual");
    assert_eq!(plan["manual"][0]["code"], "SPX-LINT010");
    assert_eq!(plan["manual"][0]["reason"], "requires_decision");
    fs::remove_dir_all(root).unwrap();
}
