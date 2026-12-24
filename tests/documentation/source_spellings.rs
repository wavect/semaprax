//! Each shorthand in `docs/SOURCE-SPELLINGS-V1.md` parses to the form the page
//! lists, which verifies and is already canonical. `fmt` prints that form but
//! for `println`, `eprintln` and the provided functions, which it keeps short.

use std::path::Path;

use semaprax::{format, parse, verify};

const PAGE: &str = "docs/SOURCE-SPELLINGS-V1.md";

const HEAD: &str = r#"module app.spellings;
permit { process.stdout.write }

@id("app.counter")
class Counter {
    @id("app.counter.value")
    value: i64,
}

@id("app.apply")
fn apply(f: fn(i64) -> i64, value: i64) -> i64
{
    f(value)
}
"#;

/// The names that the page's function body rows may use.
const LOCALS: &str = r#"
    let n = 7;
    let mut x = 6;
    let u = 3usize;
    let name = "Ada";
    let mut s = "abc";
    let base = "base";
    let t = string_as_str(base);
    let mut v: Vec<i64> = vec_of<i64>(1, 2);
    let names: Vec<string> = vec_of<string>("a");
    let mut m = map_new<string, i64>(4usize);
    let pair: (i64, i64) = (1, 2);
    let o: Option<i64> = Option<i64>::None {};
"#;

fn module(declarations: &str, statements: &str) -> String {
    format!(
        "{HEAD}{declarations}\n@id(\"app.main\")\nfn main() -> i64\n    \
         uses {{ process.stdout.write }}\n{{{LOCALS}    {statements}\n    0\n}}\n"
    )
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cell(text: &str) -> String {
    text.trim().trim_matches('`').replace("\\|", "|")
}

/// A page that defines a shorthand says so in its name or its status paragraph.
fn is_syntax_page(name: &str, text: &str) -> bool {
    let status = text
        .split_once("\nStatus:")
        .and_then(|(_, rest)| rest.split("\n\n").next())
        .unwrap_or_default();
    ["-SUGAR-V1.md", "-SYNTAX-V1.md", "-SHORTHAND-V1.md"]
        .iter()
        .any(|suffix| name.ends_with(suffix))
        || status.contains("parse-level")
        || status.contains("token-level")
}

#[test]
fn every_syntax_page_has_a_listed_row() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    let listed = std::fs::read_to_string(docs.join("SOURCE-SPELLINGS-V1.md")).unwrap();
    let rows: Vec<&str> = listed
        .lines()
        .filter(|line| line.starts_with("| `") && !line.starts_with("| `fmt`"))
        .collect();
    let mut found = 0;
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&docs).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // The agent page's "syntax" is a declaration form, not a shorthand.
        if !name.ends_with("-V1.md")
            || name == "SOURCE-SPELLINGS-V1.md"
            || name == "LANGUAGE-NATIVE-AGENT-SYNTAX-V1.md"
        {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        if is_syntax_page(&name, &text) {
            found += 1;
            let link = format!("]({name}) |");
            if !rows.iter().any(|row| row.ends_with(&link)) {
                missing.push(name);
            }
        }
    }
    assert!(
        found >= 15,
        "syntax pages are no longer recognized: {found}"
    );
    missing.sort();
    assert!(missing.is_empty(), "{PAGE} has no row for {missing:?}");
}

/// What the row's `written` source is printed as, or why it is refused.
fn printed(source: &str) -> Result<String, String> {
    let path = Path::new("spelling.spx");
    let mut program = parse(source, path).map_err(|error| error.to_string())?;
    semaprax::write_main_identity(&mut program);
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, path).map_err(|error| error.to_string())?;
    let errors = verify::verify(&reparsed);
    if let Some(error) = errors.first() {
        return Err(error.to_string());
    }
    if format::canonical(&reparsed) != canonical {
        return Err("the printed form is not canonical".to_owned());
    }
    Ok(canonical)
}

#[test]
fn every_listed_shorthand_prints_as_listed() {
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(PAGE))
        .unwrap()
        .replace("\r\n", "\n");
    let mut in_body = false;
    let mut whole = false;
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in page.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            in_body = heading == "In a function body";
            whole = heading == "A whole file";
        }
        if !line.starts_with("| `") || line.starts_with("| `fmt`") {
            continue;
        }
        // `\|` is a pipe inside a cell, not the end of it.
        let cells: Vec<String> = line
            .replace("\\|", "\u{1}")
            .split('|')
            .map(|part| cell(&part.replace('\u{1}', "|")))
            .collect();
        let (written, listed) = (&cells[1], &cells[2]);
        let source = if whole {
            written.clone()
        } else if in_body {
            module("", written)
        } else {
            module(written, "")
        };
        checked += 1;
        match printed(&source) {
            Err(error) => failures.push(format!("{written}\n    refused: {error}")),
            Ok(canonical) => {
                let output = flat(&canonical);
                // The part of the output that the row contributed.
                let own = if whole {
                    output.clone()
                } else if in_body {
                    output
                        .split_once("Option<i64>::None {}; ")
                        .and_then(|(_, rest)| rest.rsplit_once(" 0 }"))
                        .map_or("", |(own, _)| own)
                        .to_owned()
                } else {
                    let empty = flat(&printed(&module("", "")).unwrap());
                    output
                        .split(" @id(")
                        .filter(|item| !empty.contains(*item))
                        .map(|item| format!("@id({item}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                let matches = if in_body || whole {
                    own == *listed
                } else {
                    output.contains(listed.as_str()) && !flat(&source).contains(listed.as_str())
                };
                if !matches {
                    failures.push(format!(
                        "{written}\n    prints: {own}\n    listed: {listed}"
                    ));
                }
            }
        }
    }
    assert!(checked >= 50, "{PAGE} lost rows: {checked}");
    assert!(failures.is_empty(), "{PAGE}:\n{}", failures.join("\n"));
}
