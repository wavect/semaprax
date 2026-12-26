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
Run `semaprax run <file>`. Follow the first error's `help:` or try `semaprax help diagnostic <code>`. Use `semaprax fmt <file>` when a diagnostic asks. It rewrites bodies.\n\
\n\
## A complete file\n\
\n\
```semaprax\n\
@id(\"app.report.label\")\n\
fn label(score: i64) -> string\n\
{\n\
\x20   match score { 0 => \"none\", n if n < 50 => \"low\", _ => \"high\", }\n\
}\n\
\n\
fn main()\n\
{\n\
\x20   let mut scores: Vec<i64> = [];\n\
\x20   let mut next = 20;\n\
\x20   while next <= 80 {\n\
\x20       scores.push(next);\n\
\x20       next += 30;\n\
\x20   }\n\
\x20   let mut total = 0;\n\
\x20   for score in scores {\n\
\x20       total += score;\n\
\x20       println(\"{score} is {}\", label(score));\n\
\x20   }\n\
\x20   println(\"total {total}\");\n\
}\n\
```\n\
\n\
Single files may omit `module`, function `@id`s and `println`/`eprintln` effects. `fmt` adds the header, `main` ID, effects and `uses`. Records in lists or containing lists need `@id`s. Projects need all IDs. Declare each argument, file, stdin or clock effect once, e.g. `permit { process.args.read }`. `fn main()` exits 0. For `return 2;` use `-> i64` and a final value. Effects make it the exit status. Pure files print it.\n\
\n\
## First hour\n\
\n\
- Infer types in `let words = text.split(\",\");`, `let names = [\"a\", \"b\"];`. Type lists like `let mut v: Vec<i64> = [];`, `let w: Vec<f64> = [1.5];`.\n\
- `v.push(x);`, `v.len()`, `a == b`, `v[i]` (`usize` or `i64`), `n as usize`, `v.len() as i64`. For `Vec<Vec<i64>>` use `grid[r][c]` or `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`. Sort with `vec_sort_by<Row>(rows, \"price:asc\")`.\n\
- `let mut m: Map<string, i64> = map_new<string, i64>(16usize);`, `m.insert(k, 1);`, `m = map_add(m, k, 1);`, `m.get_or(k, 0)`, `m.len()`, `for (k, n) in m { … }` in key order. Store scalars, `string` or records. Or index `v[m[k]].qty`.\n\
- `semaprax run file.spx -- in.txt` needs `process.args.read` for `args_len()`, `arg_utf8(0)` (`str`), `arg_i64(0)` (`Option<i64>`). Use `fs.read` for `file_read_text(str\"in.txt\")`, `process.stdin.read` for `stdin_text()`.\n\
- `str` copies into `string` in bindings, fields, arguments and `string_format`. Else use `string_from_str(s)`.\n\
- In `for borrow row in rows`, pass fields only.\n\
- Use `own` or `borrow` for records and lists, e.g. `fn show(user: borrow User)`. Text fields copy into `string`.\n\
- Calls taking `string` consume it. To keep it, use `text: borrow str` and pass `string_as_str(text)`.\n\
- `text.split(\",\")`, `string_lines(text)`, `text.words()`, `text.count(\",\")`, `parts.join(\"+\")`, `text.replace(\"a\", \"x\")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format(\"{:.2}|{:>6}|{:05}\", 19.987, 42, 7)`. `string_to_f64(\"2.5e3\")` is an `Option<f64>`. Floats offer `x.exp()`, `x.ln()`, `x.powf(2.0)`, `f64_pow(x, 3.0)`.\n\
- `Option`/`Result` hold scalars, `string` or records of these. Read `own Result<i64, string>` with `match own r { Ok(v) => …, Err(e) => e, }`. Use `?` before owning text.\n\
- Exit early with `let Some(n) = string_to_i64(text) else { return Err(\"bad number\"); };`. In loops use `match f(x) { Ok(n) => …, Err(e) => …, }`.\n\
- Pass `T` through without operators or `Vec<T>` parameters. Numbers take `max(a, b)`, `min(a, b)`, `abs(x)`.\n\
- `semaprax test file.spx` runs `fn test_<name>() -> i64` with `assert(c);` then `0`. Mock `env_get_or(\"N\", \"none\")` with `@given_env(\"N\", \"v\")`. Read it live with `run f.spx --allow-env N`.\n\
- Use distinct `let` names per function. Put `decreases n` after `requires` for recursion.\n\
- Pop with `while let Some(v) = stack.pop() { … }`. For other cases use `loop` with `if let` and `break;`. `if let` supports exits and `else if`. Give `0..=9` its own arm without `|`. Match text with `match name { \"a\" | \"b\" => 1, _ => 0, }`.\n\
- Literals include `0xff`, `1_000`. Module `const LIMIT: i64 = 10;` forbids calls. `apply(|x| x * 3, 5)` infers types from `apply`. Methods accept bare `self`.\n\
\n\
Build with `semaprax build <file> --target native -o <path>`. See `semaprax help new`, `semaprax help language find:<word>:0`, `semaprax help language topics`, `semaprax help library <name>`.\n\
\n\
## Contracts\n\
\n\
Never weaken or delete contracts, tests or expected values to pass. Flag and correct faulty contracts explicitly. After `check`, break the body, ensure a test or contract catches it, then restore it. See `semaprax doc <path> --contracts`.\n\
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
