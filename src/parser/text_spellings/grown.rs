//! `fmt` keeps `v.push(x);` on a list that grows, and the loop bodies that end
//! without a value.
//!
//! ```text
//! let _if3 = { let _if2 = if vec_len<i64>(v) == vec_capacity<i64>(v) {     v.push(x);
//!     let _if1 = vec_len<i64>(v);
//!     v = vec_reserve_exact<i64>(v, if _if1 < 8388608usize { … } else { … });
//!     0 } else { 0 };
//!     v = vec_push<i64>(v, x); 0 };
//! while c {                                                                while c {
//!     n = n + 1;                                                               n = n + 1;
//!     0                                                                    }
//! }
//! ```
//!
//! Like `printed_lines`, this reads the text of a program and decides nothing:
//! the caller keeps the shorter text only when a parse of it prints the text it
//! was made from, byte for byte.

use super::printed_lines::{balanced_end, Cursor};

const OPEN: &str = "let _if";

fn generated(name: &&str) -> bool {
    name.starts_with("_if")
}

/// Whether a vector of scalars, texts or records of them can hold `limit`
/// elements and no more. A push that an earlier compiler wrote out has another
/// number, and stays written out.
fn is_limit(limit: u64) -> bool {
    (0..=8).any(|scalars| {
        (0..=2)
            .filter(|texts| scalars + texts > 0)
            .any(|texts| crate::vec_ops::element_limit(scalars, texts) == limit)
    })
}

impl Cursor<'_> {
    fn count(&mut self) -> Option<u64> {
        let text = self.text;
        let rest = &text[self.at..];
        let digits = &rest[..rest.bytes().take_while(u8::is_ascii_digit).count()];
        self.at += digits.len();
        digits.parse().ok()
    }
}

/// The `v.push(x);` that the statement at `start` spells, and where it ends.
fn push_at(text: &str, start: usize) -> Option<(usize, String)> {
    let mut cursor = Cursor { text, at: start };
    cursor.eat("let ")?;
    let outer = cursor.name().filter(generated)?;
    cursor.eat(" = { let ")?;
    let inner = cursor.name().filter(generated)?;
    cursor.eat(" = if vec_len<")?;
    let rest = &text[cursor.at..];
    let element = &rest[..rest.find(">(")?];
    if element.contains('\n') || outer == inner {
        return None;
    }
    cursor.at += element.len() + 2;
    let list = cursor.name()?;
    cursor.eat(&format!(") == vec_capacity<{element}>({list}) {{ let "))?;
    let length = cursor.name().filter(generated)?;
    cursor.eat(&format!(
        " = vec_len<{element}>({list}); {list} = vec_reserve_"
    ))?;
    if cursor.eat("exact").is_none() {
        cursor.eat("owned")?;
    }
    cursor.eat(&format!("<{element}>({list}, if {length} < "))?;
    let half = cursor.count()?;
    cursor.eat(&format!("usize {{ {length} + 1usize }} else {{ "))?;
    let _limit = cursor
        .count()
        .filter(|limit| limit / 2 == half && is_limit(*limit))?;
    cursor.eat(&format!(
        "usize - {length} }}); 0 }} else {{ 0 }}; {list} = vec_push<{element}>({list}, "
    ))?;
    let rest = &text[cursor.at..];
    let value = &rest[..balanced_end(rest)?];
    cursor.at += value.len();
    cursor.eat("); 0 };")?;
    (!value.is_empty()).then(|| (cursor.at, format!("{list}.push({value});")))
}

fn pushes(text: &str) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let (mut copied, mut from) = (0, 0);
    while let Some(found) = text[from..].find(OPEN) {
        let start = from + found;
        match push_at(text, start) {
            Some((end, call)) => {
                output.push_str(&text[copied..start]);
                output.push_str(&call);
                copied = end;
                from = end;
            }
            None => from = start + OPEN.len(),
        }
    }
    if copied == 0 {
        return None;
    }
    output.push_str(&text[copied..]);
    Some(output)
}

/// `text` without the `0` that ends the body of a `while` or `for` whose
/// header and closing `}` each have a line.
fn loop_values(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut dropped = vec![false; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        let header = line.trim_start();
        let looping = header.starts_with("while ") || header.starts_with("for ");
        if !looping || !header.ends_with(" {") {
            continue;
        }
        let indent = &line[..line.len() - header.len()];
        let close = format!("{indent}}}");
        let value = format!("{indent}    0");
        let body = &lines[index + 1..];
        let Some(length) = body.iter().position(|later| *later == close) else {
            continue;
        };
        if length > 0 && body[length - 1] == value {
            dropped[index + length] = true;
        }
    }
    if !dropped.contains(&true) {
        return None;
    }
    let kept: Vec<&str> = lines
        .iter()
        .zip(&dropped)
        .filter(|(_, dropped)| !**dropped)
        .map(|(line, _)| *line)
        .collect();
    Some(kept.join("\n"))
}

/// `text` with every form this module knows, or `None` where there is none.
pub(super) fn spelled(text: &str) -> Option<String> {
    let pushed = pushes(text);
    let inner = pushed.as_deref().unwrap_or(text);
    loop_values(inner).or(pushed)
}
