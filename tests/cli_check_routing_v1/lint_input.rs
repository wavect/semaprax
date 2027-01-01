//! SPX-LINT013: input text that becomes a path, a host, a URL or a command.
use super::*;

const EFFECTS: &str = "process.args.read, process.environment.read, process.stdin.read, process.execute, process.stdout.write, fs.read, fs.write, network.connect, network.tls, network.listen, network.read, network.write, network.http";

/// `run` with the given body, followed by any other declarations.
fn module(body: &str, helpers: &str) -> String {
    format!(
        "module app.input;\npermit {{ {EFFECTS} }}\n\n@id(\"input.run\")\nfn run(show: bool) -> i64\n    uses {{ {EFFECTS} }} {{\n{body}\n    0\n}}\n{helpers}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"
    )
}

/// The messages of the findings, after an ordinary check.
fn found(root: &Path, source: &str) -> Vec<String> {
    let mut rows = lint_rows(root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{source}\n{summary}");
    rows.iter()
        .filter(|row| row["code"] == "SPX-LINT013")
        .map(|row| {
            assert_eq!(row["severity"], "warning");
            assert!(row["help"].as_str().unwrap().contains("check the text"));
            row["message"].as_str().unwrap().to_owned()
        })
        .collect()
}

const DATA: &str =
    "let fixed = \"x\"; let text = string_as_str(fixed); let data = str_as_bytes(text);";
const HOST: &str =
    "let name = \"example.test\"; let view = string_as_str(name); let host = str_as_bytes(view);";

#[test]
fn lint_input_names_every_source_at_every_destination() {
    let root = fixture();
    let sources = [
        ("arg_utf8", "let value = arg_utf8(0usize); let input = str_as_bytes(value);"),
        ("env_value_utf8", "let value = env_value_utf8(0usize); let input = str_as_bytes(value);"),
        ("env_name_utf8", "let value = env_name_utf8(0usize); let input = str_as_bytes(value);"),
        ("process_run", "let raw = process_run(0usize, data, 4usize, data, 1usize, 10usize, 8usize, 8usize); let input = bytes_as_slice(raw);"),
        ("stdin_stream_chunk", "let reader = stdin_stream_open(); let input = stdin_stream_chunk(reader);"),
        ("stdin_read", "let raw = stdin_read(); let input = bytes_as_slice(raw);"),
        ("file_read", "let raw = file_read(data, 1usize, 64usize); let input = bytes_as_slice(raw);"),
        ("file_list", "let raw = file_list(data, 1usize, 64usize); let input = bytes_as_slice(raw);"),
        ("file_list_checked", "let raw = file_list_checked(data, 1usize, 64usize); let input = bytes_as_slice(raw);"),
        ("net_recv", "let handle = net_connect(host, 80usize); let raw = net_recv(handle, 64usize); let input = bytes_as_slice(raw);"),
        ("https_get", "let raw = https_get(host, 64usize); let input = bytes_as_slice(raw);"),
        ("https_post", "let raw = https_post(host, data, 64usize); let input = bytes_as_slice(raw);"),
    ];
    let destinations = [
        (
            "file_read",
            "a file path",
            "file_read(input, 1usize, 8usize)",
        ),
        ("file_stat", "a file path", "file_stat(input, 1usize)"),
        (
            "file_list",
            "a file path",
            "file_list(input, 1usize, 8usize)",
        ),
        (
            "file_list_checked",
            "a file path",
            "file_list_checked(input, 1usize, 8usize)",
        ),
        (
            "file_create_dir",
            "a file path",
            "file_create_dir(input, 1usize)",
        ),
        ("file_remove", "a file path", "file_remove(input, 1usize)"),
        (
            "file_write_new",
            "a file path",
            "file_write_new(input, 1usize, data, 1usize)",
        ),
        (
            "file_write_atomic",
            "a file path",
            "file_write_atomic(input, 1usize, data, 1usize)",
        ),
        (
            "file_write_atomic_checked",
            "a file path",
            "file_write_atomic_checked(input, 1usize, data, 1usize)",
        ),
        ("net_connect", "a host", "net_connect(input, 80usize)"),
        (
            "net_tls_connect",
            "a host",
            "net_tls_connect(input, 443usize)",
        ),
        ("net_listen", "a host", "net_listen(input, 80usize)"),
        ("https_get", "a URL", "https_get(input, 8usize)"),
        ("https_post", "a URL", "https_post(input, data, 8usize)"),
        (
            "process_run",
            "a command argument",
            "process_run(0usize, input, 4usize, data, 1usize, 10usize, 8usize, 8usize)",
        ),
        (
            "process_run",
            "the input of a command",
            "process_run(0usize, data, 4usize, input, 1usize, 10usize, 8usize, 8usize)",
        ),
    ];
    for (read, take) in sources {
        for (operation, target, write) in destinations {
            let body = format!("{DATA} {HOST}\n    {take}\n    let done = {write};");
            let rows = found(&root, &module(&body, ""));
            assert_eq!(rows.len(), 1, "{read} {operation}: {rows:?}");
            assert!(
                rows[0].starts_with(&format!("text from `{read}` at "))
                    && rows[0].ends_with(&format!(" reaches {target} through `{operation}`")),
                "{read} {operation}: {rows:?}"
            );
        }
    }
    // Fixed text reaches every destination silently.
    for (_, _, write) in destinations {
        let body = format!("{DATA}\n    let input = data;\n    let done = {write};");
        assert_eq!(found(&root, &module(&body, "")), [""; 0], "{write}");
    }
    fs::remove_dir_all(root).unwrap();
}

const REMOVE: &str = "let done = file_remove(str_as_bytes(value), 1usize);";

#[test]
fn lint_input_is_silent_once_the_text_is_checked() {
    let root = fixture();
    let start = "let value = arg_utf8(0usize);";
    let allowed = "@id(\"input.allowed\") fn allowed(name: borrow str) -> bool { name == str\"a\" || name == str\"b\" }";
    for (body, helpers) in [
        (format!("if value == str\"a\" {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
        (format!("if value != str\"a\" {{ return 1; }};\n    {REMOVE}"), ""),
        (format!("if value == str\"a\" || value == str\"b\" {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
        (format!("if show && value == str\"a\" {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
        (format!("if !(value == str\"a\") {{ 0 }} else {{ {REMOVE} 0 }};"), ""),
        ("let owned = string_from_str(value);\n    match owned { \"a\" | \"b\" => { let view = string_as_str(owned); let done = file_remove(str_as_bytes(view), 1usize); 0 }, _ => 0, };".to_owned(), ""),
        (format!("if allowed(value) {{ {REMOVE} 0 }} else {{ 0 }};"), allowed),
        (format!("if !allowed(value) {{ return 1; }};\n    {REMOVE}"), allowed),
        (format!("match string_to_i64(string_from_str(value)) {{ Option::Some {{ value: number }} => {{ {REMOVE} 0 }}, Option::None {{}} => 0, }};"), ""),
        (format!("let mut known = set_new<string>(2usize);\n    known = set_insert<string>(known, \"a\");\n    if set_has<string>(known, string_from_str(value)) {{ {REMOVE} 0 }} else {{ 0 }};"), ""),
    ] {
        let source = module(&format!("{start}\n    {body}"), helpers);
        assert_eq!(found(&root, &source), [""; 0], "{body}");
    }
    // A number carries no text.
    let number = "let value = arg_utf8(0usize);\n    let number = match string_to_i64(string_from_str(value)) { Option::Some { value: found } => found, Option::None {} => 0, };\n    let name = string_from_i64(number); let view = string_as_str(name);\n    let done = file_remove(str_as_bytes(view), 1usize);";
    assert_eq!(found(&root, &module(number, "")), [""; 0]);
    // These say too little about the whole text, or check another path.
    for body in [
        format!("if str_starts_with(value, str\"a\") {{ {REMOVE} 0 }} else {{ 0 }};"),
        format!("if str_len_bytes(value) == 1 {{ {REMOVE} 0 }} else {{ 0 }};"),
        format!("if value == str\"a\" {{ 0 }} else {{ {REMOVE} 0 }};"),
        format!("if show || value == \"a\" {{ {REMOVE} 0 }} else {{ 0 }};"),
        format!("if value == str\"a\" {{ 0 }} else {{ 0 }};\n    {REMOVE}"),
    ] {
        let source = module(&format!("{start}\n    {body}"), "");
        assert_eq!(found(&root, &source).len(), 1, "{body}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// The lines of the findings, where `run`'s body starts at line 7.
fn lines(root: &Path, source: &str) -> Vec<u64> {
    let mut rows = lint_rows(root, source);
    rows.pop();
    rows.iter()
        .filter(|row| row["code"] == "SPX-LINT013")
        .map(|row| row["location"]["line"].as_u64().unwrap())
        .collect()
}

#[test]
fn lint_input_a_check_covers_only_where_it_holds() {
    let root = fixture();
    // One comparison, the same removal in both branches and after them.
    let body = format!("let value = arg_utf8(0usize);\n    if value == str\"a\" {{\n    {REMOVE}\n    0 }} else {{\n    {REMOVE}\n    0 }};\n    {REMOVE}");
    assert_eq!(lines(&root, &module(&body, "")), [11, 13]);
    // Checking one field of a record leaves the other one unchecked.
    let pair = "@id(\"input.pair\") record Pair { @id(\"input.pair.name\") name: string, @id(\"input.pair.other\") other: string }";
    let body = "let a = arg_utf8(0usize); let b = arg_utf8(1usize); let pair = Pair { name: string_from_str(a), other: string_from_str(b) };\n    if pair.name == \"a\" {\n    let first = string_as_str(pair.name); let one = file_remove(str_as_bytes(first), 1usize);\n    let second = string_as_str(pair.other); let two = file_remove(str_as_bytes(second), 1usize);\n    0 } else { 0 };";
    assert_eq!(lines(&root, &module(body, pair)), [10]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_input_follows_strings_and_functions_and_can_be_accepted() {
    let root = fixture();
    let joined = "let value = arg_utf8(0usize);\n    let name = \"dir/\" + string_from_str(value);\n    let part = string_slice(name, 0, 4);\n    let view = string_as_str(part);\n    let done = file_remove(str_as_bytes(view), 4usize);";
    assert_eq!(found(&root, &module(joined, "")).len(), 1);
    let helpers = "@id(\"input.drop\") fn discard(path: borrow str) -> usize uses { fs.write } { file_remove(str_as_bytes(path), 1usize) }\n@id(\"input.first\") fn first() -> string uses { process.args.read } { string_from_str(arg_utf8(0usize)) }";
    let through =
        "let name = first(); let view = string_as_str(name);\n    let done = discard(view);";
    let rows = found(&root, &module(through, helpers));
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(
        rows[0].contains("through `discard`, which leads to `file_remove` at "),
        "{rows:?}"
    );

    let write = format!("let value = arg_utf8(0usize);\n    {REMOVE}");
    let accepted = write.replace("let done", "@audit(\"the user names the file\") let done");
    let source = module(&accepted, "").replace(EFFECTS, "process.args.read, fs.write");
    assert_eq!(found(&root, &source), [""; 0]);
    fs::write(root.join("accepted.spx"), &source).unwrap();
    let fatal = cli(&root, &["accepted.spx", "--lint", "--fatal-warnings"]);
    assert!(fatal.status.success(), "{fatal:?}");
    let review = cli(&root, &["accepted.spx", "--lint", "--review", "--json"]);
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert!(
        review["accepted"]
            .to_string()
            .contains("the user names the file"),
        "{review}"
    );

    let source = module(&write, "");
    fs::write(root.join("open.spx"), &source).unwrap();
    let lines = cli(&root, &["open.spx", "--lint", "--review", "--lines"]);
    assert!(
        String::from_utf8_lossy(&lines.stdout).contains("input text arg_utf8 to file_remove"),
        "{lines:?}"
    );
    let plan = lint_plan(&root, &source, 0);
    assert_eq!(plan["manual"][0]["code"], "SPX-LINT013");
    assert_eq!(plan["manual"][0]["reason"], "requires_decision");
    fs::remove_dir_all(root).unwrap();
}
