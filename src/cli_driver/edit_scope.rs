//! `semaprax test <before> --against <after> --only <stable-id>...`: the
//! edit-scope guard. It fails when a declaration outside the listed ones
//! changed, was added or was removed between the two versions.
//!
//! A declaration is compared by its tokens, so comments and layout do not
//! count, and a name that a declaration of the same version declares is read
//! as that declaration's `@id`, as is the local name of an import, so a rename
//! that keeps the `@id` is no change of the declaration or of its callers.
use super::*;
use semaprax::lexer::{self, Token, TokenKind};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const USAGE: &str = "usage: semaprax test <before.spx|project> --against <after.spx|project> (--only <stable-id>[,<stable-id>...]|--only-file <path>)... [--json]";
const SCHEMA: &str = "semaprax.edit-scope.v1";
/// The most stable IDs of one scope.
const MAX_IDS: usize = 4096;
/// The words after which the declared name stands.
const NAMED: [&str; 10] = [
    "fn", "record", "class", "variant", "enum", "law", "const", "type", "resource", "struct",
];

struct Options {
    before: PathBuf,
    after: PathBuf,
    only: BTreeSet<String>,
    json: bool,
}

/// One declaration of a version: where it starts and its tokens, each with
/// whether it is a name.
struct Declaration {
    path: String,
    line: usize,
    words: Vec<(bool, String)>,
}

fn refuse(message: &str) -> u8 {
    eprintln!("{message}\n{USAGE}");
    2
}

fn listed(text: &str, only: &mut BTreeSet<String>) {
    let ids = text.split(|c: char| c == ',' || c.is_whitespace());
    only.extend(ids.filter(|id| !id.is_empty()).map(str::to_owned));
}

fn parse(args: &[String]) -> Result<Options, u8> {
    let (mut before, mut after, mut json) = (None, None, false);
    let mut only = BTreeSet::new();
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        let mut value = || {
            rest.next()
                .ok_or_else(|| refuse(&format!("test option `{argument}` requires a value")))
        };
        let repeated = match argument.as_str() {
            "--against" => after.replace(PathBuf::from(value()?)).is_some(),
            "--only" => {
                listed(value()?, &mut only);
                false
            }
            "--only-file" => {
                let path = value()?;
                let text = std::fs::read_to_string(path).map_err(|_| {
                    refuse(&format!(
                        "cannot read the scope file {}",
                        terminal_field(path)
                    ))
                })?;
                listed(&text, &mut only);
                false
            }
            "--json" => std::mem::replace(&mut json, true),
            option if option.starts_with('-') => {
                return Err(refuse(&format!(
                    "test option {} does not go with `--only`",
                    terminal_field(option)
                )))
            }
            path => before.replace(PathBuf::from(path)).is_some(),
        };
        if repeated {
            return Err(refuse(&format!(
                "{} is given twice",
                terminal_field(argument)
            )));
        }
    }
    if only.len() > MAX_IDS {
        return Err(refuse("too many stable IDs in the scope"));
    }
    let (Some(before), Some(after)) = (before, after) else {
        return Err(refuse(
            "`--only` goes with two source files or two Projects: name the first and give the second to `--against`",
        ));
    };
    let before = effect_comparison::manifest_or_source(before);
    let after = effect_comparison::manifest_or_source(after);
    if !before.is_file()
        || !after.is_file()
        || effect_comparison::is_manifest(&before) != effect_comparison::is_manifest(&after)
    {
        return Err(refuse(
            "`--against` compares two source files, or two Projects",
        ));
    }
    Ok(Options {
        before,
        after,
        only,
        json,
    })
}

/// The checked sources of one version, each with the path that names it.
fn load(path: &Path, json: bool) -> Result<Vec<(String, String)>, u8> {
    if effect_comparison::is_manifest(path) {
        return project::with_authenticated_project(path, |snapshot| {
            let revision = snapshot.retain_revision();
            revision.check()?;
            let sources = revision.sources().iter();
            Ok(sources
                .filter(|source| source.source_graph_schema() != "semaprax.native-law.v1")
                .map(|source| (source.path().to_owned(), source.source().to_owned()))
                .collect())
        })
        .map_err(|errors| report(&errors, json));
    }
    let (_, text) = source_execution::checked_with_text(path, json)?;
    Ok(vec![(path.display().to_string(), text)])
}

/// The tokens of a source, one list for each run that begins where a
/// declaration ended. A `{` and the clauses of a signature continue a run.
fn runs<'a>(tokens: &'a [Token], source: &'a str) -> Vec<Vec<(&'a Token, &'a str)>> {
    let mut found: Vec<Vec<(&'a Token, &'a str)>> = Vec::new();
    let (mut depth, mut closed) = (0usize, true);
    for token in tokens {
        let text = source
            .get(token.span.start..token.span.end)
            .unwrap_or_default();
        if token.kind == TokenKind::Eof || text.is_empty() {
            continue;
        }
        let continues = token.kind == TokenKind::LBrace
            || matches!(text, "requires" | "ensures" | "decreases" | "uses");
        if depth == 0 && closed && !continues {
            found.push(Vec::new());
        }
        match token.kind {
            TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
            TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        closed = depth == 0 && matches!(token.kind, TokenKind::RBrace | TokenKind::Semicolon);
        if let Some(run) = found.last_mut() {
            run.push((token, text));
        }
    }
    found
}

/// The `@id` of a run that begins with attributes, and the name it declares.
fn identity(run: &[(&Token, &str)]) -> (Option<String>, Option<String>) {
    let attributed = run
        .first()
        .is_some_and(|(token, _)| token.kind == TokenKind::At);
    let id = run
        .windows(4)
        .find(|part| {
            attributed
                && part[0].0.kind == TokenKind::At
                && part[1].1 == "id"
                && part[2].0.kind == TokenKind::LParen
        })
        .and_then(|part| match &part[3].0.kind {
            TokenKind::String(id) => Some(id.clone()),
            _ => None,
        });
    // Past the attributes, each `@name` with its arguments in parentheses.
    let mut at = 0;
    while run
        .get(at)
        .is_some_and(|(token, _)| token.kind == TokenKind::At)
    {
        at += 2;
        if run
            .get(at)
            .is_some_and(|(token, _)| token.kind == TokenKind::LParen)
        {
            let mut depth = 0usize;
            while let Some((token, _)) = run.get(at) {
                at += 1;
                match token.kind {
                    TokenKind::LParen => depth += 1,
                    TokenKind::RParen => depth = depth.saturating_sub(1),
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
            }
        }
    }
    while run
        .get(at)
        .is_some_and(|(_, text)| matches!(*text, "pub" | "test"))
    {
        at += 1;
    }
    let named = run.get(at).is_some_and(|(_, text)| NAMED.contains(text));
    let name = run
        .get(at + 1)
        .filter(|(token, _)| named && matches!(token.kind, TokenKind::Ident(_)))
        .map(|(_, text)| (*text).to_owned());
    (id, name)
}

/// The local name and the `@id` of a `use … @id("…") from … as name;` run.
fn import<'a>(run: &[(&'a Token, &'a str)]) -> Option<(&'a str, &'a str)> {
    let [(_, "use"), .., (name, alias), (end, _)] = run else {
        return None;
    };
    let id = run.iter().find_map(|(token, _)| match &token.kind {
        TokenKind::String(id) => Some(id.as_str()),
        _ => None,
    })?;
    (matches!(name.kind, TokenKind::Ident(_)) && end.kind == TokenKind::Semicolon)
        .then_some((*alias, id))
}

/// Every declaration of a version by its stable ID, and the names that stand
/// for one stable ID each. What a module holds outside its declarations is
/// `module:<name>`, and a `main` without `@id` is `main:<name>`.
#[allow(clippy::type_complexity)]
fn declarations(
    sources: &[(String, String)],
) -> Result<
    (
        BTreeMap<String, Declaration>,
        BTreeMap<String, Option<String>>,
    ),
    Vec<Diagnostic>,
> {
    let mut found: BTreeMap<String, Declaration> = BTreeMap::new();
    let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (path, source) in sources {
        let tokens = lexer::lex(source, path).map_err(|error| vec![error])?;
        let runs = runs(&tokens, source);
        let header = runs.first().map(Vec::as_slice).unwrap_or_default();
        let module: String = header
            .iter()
            .skip(1)
            .take_while(|(token, _)| token.kind != TokenKind::Semicolon)
            .map(|(_, text)| *text)
            .collect();
        let imports: BTreeMap<&str, &str> = runs.iter().filter_map(|run| import(run)).collect();
        for run in &runs {
            let (id, name) = identity(run);
            let key = match (&id, name.as_deref()) {
                (Some(id), _) => id.clone(),
                (None, Some("main")) => format!("main:{module}"),
                (None, _) => format!("module:{module}"),
            };
            if let (Some(id), Some(name)) = (&id, name) {
                // A name of two declarations stands for neither.
                names
                    .entry(name)
                    .and_modify(|known| *known = None)
                    .or_insert_with(|| Some(id.clone()));
            }
            let line = run.first().map_or(1, |(token, _)| token.span.line);
            let declaration = found.entry(key).or_insert_with(|| Declaration {
                path: path.clone(),
                line,
                words: Vec::new(),
            });
            declaration.words.extend(run.iter().map(|(token, text)| {
                let is_name = matches!(token.kind, TokenKind::Ident(_));
                match imports.get(text).filter(|_| is_name) {
                    // As `fingerprint` writes a name that stands for an `@id`.
                    Some(id) => (false, format!("@{id}")),
                    None => (is_name, (*text).to_owned()),
                }
            }));
        }
    }
    Ok((found, names))
}

fn fingerprint(declaration: &Declaration, names: &BTreeMap<String, Option<String>>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"semaprax.edit-scope.declaration.v1\0");
    for (is_name, word) in &declaration.words {
        match names.get(word).filter(|_| *is_name) {
            Some(Some(id)) => {
                hasher.update(b"@");
                hasher.update(id.as_bytes());
            }
            _ => hasher.update(word.as_bytes()),
        }
        hasher.update(b"\0");
    }
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    )
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let options = parse(args)?;
    let before = load(&options.before, options.json)?;
    let after = load(&options.after, options.json)?;
    let (before, before_names) =
        declarations(&before).map_err(|errors| report(&errors, options.json))?;
    let (after, after_names) =
        declarations(&after).map_err(|errors| report(&errors, options.json))?;
    let ids: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    let mut rows = Vec::new();
    let mut lines = String::new();
    let mut outside = 0usize;
    for id in ids {
        let old = before
            .get(id)
            .map(|found| fingerprint(found, &before_names));
        let new = after.get(id).map(|found| fingerprint(found, &after_names));
        let change = match (&old, &new) {
            (Some(old), Some(new)) if old == new => continue,
            (Some(_), Some(_)) => "changed",
            (None, _) => "added",
            (_, None) => "removed",
        };
        // A removed declaration is located in the first version.
        let Some(place) = after.get(id).or_else(|| before.get(id)) else {
            continue;
        };
        let in_scope = options.only.contains(id);
        if !in_scope {
            outside += 1;
        }
        lines.push_str(&format!(
            "{} {change} {} at {}:{}\n",
            if in_scope {
                "in scope:"
            } else {
                "outside scope:"
            },
            terminal_field(id),
            terminal_field(&place.path),
            place.line
        ));
        rows.push(json!({
            "stable_id": id,
            "change": change,
            "in_scope": in_scope,
            "path": place.path,
            "line": place.line,
            "before": old,
            "after": new,
        }));
    }
    let unknown: Vec<&String> = options
        .only
        .iter()
        .filter(|id| !before.contains_key(*id) && !after.contains_key(*id))
        .collect();
    let passed = outside == 0;
    if options.json {
        println!(
            "{}",
            json!({
                "schema": SCHEMA,
                "passed": passed,
                "only": options.only,
                "changes": rows,
                "outside": outside,
                "unknown": unknown,
            })
        );
    } else {
        print!("{lines}");
        for id in &unknown {
            println!("not in either version: {}", terminal_field(id));
        }
        println!(
            "{outside} of {} differing declarations are outside the scope",
            rows.len()
        );
    }
    if passed {
        Ok(())
    } else {
        Err(1)
    }
}
