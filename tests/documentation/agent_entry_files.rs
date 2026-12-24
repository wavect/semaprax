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

/// The opening of the skill: a printing program as it has to be written,
/// what a newcomer writes first, and the rule about contracts.
const TOP: &str = "---\n\
name: semaprax\n\
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.\n\
---\n\
\n\
# SEMAPRAX\n\
\n\
Run `semaprax run <file>`, fix the first diagnostic and follow its `help:` line. For a code without one: `semaprax help diagnostic <code>`. Run `semaprax fmt <file>` only when a diagnostic asks for it: it also rewrites the body.\n\
\n\
## A complete file\n\
\n\
```semaprax\n\
module app.report;\n\
\n\
@id(\"app.report.label\")\n\
fn label(score: i64) -> string\n\
{\n\
    match score { 0 => \"none\", n if n < 50 => \"low\", _ => \"high\", }\n\
}\n\
\n\
@id(\"app.report.main\")\n\
fn main() -> i64\n\
{\n\
    let mut scores: Vec<i64> = [];\n\
    let mut next = 20;\n\
    while next <= 80 {\n\
        scores.push(next);\n\
        next += 30;\n\
    }\n\
    let mut total = 0;\n\
    for score in scores {\n\
        total += score;\n\
        println(string_format(\"{} is {}\", score, label(score)));\n\
    }\n\
    println(string_format(\"total {}\", total));\n\
    0\n\
}\n\
```\n\
\n\
Every declaration has an `@id`. In a single file `println` and `eprintln` need no effect lines. Nothing else is implied: arguments, files, standard input and the clock need `permit { process.args.read }` once in the file and `uses { process.args.read }` under the signature of every function that reaches them. `run` prints the value of `main` as a last line and exits 0 only in a file whose one effect is `println`; with `eprintln` or any declared effect the value is the exit status and is not printed.\n\
\n\
## First hour\n\
\n\
- Spell the type of a `let` that holds text, a float or a list: `let text: string = …;`, `let words: Vec<string> = [\"a\"];`. Loops, methods and `println` need it.\n\
- Lists: `let mut v: Vec<i64> = [];`, `v.push(x);` grows it up to 8,192 elements, `v.len()`, `v[i]` with a `usize` index. `Vec<Vec<i64>>`: `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`; a row is no value. Sort: `vec_sort_by<Row>(rows, \"price:asc\")`.\n\
- Maps: `let mut m: Map<string, i64> = map_new<string, i64>(16usize);`, `m.insert(k, 1);`, `m = map_add(m, k, 1);`, `m.get_or(k, 0)`, `m.len()`, `for (k, n) in m { … }` in key order. Values are scalars or `string`, never records.\n\
- `semaprax run file.spx -- in.txt` passes arguments: `args_len()` and `arg_utf8(0usize)`, a `str`, under `process.args.read`; `file_read_text(str\"in.txt\")` under `fs.read`; stdin: `string_from_utf8(bytes_as_slice(input))` after `let input = stdin_read();`.\n\
- A `str` is not a `string`: `arg_utf8(0usize)`, `row.name` and an element of a `Vec<string>` (`for w in words`, `words[i]`) are `str`. Write `string_from_str(w)` where a `string` is needed: in `string_format`, a record field, `let copy: string = …`.\n\
- `for borrow row in rows` visits records; pass fields, not the row.\n\
- A record or list parameter says `own` or `borrow`: `fn show(user: borrow User)`; copy its text with `string_from_str(string_as_str(user.name))`.\n\
- A call that takes `string` consumes it: declare `text: borrow str` and pass `string_as_str(text)` to keep it.\n\
- Text: `text.split(\",\")`, `string_lines(text)`, `parts.join(\"+\")`, `text.replace(\"a\", \"x\")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format(\"{:.2}|{:>6}|{:05}\", 19.987, 42, 7)`; `string_to_f64(\"2.5\")` is an `Option<f64>`. Floats: `x.exp()`, `x.ln()`, `x.powf(2.0)`, `f64_pow(x, 3.0)`.\n\
- `Option` and `Result` hold scalars and `string`; such a parameter is `own Result<i64, string>`, read with `match own r { Ok(v) => …, Err(e) => e, }`. Use `?` before the function owns a `string`.\n\
- A `match` arm cannot yield or return a `Result` or `Option`: write `if let Some(n) = string_to_i64(text) { return Ok(n); }` and end the function with `Err(\"bad number\")`. For a scalar, `let n = match o { Some(n) => n, None => { return -1; }, };` exits early.\n\
- Generic bodies only pass `T` on: no operator on `T`, no `Vec<T>` parameter; write `max_i64` instead.\n\
- A test is `fn test_<name>() -> i64` with `assert(c);`, ending in `0`: `semaprax test file.spx`. `@given_env(\"N\", \"v\")` answers `env_get_or(\"N\", \"none\")` in tests only.\n\
- There is no shadowing: every `let` of a function has its own name. `decreases n` after `requires` names what shrinks in a recursion.\n\
\n\
Native: `semaprax build <file> --target native -o <path>`. Project: `semaprax help new`. Unknown name: `semaprax help language find:<word>:0`. More: `semaprax help language topics`, `semaprax help library <name>`.\n\
\n\
## Contracts\n\
\n\
Never weaken or delete a contract, test or expected value to make a check pass; if the contract is wrong, say so and change it explicitly. After `check` passes, break the body once so it violates the contract, confirm a test or contract catches it, then restore it. See `semaprax doc <path> --contracts`.\n\
\n\
## Rules of a file\n\n";

fn skill_md() -> String {
    let module = help(&["module"]);
    let flow = help(&["control-flow"]);
    let records = help(&["records"]);
    format!(
        "{TOP}{}\n\
## Control flow, contracts, effects\n\n{}\n\
## Records\n\n{}",
        bullets(&module),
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
    assert_eq!(checked, 2);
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
