//! `fmt` keeps a method where the text of a program has its function, `a..=b`
//! and a `match` arm without a value.
//!
//! ```text
//! string_split(text, ",")   char_is_digit(c)   f64_exp(x)   text.split(",")   c.is_digit()   x.exp()
//! for n in first..last + 1 {                                for n in first..=last {
//! match r { Some(n) => { total += n; 0 }, None => { bad += 1; 0 }, };
//!                                    match r { Some(n) => { total += n; }, None => { bad += 1; }, };
//! if n == 0 { eprintln("none"); 2 } else { let m = n * 2; println(m); 0 }
//!                                    if n == 0 { eprintln("none"); return 2; }
//!                                    let m = n * 2;
//!                                    println(m);
//!                                    0
//! match parse(0usize) { Some(n) => { println(n); 0 }, None => { eprintln("bad"); return 2; }, }
//!                                    let n = match parse(0usize) { Some(n) => n, None => { eprintln("bad"); return 2; }, };
//!                                    println(n);
//!                                    0
//! ```
//!
//! These are kinds of `small_forms`, which holds the rule: a kind names
//! places and decides nothing, and a place is kept only when a parse of the
//! result prints the text it was made from. A method is written for a name
//! alone, and only for the pairs of [`METHODS`], each of which the parser
//! reads as its function. The `if` that ends a function goes back to the early
//! `return` where its `else` holds statements, which the parser reads as that
//! `if`; so does the `match` that ends one, to the `let` of the name its arm
//! binds, where the other arm returns.

use super::laid_out::{blocks, pieces};
use super::match_forms::names;
use super::small_forms::{apart, arguments, edit, is_name, scan, starts, top_words, Edit};

/// A function and the method that the parser reads as it.
const METHODS: [(&str, &str); 19] = [
    ("string_split", "split"),
    ("string_lines", "lines"),
    ("string_replace", "replace"),
    ("string_starts_with", "starts_with"),
    ("string_ends_with", "ends_with"),
    ("string_contains", "contains"),
    ("string_join", "join"),
    ("string_chars", "chars"),
    ("char_is_digit", "is_digit"),
    ("char_is_alpha", "is_alphabetic"),
    ("char_is_whitespace", "is_whitespace"),
    ("f64_exp", "exp"),
    ("f64_ln", "ln"),
    ("f64_sqrt", "sqrt"),
    ("f64_abs", "abs"),
    ("f64_floor", "floor"),
    ("f64_pow", "powf"),
    ("vec_reverse_string", "reverse"),
    ("vec_index_of_string", "index_of"),
];

/// `name.method(rest)` for `function(name, rest)`.
pub(super) fn methods(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for (function, method) in METHODS {
        let key = format!("{function}(");
        found.extend(scan(text, &key, true, |text, start| {
            let (given, end) = arguments(text, start + key.len())?;
            let (receiver, rest) = given.split_first()?;
            is_name(receiver).then(|| (end, format!("{receiver}.{method}({})", rest.join(", "))))
        }));
    }
    apart(found)
}

/// `a..=b` for the `a..b + 1` of a `for` header.
pub(super) fn inclusive_ranges(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for start in starts(text) {
        let rest = &text[start..];
        if !rest.starts_with("for ") {
            continue;
        }
        let Some(header) = rest.find(" {").map(|end| &rest[..end]) else {
            continue;
        };
        let (Some(values), Some(dots)) = (header.find(" in "), header.find("..")) else {
            continue;
        };
        if header.contains('\n') || dots < values || header[dots + 2..].starts_with('=') {
            continue;
        }
        let Some(last) = header[dots + 2..].strip_suffix(" + 1") else {
            continue;
        };
        if top_words(last).len() == 1 {
            found.push(edit(
                start + dots,
                start + header.len(),
                format!("..={last}"),
            ));
        }
    }
    apart(found)
}

/// A `match` arm whose block ends in a statement, for the block that ends in
/// the value `0` of a `match` that is a statement.
pub(super) fn arm_values(text: &str) -> Vec<Edit> {
    const END: &str = "; 0 },";
    text.match_indices(END)
        .map(|(at, _)| edit(at + 1, at + 3, String::new()))
        .collect()
}

/// The lines of `if c { a; x } else { r; s }` with an early `return x;`, where
/// the `else` holds statements. An `if` that ends them is read the same way.
fn early(line: &str) -> Option<Vec<String>> {
    let found = blocks(line);
    let &[(open, close), (other, end)] = found.as_slice() else {
        return None;
    };
    if !line.starts_with("if ") || &line[close..=other] != "} else {" || end + 1 != line.len() {
        return None;
    }
    let (then, then_arms) = pieces(&line[open + 1..close]);
    let (rest, rest_arms) = pieces(&line[other + 1..end]);
    let (value, before) = then.split_last()?;
    let (last, between) = rest.split_last()?;
    if then_arms || rest_arms || between.is_empty() || value.ends_with(';') {
        return None;
    }
    let mut head = line[..=open].to_owned();
    for statement in before {
        head.push(' ');
        head.push_str(statement);
    }
    head.push_str(&format!(" return {value}; }}"));
    let mut lines = vec![head];
    lines.extend(between.iter().map(|statement| (*statement).to_owned()));
    lines.extend(tail(last));
    Some(lines)
}

/// The pattern of a `match` arm and what the arm gives.
pub(super) fn arm(text: &str) -> Option<(&str, &str)> {
    text.trim_end_matches(',').trim_end().split_once(" => ")
}

/// The statements of `text` where all of it is one block of them.
pub(super) fn block(text: &str) -> Option<Vec<&str>> {
    let whole = blocks(text)[..] == [(0, text.len().checked_sub(1)?)];
    let (found, arms) = pieces(text.get(1..text.len() - 1)?);
    (whole && !arms).then_some(found)
}

/// The name that a pattern such as `Some(n)` binds.
fn binding(pattern: &str) -> Option<&str> {
    let (head, name) = pattern.strip_suffix(')')?.split_once('(')?;
    let named = !head.is_empty()
        && head
            .bytes()
            .all(|byte| byte.is_ascii_alphabetic() || byte == b'_' || byte == b':');
    (named && is_name(name)).then_some(name)
}

/// The lines of `match h { Some(n) => { r; s }, None => { …; return x; }, }`
/// with `let n = match h { Some(n) => n, None => { …; return x; }, };` first,
/// where the arm that binds holds statements.
fn bound(line: &str) -> Option<Vec<String>> {
    let found = blocks(line);
    let &[(open, close)] = found.as_slice() else {
        return None;
    };
    let (arms, are_arms) = pieces(&line[open + 1..close]);
    let &[first, second] = arms.as_slice() else {
        return None;
    };
    if !line.starts_with("match ") || close + 1 != line.len() || !are_arms {
        return None;
    }
    for (at, (kept, other)) in [(first, second), (second, first)].into_iter().enumerate() {
        let ((pattern, body), (_, leaves)) = (arm(kept)?, arm(other)?);
        let (Some(name), Some(rest), Some(leaves)) = (binding(pattern), block(body), block(leaves))
        else {
            continue;
        };
        let Some((last, before)) = rest.split_last() else {
            continue;
        };
        let returns = leaves
            .last()
            .is_some_and(|statement| statement.starts_with("return "));
        if last.ends_with(';') || !returns {
            continue;
        }
        let mut lines: Vec<String> = before
            .iter()
            .map(|statement| (*statement).to_owned())
            .collect();
        lines.extend(tail(last));
        if lines.len() < 2 {
            continue;
        }
        let value = format!("{pattern} => {name},");
        let arms = if at == 0 {
            format!("{value} {second}")
        } else {
            format!("{first} {value}")
        };
        // `limit = n;` as the first statement, with no other use of `n`,
        // is the assignment of the `match`.
        let target = lines[0]
            .strip_suffix(&format!(" = {name};"))
            .filter(|target| is_name(target) && !lines[1..].iter().any(|rest| names(rest, name)))
            .map(str::to_owned);
        let head = &line[..=open];
        match target {
            Some(target) => lines[0] = format!("{target} = {head} {arms} }};"),
            None => lines.insert(0, format!("let {name} = {head} {arms} }};")),
        }
        return Some(lines);
    }
    None
}

/// The lines of the statement that ends a function.
fn tail(line: &str) -> Vec<String> {
    early(line)
        .or_else(|| bound(line))
        .unwrap_or_else(|| vec![line.to_owned()])
}

/// `piece` behind `indent`; a loop whose body ends in the value `0` takes a
/// line for each statement and ends without it.
fn lined(piece: &str, indent: &str, output: &mut Vec<String>) {
    let is_loop = piece.starts_with("for ") || piece.starts_with("while ");
    let found = blocks(piece);
    if let (true, &[(open, close)]) = (is_loop, found.as_slice()) {
        let (body, arms) = pieces(&piece[open + 1..close]);
        let whole = !arms && body.len() > 1 && close + 1 == piece.len();
        if let Some((&"0", statements)) = body.split_last().filter(|_| whole) {
            output.push(format!("{indent}{}", &piece[..=open]));
            for statement in statements {
                lined(statement, &format!("{indent}    "), output);
            }
            output.push(format!("{indent}}}"));
            return;
        }
    }
    output.push(format!("{indent}{piece}"));
}

/// An early `return` for the `if` that ends a function and holds the rest of
/// it in its `else`.
pub(super) fn returns(text: &str) -> Vec<Edit> {
    const INDENT: &str = "    ";
    let mut found = Vec::new();
    let mut at = 0;
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let last = lines.peek() == Some(&"}");
        let line_in = line.strip_prefix(INDENT).filter(|_| last);
        if let Some(pieces) = line_in.and_then(|line| early(line).or_else(|| bound(line))) {
            let mut output = Vec::new();
            for piece in &pieces {
                lined(piece, INDENT, &mut output);
            }
            found.push(edit(at, at + line.len(), output.join("\n")));
        }
        at += line.len() + 1;
    }
    found
}
