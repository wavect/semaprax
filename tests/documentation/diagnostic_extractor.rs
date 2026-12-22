//! Extracts, from the compiler's Rust sources, the message templates and the
//! source area of every diagnostic code. Standard library only, so the
//! generator can also be compiled on its own with `rustc`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const MAX_MESSAGES: usize = 3;
const MAX_MESSAGE_CHARS: usize = 160;
const MAX_AREAS: usize = 3;

#[derive(Debug, Eq, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Punct(char),
}

#[derive(Default)]
struct Code {
    /// Areas with a message template.
    emitting: BTreeSet<String>,
    areas: BTreeSet<String>,
    test_areas: BTreeSet<String>,
    messages: Vec<String>,
}

/// The committed index of the compiler sources below `root`.
pub fn render(root: &Path) -> String {
    let mut files = Vec::new();
    collect(&root.join("src"), &mut files);
    collect(&root.join("crates"), &mut files);
    files.sort();
    let mut codes = BTreeMap::<String, Code>::new();
    // Non-test tokens of every file, grouped by area: a helper or a code
    // constant is often defined in one file of a module and used in another.
    let mut modules = BTreeMap::<String, Vec<Vec<Token>>>::new();
    for path in files {
        let relative = path
            .strip_prefix(root)
            .expect("source below the package root")
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&path).expect("Rust source is UTF-8");
        let found = mentioned(&source);
        let test = is_test_path(&relative);
        for code in found {
            let entry = codes.entry(code).or_default();
            if test {
                entry.test_areas.insert(area(&relative));
            } else {
                entry.areas.insert(area(&relative));
            }
        }
        if !test {
            let tokens = without_test_items(lex(&source));
            modules.entry(area(&relative)).or_default().push(tokens);
        }
    }
    for (area, files) in &modules {
        messages(area, files, &mut codes);
    }
    json(&codes)
}

fn collect(path: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("readable source directory").path();
        if path.is_dir() {
            collect(&path, output);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            output.push(path);
        }
    }
}

fn is_test_path(path: &str) -> bool {
    path.split('/').any(|part| {
        let stem = part.strip_suffix(".rs").unwrap_or(part);
        stem == "tests" || stem.ends_with("_tests") || stem.ends_with("_test")
    }) || path.contains("source_custody")
        || path.contains("source_reflows")
}

/// `src/<module>` or `crates/<name>`.
fn area(path: &str) -> String {
    let mut parts = path.split('/');
    let root = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    format!("{root}/{}", name.strip_suffix(".rs").unwrap_or(name))
}

fn is_code(text: &str) -> bool {
    let body = text.strip_prefix("SPX-").unwrap_or_default().as_bytes();
    (4..=16).contains(&body.len())
        && body[..body.len() - 3].iter().all(u8::is_ascii_uppercase)
        && body[body.len() - 3..].iter().all(u8::is_ascii_digit)
}

/// Every code token anywhere in the text, comments included: the same set
/// `build.rs` hands to `explain`.
fn mentioned(source: &str) -> BTreeSet<String> {
    let bytes = source.as_bytes();
    let joins = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
    let mut found = BTreeSet::new();
    for (start, _) in source.match_indices("SPX-") {
        let mut end = start + 4;
        while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end].is_ascii_digit())
        {
            end += 1;
        }
        if is_code(&source[start..end])
            && (start == 0 || !joins(bytes[start - 1]))
            && (end == bytes.len() || !joins(bytes[end]))
        {
            found.insert(source[start..end].to_owned());
        }
    }
    found
}

fn lex(source: &str) -> Vec<Token> {
    let chars = source.chars().collect::<Vec<_>>();
    let at = |index: usize| chars.get(index).copied().unwrap_or('\0');
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && at(i + 1) == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if c == '"' {
            let mut text = String::new();
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                    match at(i) {
                        'n' | 't' | 'r' => text.push(' '),
                        '\n' => {
                            while at(i + 1).is_whitespace() {
                                i += 1;
                            }
                        }
                        other => text.push(other),
                    }
                } else {
                    text.push(chars[i]);
                }
                i += 1;
            }
            i += 1;
            tokens.push(Token::Text(text));
        } else if c == 'r' && matches!(at(i + 1), '"' | '#') && raw_end(&chars, i).is_some() {
            let (text, end) = raw_end(&chars, i).expect("checked raw string");
            tokens.push(Token::Text(text));
            i = end;
        } else if c == '\'' {
            // A character literal is skipped; a lifetime is only its quote.
            if at(i + 1) == '\\' {
                i += 3;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if at(i + 2) == '\'' {
                i += 3;
            } else {
                i += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while at(i).is_alphanumeric() || at(i) == '_' {
                i += 1;
            }
            tokens.push(Token::Word(chars[start..i].iter().collect()));
        } else {
            if !c.is_whitespace() {
                tokens.push(Token::Punct(c));
            }
            i += 1;
        }
    }
    tokens
}

fn raw_end(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut i = start + 1;
    let mut hashes = 0;
    while chars.get(i) == Some(&'#') {
        hashes += 1;
        i += 1;
    }
    if chars.get(i) != Some(&'"') {
        return None;
    }
    let body = i + 1;
    let mut end = body;
    while end < chars.len() {
        if chars[end] == '"' && (1..=hashes).all(|n| chars.get(end + n) == Some(&'#')) {
            return Some((chars[body..end].iter().collect(), end + 1 + hashes));
        }
        end += 1;
    }
    None
}

fn punct(tokens: &[Token], index: usize, expected: char) -> bool {
    tokens.get(index) == Some(&Token::Punct(expected))
}

fn word<'a>(tokens: &'a [Token], index: usize) -> Option<&'a str> {
    match tokens.get(index) {
        Some(Token::Word(word)) => Some(word),
        _ => None,
    }
}

/// Drop every item behind `#[cfg(test)]`.
fn without_test_items(tokens: Vec<Token>) -> Vec<Token> {
    let mut skip = vec![false; tokens.len()];
    let mut i = 0;
    while i < tokens.len() {
        let attribute = punct(&tokens, i, '#')
            && punct(&tokens, i + 1, '[')
            && word(&tokens, i + 2) == Some("cfg")
            && punct(&tokens, i + 3, '(')
            && word(&tokens, i + 4) == Some("test")
            && punct(&tokens, i + 5, ')');
        if !attribute {
            i += 1;
            continue;
        }
        let mut end = i + 7;
        let mut depth = 0usize;
        while end < tokens.len() {
            match tokens[end] {
                Token::Punct('{' | '(' | '[') => depth += 1,
                Token::Punct(close @ ('}' | ')' | ']')) => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    if depth == 0 && close == '}' {
                        end += 1;
                        break;
                    }
                }
                Token::Punct(';' | ',') if depth == 0 => {
                    end += 1;
                    break;
                }
                _ => {}
            }
            end += 1;
        }
        let end = end.min(tokens.len());
        skip[i..end].fill(true);
        i = end.max(i + 1);
    }
    tokens
        .into_iter()
        .zip(skip)
        .filter_map(|(token, skip)| (!skip).then_some(token))
        .collect()
}

/// A literal or `format!` template beginning at `index`.
fn template(tokens: &[Token], mut index: usize) -> Option<String> {
    loop {
        match tokens.get(index)? {
            Token::Text(text) => return readable(text),
            Token::Punct('&' | '(' | '!' | ':') => index += 1,
            Token::Word(word)
                if matches!(word.as_str(), "format" | "concat" | "String" | "from") =>
            {
                index += 1;
            }
            _ => return None,
        }
    }
}

/// Keep text that reads as a message, not a bare name or only placeholders.
fn readable(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut depth = 0usize;
    let fixed = text
        .chars()
        .filter(|c| {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => return depth == 0 && c.is_alphabetic(),
            }
            false
        })
        .count();
    if fixed < 6 || !text.contains(' ') || is_code(&text) {
        return None;
    }
    if text.chars().count() <= MAX_MESSAGE_CHARS {
        return Some(text);
    }
    let mut short = text.chars().take(MAX_MESSAGE_CHARS - 3).collect::<String>();
    short.push_str("...");
    Some(short)
}

/// The name of the function whose body holds `index`.
fn enclosing_function(tokens: &[Token], index: usize) -> Option<&str> {
    (1..index)
        .rev()
        .find(|&i| word(tokens, i - 1) == Some("fn") && word(tokens, i).is_some())
        .and_then(|i| word(tokens, i))
}

/// Messages passed to calls of the local helper `name`.
fn helper_messages(tokens: &[Token], name: &str) -> Vec<String> {
    let mut found = Vec::new();
    for i in 0..tokens.len() {
        if word(tokens, i) != Some(name)
            || !punct(tokens, i + 1, '(')
            || (i > 0 && (word(tokens, i - 1) == Some("fn") || punct(tokens, i - 1, '.')))
        {
            continue;
        }
        let mut depth = 0usize;
        for j in i + 1..tokens.len() {
            match &tokens[j] {
                Token::Punct('(' | '[' | '{') => depth += 1,
                Token::Punct(')' | ']' | '}') => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Token::Text(text) => {
                    if let Some(message) = readable(text) {
                        found.push(message);
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    found
}

/// The nearest earlier `let name = <template>` before `index`.
fn bound_template(tokens: &[Token], index: usize, name: &str) -> Option<String> {
    (index.saturating_sub(120)..index)
        .rev()
        .find(|&i| word(tokens, i) == Some(name) && punct(tokens, i + 1, '='))
        .and_then(|i| template(tokens, i + 2))
}

fn messages(area: &str, files: &[Vec<Token>], codes: &mut BTreeMap<String, Code>) {
    // `const NAME: &str = "SPX-X000";` lets NAME stand for the code.
    let mut constants = BTreeMap::new();
    for tokens in files {
        for i in 0..tokens.len() {
            if word(tokens, i) == Some("const") {
                if let (Some(name), Some(Token::Text(code))) =
                    (word(tokens, i + 1), tokens.get(i + 6))
                {
                    if is_code(code) {
                        constants.insert(name.to_owned(), code.clone());
                    }
                }
            }
        }
    }
    for tokens in files {
        for i in 0..tokens.len() {
            let code = match &tokens[i] {
                Token::Text(text) if is_code(text) => text.clone(),
                Token::Word(name) => match constants.get(name) {
                    Some(code) if punct(tokens, i + 1, ',') => code.clone(),
                    _ => continue,
                },
                _ => continue,
            };
            let mut found = Vec::new();
            if punct(tokens, i + 1, ',') {
                // A struct field (`message: ...`) or the next call argument.
                let next = if word(tokens, i + 2) == Some("message") && punct(tokens, i + 3, ':') {
                    i + 4
                } else {
                    i + 2
                };
                found.extend(template(tokens, next).or_else(|| {
                    word(tokens, next).and_then(|name| bound_template(tokens, i, name))
                }));
            }
            // A helper that fixes the code and takes the message.
            let call = i >= 2 && punct(tokens, i - 1, '(');
            if found.is_empty() && call {
                if let Some(name) = enclosing_function(tokens, i) {
                    found = helper_messages(tokens, name);
                    if found.is_empty() {
                        found = files
                            .iter()
                            .flat_map(|other| helper_messages(other, name))
                            .collect();
                    }
                }
            }
            let entry = codes.entry(code).or_default();
            if !found.is_empty() {
                entry.emitting.insert(area.to_owned());
            }
            for message in found {
                if !entry.messages.contains(&message) {
                    entry.messages.push(message);
                }
            }
        }
    }
}

fn quote(text: &str) -> String {
    let mut output = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                output.push('\\');
                output.push(c);
            }
            c if c.is_control() => {
                write!(output, "\\u{:04x}", u32::from(c)).expect("write to a string");
            }
            c => output.push(c),
        }
    }
    output.push('"');
    output
}

/// One line per code, so a changed message is a one-line diff.
fn json(codes: &BTreeMap<String, Code>) -> String {
    let list = |values: &mut dyn Iterator<Item = &String>| {
        values.map(|v| quote(v)).collect::<Vec<_>>().join(",")
    };
    let rows = codes
        .iter()
        .map(|(code, data)| {
            let test_only = data.areas.is_empty();
            // Name the areas that emit a message first.
            let areas = if test_only {
                data.test_areas.iter().collect::<Vec<_>>()
            } else {
                data.emitting
                    .iter()
                    .chain(data.areas.difference(&data.emitting))
                    .collect()
            };
            format!(
                "{}:{{\"areas\":[{}],\"more_areas\":{},\"test_only\":{test_only},\"messages\":[{}],\"more\":{}}}",
                quote(code),
                list(&mut areas.iter().copied().take(MAX_AREAS)),
                areas.len().saturating_sub(MAX_AREAS),
                list(&mut data.messages.iter().take(MAX_MESSAGES)),
                data.messages.len().saturating_sub(MAX_MESSAGES),
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\"schema\":\"semaprax.diagnostic-source-index.v1\",\"codes\":{{\n{rows}\n}}}}\n")
}
