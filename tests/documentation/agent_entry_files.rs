//! `llms.txt` and the language `SKILL.md` are generated from the installed
//! `help language` output, so they cannot drift from it.

use std::fmt::Write as _;
use std::path::Path;

use semaprax::{parse, verify};

use super::agent_cli::stdout;

const BLOB: &str = "https://github.com/wavect/semaprax/blob/main";
const RAW: &str = "https://raw.githubusercontent.com/wavect/semaprax/main";
const SITE: &str = "https://wavect.io/semaprax";
const SKILL: &str = "skills/semaprax/SKILL.md";
/// The documentation site copies non-Markdown files of `handbook/` to its root.
const LLMS: [&str; 2] = ["llms.txt", "handbook/llms.txt"];
/// Longer bullets are profile detail; the topic itself still prints them.
const BULLET_BYTES: usize = 560;

/// The rule against fitting a contract to its body, and the step that shows a
/// check can fail.
const CONTRACTS: &str = "## Contracts\n\n\
Never weaken or delete a contract, test or expected value to make a check pass; \
if the contract is wrong, say so and change it explicitly. After `check` passes, \
break the body once so it violates the contract, confirm a test or contract \
catches it, then restore it. See `semaprax doc <path> --contracts`.\n\n";

fn help(arguments: &[&str]) -> String {
    let mut command = vec!["help", "language"];
    command.extend_from_slice(arguments);
    stdout(Path::new(env!("CARGO_MANIFEST_DIR")), &command)
}

fn topics() -> Vec<(String, String)> {
    help(&["topics"])
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .map(|line| {
            let (selector, heading) = line.split_once(' ').expect("selector and heading");
            (selector.to_owned(), heading.trim().to_owned())
        })
        .collect()
}

fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' => Some(c),
            _ => None,
        })
        .collect()
}

fn llms_txt() -> String {
    let mut output = format!(
        "# SEMAPRAX\n\n\
> A systems programming language for coding agents: readable `.spx` source, \
a checking compiler and stable `SPX-` diagnostic codes.\n\n\
The installed compiler answers offline: `semaprax help language <topic>`, \
`semaprax help diagnostic <code>`, `semaprax help library <name>`.\n\n\
## Start here\n\n\
- [Language skill]({RAW}/{SKILL}): short authoring guide, also `semaprax skills get language --text`\n\
- [Install]({SITE}/getting-started/install.html): one-command installers and checked manual steps\n\
- [First program]({SITE}/getting-started/first-program.html): write, check and run a file\n\
- [Quick reference]({BLOB}/docs/AGENT-QUICK-REFERENCE.md): every admitted shape, also `semaprax help language all`\n\
- [Standard library]({BLOB}/docs/STANDARD-LIBRARY-CATALOG.md): bundled modules and signatures\n\n\
## Language topics\n\n"
    );
    for (selector, heading) in topics() {
        writeln!(
            output,
            "- [{selector}]({BLOB}/docs/AGENT-QUICK-REFERENCE.md#{}): {heading}",
            anchor(&heading)
        )
        .unwrap();
    }
    output
}

/// Markdown links are relative to `docs/`; keep their words only. A
/// parenthesis holding nothing but a link is dropped.
fn without_links(text: &str) -> String {
    let mut output = String::new();
    let mut rest = text;
    while let Some(middle) = rest.find("](") {
        let open = rest[..middle].rfind('[').expect("link text");
        let close = middle + rest[middle..].find(')').expect("link target");
        let before = &rest[..open];
        let after = &rest[close + 1..];
        match (before.strip_suffix('('), after.strip_prefix(')')) {
            (Some(before), Some(after)) => {
                output.push_str(before.trim_end());
                rest = after;
            }
            _ => {
                output.push_str(before);
                output.push_str(&rest[open + 1..middle]);
                rest = after;
            }
        }
    }
    output.push_str(rest);
    output
}

/// The short top-level bullets of a topic, links removed.
fn bullets(section: &str) -> String {
    let mut bullets = Vec::<String>::new();
    let mut inside = false;
    for line in section.lines() {
        if line.starts_with("- ") {
            bullets.push(format!("{line}\n"));
            inside = true;
        } else if inside && line.starts_with("  ") {
            let bullet = bullets.last_mut().expect("an open bullet");
            bullet.push_str(line);
            bullet.push('\n');
        } else {
            inside = false;
        }
    }
    bullets
        .iter()
        .map(|bullet| without_links(bullet))
        .filter(|bullet| bullet.len() <= BULLET_BYTES)
        .collect()
}

/// The first fenced example of a topic that declares `module`.
fn example(section: &str, module: &str) -> String {
    let start = section
        .find(&format!("```semaprax\nmodule {module};"))
        .unwrap_or_else(|| panic!("the topic no longer shows module {module}"));
    let end = start + section[start + 3..].find("\n```").expect("closed fence") + 7;
    format!("{}\n", &section[start..end])
}

const FIRST_HOUR: &str = "## First hour\n\
\n\
- Spell the type of a `let` that holds text, a float or a list: `let text: string = …;`, `let words: Vec<string> = [\"a\"];`. Loops, methods and `println` need it.\n\
- `semaprax run file.spx -- in.txt` passes arguments: `arg_utf8(0usize)`, `file_read_text(path)`; stdin: `string_from_utf8(bytes_as_slice(input))` after `let input = stdin_read();`.\n\
- Text: `text.split(\",\")`, `string_lines(text)`, `parts.join(\"+\")`, `text.replace(\"a\", \"x\")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format(\"{:.2}|{:>6}|{:05}\", 19.987, 42, 7)`; `string_to_f64(\"2.5\")` is an `Option<f64>`.\n\
- `Vec<Vec<i64>>`: `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`; a row is no value.\n\
- Generic bodies only pass `T` on: no operator on `T`, no `Vec<T>` parameter; write `max_i64` instead.\n\
- `Map` values are scalars or `string`, never records: `map_new<string, i64>(16usize)`, `m = map_add(m, key, 1);`, `m.len()`. Sort: `vec_sort_by<Row>(rows, \"price:asc\")`.\n\
- `for borrow row in rows` visits records; pass fields (`row.name` is a `str`), not the row.\n\
- A record or list parameter says `own` or `borrow`: `fn show(user: borrow User)`; copy its text with `string_from_str(string_as_str(user.name))`.\n\
- A call that takes `string` consumes it: declare `text: borrow str` and pass `string_as_str(text)` to keep it.\n\
- `Option` and `Result` hold scalars and `string`; such a parameter is `own Result<i64, string>`. Use `?` before the function owns a `string`.\n\
- A test is `fn test_<name>() -> i64` with `assert(c);`, ending in `0`: `semaprax test file.spx`. `@given_env(\"N\", \"v\")` answers `env_get_or(\"N\", \"none\")` under `process.environment.read`, in tests only.\n\
- Also: `decreases n` after `requires`; `eprintln(text)` under `process.stderr.write`; `match own r { Ok(v) => …, Err(e) => e, }` for an owned `Result`; `let n = match o { Some(n) => n, None => { return -1; }, };` exits early.\n\
\n\
Native: `semaprax build <file> --target native -o <path>`. Project: `semaprax help new`. Unknown name: `semaprax help language find:<word>:0`. More: `semaprax help language topics`, `semaprax help library <name>`.\n\n";

fn skill_md() -> String {
    let module = help(&["module"]);
    let flow = help(&["control-flow"]);
    let records = help(&["records"]);
    format!(
        "---\n\
name: semaprax\n\
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.\n\
---\n\n\
# SEMAPRAX\n\n\
Run `semaprax fmt <file> && semaprax run <file>`, fix the first diagnostic \
and follow its `help:` line. For a code without one: \
`semaprax help diagnostic <code>`.\n\n\
{CONTRACTS}\
{FIRST_HOUR}\
## A complete file\n\n{}\n{}\n\
## Control flow, contracts, effects\n\n{}\n{}\n\
## Records\n\n{}",
        example(&module, "app.hello"),
        bullets(&module),
        example(&flow, "app.flow"),
        bullets(&flow),
        example(&records, "app.rules"),
    )
}

fn expected() -> Vec<(&'static str, String)> {
    let llms = llms_txt();
    let mut files = LLMS.map(|path| (path, llms.clone())).to_vec();
    files.push((SKILL, skill_md()));
    files
}

#[test]
fn llms_txt_and_skill_are_generated_from_the_language_help() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (path, generated) in expected() {
        let pinned = std::fs::read_to_string(root.join(path))
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            pinned == generated,
            "{path} is stale: run `cargo test --locked -p semaprax --test documentation -- \
             --ignored regenerate_agent_entry_files`"
        );
    }
    let skill = skill_md();
    let size = llms_txt().len() + skill.len();
    assert!((6_000..=11_000).contains(&size), "{size} bytes");

    let mut checked = 0;
    for block in skill.split("```semaprax\n").skip(1) {
        let source = block.split("\n```").next().unwrap();
        let program = parse(&format!("{source}\n"), Path::new("skill.spx")).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(diagnostics.is_empty(), "{source}\n{diagnostics:?}");
        checked += 1;
    }
    assert_eq!(checked, 3);
    assert_eq!(
        stdout(root, &["skills", "get", "language", "--text"]),
        std::fs::read_to_string(root.join(SKILL)).unwrap()
    );
    assert!(stdout(root, &["skills", "get", "language"]).starts_with('{'));
}

#[test]
#[ignore = "regenerates llms.txt and the language SKILL.md"]
fn regenerate_agent_entry_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (path, generated) in expected() {
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        std::fs::write(root.join(path), generated).unwrap();
    }
}
