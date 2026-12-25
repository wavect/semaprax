//! SPX-LINT011: a loop that copies one whole text in every pass.
use super::*;

fn module(body: &str) -> String {
    format!(
        "module app.copies;\n\n@id(\"copies.run\")\nfn run(view: borrow str) -> i64\n{{\n{body}\n}}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
    )
}

/// The findings as `(line, message, help)`, after an ordinary check.
fn copies(root: &Path, source: &str) -> Vec<(u64, String, String)> {
    let mut rows = lint_rows(root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{source}\n{summary}");
    rows.iter()
        .filter(|row| row["code"] == "SPX-LINT011")
        .map(|row| {
            assert_eq!(row["severity"], "warning");
            (
                row["location"]["line"].as_u64().unwrap(),
                row["message"].as_str().unwrap().to_owned(),
                row["help"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn lint_copies_name_the_text_and_the_statement_before_the_loop() {
    let root = fixture();
    for (body, line, operation, name) in [
        ("    let mut at = 0;\n    while at < 3 { at = string_find(view, \"a\", at) + 1; }\n    at", 7, "string_find", "view"),
        ("    let mut at = 0;\n    while string_find(view, \"a\", at) >= 0 { at += 1; }\n    at", 7, "string_find", "view"),
        ("    let mut n = 0;\n    for i in 0..3 { n += string_len(string_slice(view, i, i + 1)); }\n    n", 7, "string_slice", "view"),
        ("    let mut n = 0;\n    for i in 0..3 { n += string_len(string_slice(string_from_str(view), i, i + 1)); }\n    n", 7, "string_slice", "view"),
        ("    let words: Vec<string> = [\"ab\"]; let mut n = 0;\n    for word in words {\n        for i in 0..2 { n += string_len(string_slice(word, i, i + 1)); }\n    }\n    n", 8, "string_slice", "word"),
    ] {
        let found = copies(&root, &module(body));
        assert_eq!(
            found,
            [(
                line,
                format!("`{operation}` copies all of `{name}` in every pass of the loop"),
                format!("copy it once before the loop, `let text = string_from_str({name});`, and use `text` in the loop"),
            )],
            "{body}"
        );
    }
    let owner = copies(&root, &module("    let s = \"ab\"; let mut n = 0;\n    for i in 0..2 { n += string_len(string_slice(string_as_str(s), i, i + 1)); }\n    n"));
    assert_eq!(owner.len(), 1);
    assert_eq!(owner[0].2, "pass the `string` itself: `string_slice(s, …)`");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_copies_are_silent_where_a_pass_reads_a_new_text() {
    let root = fixture();
    for body in [
        // The copy made once, as the help says.
        "    let text = string_from_str(view); let mut at = 0;\n    while at < 3 { at = string_find(text, \"a\", at) + 1; }\n    at",
        // An item of the pass, and a bound evaluated once.
        "    let words: Vec<string> = [\"ab\"]; let mut n = 0;\n    for word in words { n += string_len(string_trim(word)); }\n    n",
        "    let mut n = 0;\n    for i in 0..string_len(string_trim(view)) { n += i; }\n    n",
        // Joined pieces, needles and functions that copy nothing.
        "    let mut out = \"\";\n    for i in 0..3 { out += view; }\n    string_len(out)",
        "    let text = \"abc\"; let mut n = 0;\n    for i in 0..3 { n += string_find(text, view, 0); }\n    n",
        "    let mut n = 0;\n    for i in 0..3 { n += string_len(view); if view == \"a\" { n += 1; } }\n    n",
        // Outside a loop.
        "    string_len(string_slice(view, 0, 1))",
    ] {
        assert_eq!(copies(&root, &module(body)), [], "{body}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_copies_reach_the_fatal_review_and_repair_routes() {
    let root = fixture();
    let source = module(
        "    let mut at = 0;\n    while at < 3 { at = string_find(view, \"a\", at) + 1; }\n    at",
    );
    fs::write(root.join("copies.spx"), &source).unwrap();
    let plain = cli(&root, &["copies.spx"]);
    assert!(plain.status.success() && plain.stderr.is_empty());
    let fatal = cli(&root, &["copies.spx", "--lint", "--fatal-warnings"]);
    assert_eq!(fatal.status.code(), Some(1));
    let lines = cli(&root, &["copies.spx", "--lint", "--review", "--lines"]);
    assert!(lines.status.success());
    let lines = String::from_utf8(lines.stdout).unwrap();
    assert!(lines.contains("repeated copy view"), "{lines}");
    let plan = lint_plan(&root, &source, 0);
    assert_eq!(plan["status"], "manual");
    assert_eq!(plan["manual"][0]["code"], "SPX-LINT011");
    assert_eq!(plan["manual"][0]["reason"], "requires_move");
    fs::remove_dir_all(root).unwrap();
}

/// SPX-LINT022: each copy the parser made for a text that is given away and
/// read again, with the cheaper parameter where a function of the file takes it.
#[test]
fn lint_copies_report_a_text_that_is_given_away_and_read_again() {
    let root = fixture();
    let source = "module app.kept;\n\n@id(\"kept.take\")\nfn take(text: string) -> i64\n{\n    string_len(text)\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    let name = \"bob\";\n    let first = take(name);\n    let kept = name;\n    first + take(name) + string_len(kept)\n}\n";
    let mut rows = lint_rows(&root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{summary}");
    let found: Vec<_> = rows
        .iter()
        .filter(|row| row["code"] == "SPX-LINT022")
        .map(|row| {
            (
                row["location"]["line"].as_u64().unwrap(),
                row["message"].as_str().unwrap().to_owned(),
                row["help"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let message = "`name` is copied here, because it is given away and read again later";
    assert_eq!(
        found,
        [
            (
                13,
                message.to_owned(),
                "if `take` only reads the text, declare `text: borrow str`: the call `take(name)` then lends the text and nothing is copied".to_owned(),
            ),
            (
                14,
                message.to_owned(),
                "the last use of `name` gives the text itself: give it away after the other reads, or keep the copy".to_owned(),
            ),
        ]
    );
}

/// SPX-LINT022 is for the copy the parser added: a line that prints copies
/// the name it is given in the same shape, and that copy is no finding. A
/// payload and a template take a text as a call does.
#[test]
fn lint_copies_leave_out_the_copy_of_a_line_that_prints() {
    let root = fixture();
    let source = "module app.printed;\n\n@id(\"printed.take\")\nfn take(text: string) -> i64\n{\n    string_len(text)\n}\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let name = \"bob\";\n    println(name);\n    println(\"{name}!\");\n    print(name);\n    let held: Option<string> = Some(name);\n    let label = string_format(\"<{name}>\");\n    let size = match held { Some(text) => string_len(text), None => 0, };\n    size + string_len(label) + take(name)\n}\n";
    let mut rows = lint_rows(&root, source);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{summary}");
    let lines: Vec<u64> = rows
        .iter()
        .filter(|row| row["code"] == "SPX-LINT022")
        .map(|row| row["location"]["line"].as_u64().unwrap())
        .collect();
    // The payload on line 17 and the template on line 18; no line that prints.
    assert_eq!(lines, [17, 18], "{rows:?}");
}
