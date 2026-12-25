//! SPX-LINT010: flows of environment text to an output, also through calls.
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
    let kind = if read == "env_name_utf8" {
        "name"
    } else {
        "value"
    };
    (
        line,
        format!("environment {kind} from `{read}` at {at} reaches {target} through `{sink}`"),
    )
}

/// `module` with more functions, which start on line 11.
fn with_functions(functions: &str, body: &str) -> String {
    let main = "@id(\"app.main\")";
    let source = module(body).replace(main, &format!("{functions}\n{main}"));
    let line = body.lines().count() + 9;
    assert!(source.lines().nth(line - 1).unwrap().starts_with("@id"));
    source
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
    // docs/LINT-V1.md states this gap: silence is no proof.
    let vector = module("    let value = env_value_utf8(0usize);\n    let mut items = vec_with_capacity<string>(1usize);\n    items = vec_push<string>(items, string_from_str(value));\n    let first = vec_str_at(items, 0usize); println(first);");
    assert_eq!(flows(&root, &vector), []);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_reaches_the_fatal_review_and_repair_routes() {
    let root = fixture();
    let source =
        module("    let value = env_value_utf8(0usize);\n    stdout_write(str_as_bytes(value));")
            .replace(EFFECTS, "process.environment.read, process.stdout.write");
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

#[test]
fn lint_flow_follows_text_through_functions_of_the_module() {
    let root = fixture();
    let shout = "    uses { process.stdout.write } { stdout_write(str_as_bytes(text)) }";
    let log = format!("@id(\"flow.log\") fn log(show: bool, text: borrow str) -> usize\n{shout}");
    let through = |line, read: (&str, &str), callee: &str, at: &str| {
        let sink = format!("{callee}`, which leads to `stdout_write` at {at}");
        let (line, mut text) = found(line, read.0, read.1, "standard output", &sink);
        text.pop();
        vec![(line, text)]
    };
    let direct = |line, at| {
        vec![found(
            line,
            "env_value_utf8",
            at,
            "standard output",
            "stdout_write",
        )]
    };
    let value = ("env_value_utf8", "7:17");
    let read = "    let value = env_value_utf8(0usize);";
    let secret = "@id(\"flow.secret\") fn secret() -> string\n    uses { process.environment.read } { let raw = env_value_utf8(0usize); string_from_str(raw) }";
    for (functions, body, expected) in [
        // The helper writes its argument: the call is the finding.
        (log.clone(), format!("{read}\n    log(show, value);"), through(8, value, "log", "12:37")),
        (log.clone(), "    let name = env_name_utf8(0usize);\n    log(show, name);".into(), through(8, ("env_name_utf8", "7:16"), "log", "12:37")),
        // Through a second helper, declared before the one it calls.
        (
            format!("@id(\"flow.outer\") fn outer(text: borrow str) -> usize\n    uses {{ process.stdout.write }} {{ log(true, text) }}\n{log}"),
            format!("{read}\n    outer(value);"),
            through(8, value, "outer", "14:37"),
        ),
        // The result contains an argument, or text the helper read itself.
        ("@id(\"flow.copy\") fn copy(text: borrow str) -> string { string_from_str(text) }".into(), format!("{read}\n    let line = copy(value);\n    println(line);"), direct(9, "7:17")),
        (secret.into(), "    let line = secret();\n    println(line);".into(), direct(8, "12:51")),
        // Returned early, and inside an `Option`.
        ("@id(\"flow.early\") fn early(show: bool, text: borrow str) -> string { if show { return string_from_str(text); }; \"hidden\" }".into(), format!("{read}\n    let line = early(show, value);\n    println(line);"), direct(9, "7:17")),
("@id(\"flow.find\") fn find(show: bool, text: borrow str) -> Option<string> { if show { Option::Some { value: string_from_str(text) } } else { Option::None {} } }".into(), format!("{read}\n    let line = match own find(show, value) {{ Option::Some {{ value: got }} => {{ let view = string_as_str(got); let count = stdout_write(str_as_bytes(view)); 1 }}, Option::None {{}} => 0, }};"), direct(8, "7:17")),
        // Recursion ends and keeps what the cycle carries.
        (
            "@id(\"flow.ping\") fn ping(n: i64, text: string) -> string { if n < 1 { text } else { pong(n - 1, text) } }\n@id(\"flow.pong\") fn pong(n: i64, text: string) -> string { ping(n, text) }".into(),
            format!("{read}\n    let line = pong(3, string_from_str(value));\n    println(line);"),
            direct(9, "7:17"),
        ),
        // A generic function is followed through its concrete instance.
        ("@id(\"flow.keep\") fn keep<T>(marker: T, text: string) -> string { text }".into(), format!("{read}\n    let line: string = keep<i64>(1, string_from_str(value));\n    println(line);"), direct(9, "7:17")),
    ] {
        let source = with_functions(&functions, &body);
        let rows = flows(&root, &source);
        assert_eq!(rows, expected, "{source}");
        assert_eq!(rows, flows(&root, &source));
    }
    // Only the argument that is written or returned counts.
    for (functions, body) in [
        (log.clone(), format!("{read}\n    let fixed = \"x\"; let text = string_as_str(fixed);\n    log(str_is_empty(value), text);")),
        ("@id(\"flow.second\") fn second(left: string, right: string) -> string { right }".into(), format!("{read}\n    println(second(string_from_str(value), \"fixed\"));")),
        ("@id(\"flow.size\") fn size(text: borrow str) -> i64 { str_len_bytes(text) }".into(), format!("{read}\n    println(string_from_i64(size(value)));")),
        ("@id(\"flow.set\") fn set() -> bool\n    uses { process.environment.read } { let raw = env_value_utf8(0usize); str_is_empty(raw) }".into(), "    let line: string = if set() { \"no\" } else { \"yes\" };\n    println(line);".into()),
        ("@id(\"flow.spin\") fn spin(n: i64, text: string) -> string { if n < 1 { \"end\" } else { spin(n - 1, text) } }".into(), format!("{read}\n    println(spin(3, string_from_str(value)));")),
    ] {
        let source = with_functions(&functions, &body);
        assert_eq!(flows(&root, &source), [], "{source}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_accepts_an_output_with_a_reason() {
    let root = fixture();
    let reason = "the \\\"prefix\\\" setting is public";
    let helper = "@id(\"flow.log\") fn log(text: borrow str) -> usize\n    uses { process.stdout.write } { stdout_write(str_as_bytes(text)) }";
    for write in [
        "println(text);",
        "let written = stdout_write(str_as_bytes(value));",
        "log(value);",
    ] {
        let text = if write.contains("(text)") {
            " let text: string = string_from_str(value);"
        } else {
            ""
        };
        let body = format!("    let value = env_value_utf8(0usize);{text}\n    {write}");
        let plain = with_functions(helper, &body)
            .replace(EFFECTS, "process.environment.read, process.stdout.write");
        assert_eq!(flows(&root, &plain).len(), 1, "{write}");
        let accepted = plain.replace(write, &format!("@audit(\"{reason}\") {write}"));
        assert_eq!(flows(&root, &accepted), [], "{accepted}");

        // The reason survives formatting and is in the graph.
        let before = semaprax::parse(&plain, Path::new("lint.spx")).unwrap();
        let after = semaprax::parse(&accepted, Path::new("lint.spx")).unwrap();
        let canonical = semaprax::format::canonical(&after);
        assert!(
            canonical.contains(&format!("    @audit(\"{reason}\") ")),
            "{canonical}"
        );
        let again = semaprax::parse(&canonical, Path::new("lint.spx")).unwrap();
        assert_eq!(semaprax::format::canonical(&again), canonical);
        assert_eq!(flows(&root, &canonical), [], "{canonical}");
        let graph = |program| semaprax::graph::to_json(program).unwrap();
        assert_eq!(graph(&after), graph(&again));
        let row: serde_json::Value = serde_json::from_str(&graph(&after)).unwrap();
        assert_eq!(row["audited_calls"]["authority"], "none");
        let call = &row["audited_calls"]["calls"][0];
        assert_eq!(call["function"], "flow.run");
        assert_eq!(call["reason"], reason.replace('\\', ""));
        assert!(!graph(&before).contains("audited_calls"));

        // Every route that hides the finding shows the reason instead.
        fs::write(root.join("flow.spx"), &accepted).unwrap();
        let fatal = cli(&root, &["flow.spx", "--lint", "--fatal-warnings"]);
        assert!(fatal.status.success(), "{fatal:?}");
        let review = cli(&root, &["flow.spx", "--lint", "--review", "--json"]);
        let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
        assert!(review["counts"].get("SPX-LINT010").is_none());
        let row = &review["accepted"][0];
        assert_eq!(row["function"], "flow.run");
        assert_eq!(row["subject"], "env_value_utf8 to stdout_write");
        assert_eq!(row["reason"], reason.replace('\\', ""));
        assert_eq!(row["line"], 8);
        let lines = cli(&root, &["flow.spx", "--lint", "--review", "--lines"]);
        let lines = String::from_utf8(lines.stdout).unwrap();
        assert!(lines.contains(&format!(
            "accepted env_value_utf8 to stdout_write \"{reason}\""
        )));
        let plan = lint_plan(&root, &accepted, 0);
        assert_eq!(plan["status"], "clean");
        assert_eq!(plan["accepted"], review["accepted"]);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_acceptance_covers_one_call_and_grants_nothing() {
    let root = fixture();
    let read = "    let value = env_value_utf8(0usize); let bytes = str_as_bytes(value);\n";
    // Another write keeps its finding, and an accepted helper body does not
    // accept what its callers pass.
    let two = module(&format!(
        "{read}    @audit(\"shown\") stdout_append(bytes);\n    stdout_append(bytes);"
    ));
    assert_eq!(flows(&root, &two).len(), 1);
    assert_eq!(flows(&root, &two)[0].0, 9);
    let helper = with_functions(
        "@id(\"flow.log\") fn log(text: borrow str) -> usize\n    uses { process.stdout.write } { @audit(\"shown\") let count = stdout_write(str_as_bytes(text)); count }",
        &format!("{read}    log(value);"),
    );
    assert_eq!(flows(&root, &helper).len(), 1);
    let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert!(review["accepted"][0]["subject"].is_null());
    // In a loop `fmt` writes `println` as a block; the reason stays valid.
    let looped = "module app.looped;\npermit { process.stdout.write }\n@id(\"app.main\") fn main() -> i64\n    uses { process.stdout.write } { for i in 0..2 { @audit(\"shown\") println(\"a\"); 0 } 0 }\n";
    let parsed = |text: &str| semaprax::parse(text, Path::new("loop.spx")).unwrap();
    let graph = |text: &str| semaprax::graph::to_json(&parsed(text)).unwrap();
    let canonical = semaprax::format::canonical(&parsed(looped));
    assert!(canonical.contains("@audit(\"shown\") {"), "{canonical}");
    assert_eq!(semaprax::format::canonical(&parsed(&canonical)), canonical);
    assert_eq!(graph(looped), graph(&canonical));
    assert!(graph(looped).contains("\"reason\":\"shown\""));
    // Checked meaning and generated code are the same without the reason.
    let plain = looped.replace("@audit(\"shown\") ", "");
    assert_ne!(plain, looped);
    let c = |text: &str| semaprax::codegen::emit_c_with_source_command(&parsed(text)).unwrap();
    assert_eq!(c(looped), c(&plain));
    let pure = "module app.pure;\n@id(\"app.one\") fn one() -> i64 { 1 }\n@id(\"app.main\") fn main() -> i64 { @audit(\"shown\") one(); 0 }\n";
    let wasm = |text: &str| semaprax::wasm::emit_module(&parsed(text)).unwrap();
    assert_eq!(wasm(pure), wasm(&pure.replace("@audit(\"shown\") ", "")));
    // No permit comes from a reason. The permit taken away is not the one
    // of the accepted write: the parser writes an output permit that a file
    // leaves out (#3029), with or without a reason.
    let denied = two.replacen("process.environment.read, ", "", 1);
    assert_ne!(denied, two);
    let program = semaprax::parse(&denied, Path::new("denied.spx")).unwrap();
    assert!(semaprax::hir::resolve(&program).is_err());
    for (statement, message) in [
        ("@audit(\"\") stdout_write(bytes);", "non-empty"),
        ("@audit(\"  \") stdout_write(bytes);", "not only spaces"),
        ("@audit(\"shown\") 1 + 2;", "exactly one call"),
        ("@audit(\"shown\") let count = 1;", "exactly one call"),
        ("@audit(\"shown\") stdout_write(bytes)", "ends with `;`"),
    ] {
        let source = module(&format!("{read}    {statement}"));
        let error = semaprax::parse(&source, Path::new("bad.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-N103", "{statement}");
        assert!(error.message.contains(message), "{}", error.message);
    }
    fs::remove_dir_all(root).unwrap();
}

const RECORDS: &str = r#"module app.records;
permit { process.environment.read, process.stdout.write }

@id("app.entry")
record Entry {
    @id("app.entry.label")
    label: string,
    @id("app.entry.value")
    value: string,
}

@id("app.outer")
record Outer {
    @id("app.outer.entry")
    entry: Entry,
    @id("app.outer.count")
    count: i64,
}

@id("app.pair")
record Pair {
    @id("app.pair.first")
    first: u8,
    @id("app.pair.second")
    second: u8,
}

@id("app.show")
fn show(text: borrow str) -> usize
    uses { process.stdout.write }
{
    stdout_write(str_as_bytes(text))
}

@id("app.read")
fn read() -> Entry
    uses { process.environment.read }
{
    let secret = env_value_utf8(0usize);
    Entry { label: "fixed", value: string_from_str(secret) }
}

@id("app.swap")
fn swap(entry: own Entry) -> Entry
{
    match own entry { Entry { label, value } => Entry { label: value, value: label }, }
}

@id("app.show-value")
fn show_value(entry: borrow Entry) -> usize
    uses { process.stdout.write }
{
    match borrow entry { Entry { label, value } => show(string_as_str(value)), }
}

@id("app.one")
fn one() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let entry = read();
    show_value(entry)
}

@id("app.two")
fn two() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let entry = swap(read());
    show_value(entry)
}

@id("app.three")
fn three() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let entry = swap(read());
    match own entry { Entry { label, value } => show(string_as_str(label)), }
}

@id("app.nested")
fn nested(which: bool) -> usize
    uses { process.environment.read, process.stdout.write }
{
    let outer = Outer { entry: read(), count: 1 };
    match own outer { Outer { entry: Entry { label, value }, count } => if which { show(string_as_str(label)) } else { show(string_as_str(value)) }, }
}

@id("app.count")
fn count() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let outer = Outer { entry: read(), count: 1 };
    let text = string_from_i64(outer.count);
    show(string_as_str(text))
}

@id("app.clear")
fn clear(pair: Pair) -> Pair
{
    let mut next = pair;
    next.first = 65u8;
    next
}

@id("app.cleared_first")
fn cleared_first() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let secret = env_value_utf8(0usize);
    let byte = match str_byte_at(secret, 0usize) { Option::Some { value } => value, Option::None {} => 0u8, };
    let pair = clear(Pair { first: byte, second: byte });
    let text = string_from_i64(i64_from_u8(pair.first));
    show(string_as_str(text))
}

@id("app.cleared_second")
fn cleared_second() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let secret = env_value_utf8(0usize);
    let byte = match str_byte_at(secret, 0usize) { Option::Some { value } => value, Option::None {} => 0u8, };
    let pair = clear(Pair { first: byte, second: byte });
    let text = string_from_i64(i64_from_u8(pair.second));
    show(string_as_str(text))
}

@id("app.updated_first")
fn updated_first() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let secret = env_value_utf8(0usize);
    let byte = match str_byte_at(secret, 0usize) { Option::Some { value } => value, Option::None {} => 0u8, };
    let pair = Pair { first: byte, second: byte } with { second: 65u8 };
    let text = string_from_i64(i64_from_u8(pair.first));
    show(string_as_str(text))
}

@id("app.updated_second")
fn updated_second() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let secret = env_value_utf8(0usize);
    let byte = match str_byte_at(secret, 0usize) { Option::Some { value } => value, Option::None {} => 0u8, };
    let pair = Pair { first: byte, second: byte } with { second: 65u8 };
    let text = string_from_i64(i64_from_u8(pair.second));
    show(string_as_str(text))
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

#[test]
fn lint_flow_follows_each_record_field_alone() {
    let root = fixture();
    let found = flows(&root, RECORDS);
    // The function around each finding, and the sink's text on its line.
    let lines: Vec<_> = RECORDS.lines().collect();
    let places: Vec<_> = found
        .iter()
        .map(|(line, message)| {
            let line = *line as usize;
            let owner = lines[..line].iter().rfind(|text| text.starts_with("fn "));
            assert!(message.contains("environment value from `env_value_utf8`"));
            assert!(message.contains("which leads to `stdout_write` at"));
            owner.unwrap()[3..].split('(').next().unwrap()
        })
        .collect();
    // `two` passes the swapped record, `count` and the replaced fields hold no
    // environment text, and `nested` reports one of its two branches.
    assert_eq!(
        places,
        ["one", "three", "nested", "cleared_second", "updated_first"],
        "{found:?}"
    );
    let nested = found
        .iter()
        .find(|(line, _)| lines[*line as usize - 1].contains("Outer {"));
    assert!(nested.is_some());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_flow_follows_constructed_variants_and_propagated_errors() {
    let root = fixture();
    let source = r#"module app.variants;
permit { process.environment.read, process.stdout.write }

@id("app.fetch")
fn fetch(failed: bool) -> Result<string, string>
    uses { process.environment.read }
{
    let secret = env_value_utf8(0usize);
    if failed { Result::Err { error: string_from_str(secret) } } else { Result::Ok { value: "fixed" } }
}

@id("app.pass")
fn pass() -> Result<string, string>
    uses { process.environment.read }
{
    let text = fetch(true)?;
    Result::Ok { value: text }
}

@id("app.show")
fn show() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let outcome = pass();
    match own outcome {
        Result::Ok { value } => stdout_write(str_as_bytes(string_as_str(value))),
        Result::Err { error } => stdout_write(str_as_bytes(string_as_str(error))),
    }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let found = flows(&root, source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(source
        .lines()
        .nth(found[0].0 as usize - 1)
        .unwrap()
        .contains("Err"));
    fs::remove_dir_all(root).unwrap();
}
