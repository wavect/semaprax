//! `fmt` keeps the loop headers of `parser/for_loop/sources.rs`, the loops over
//! a map, `m[key]` and `m.get(key)`.
//!
//! ```text
//! let mut _if1 = 0usize;                  for (i, x) in v.enumerate() {
//! let _if2 = vec_len<i64>(v);
//! while _if1 < _if2 {
//!     let i = _if1;
//!     let x = vec_get<i64>(v, _if1);
//!     _if1 = _if1 + 1usize;
//! if map_has<K, V>(m, k) { … } else { … } m[k]
//! ```
//!
//! Like `printed_lines`, this reads the text of a program and decides nothing:
//! the caller keeps the shorter text only when a parse of it prints the text it
//! was made from, byte for byte.

use super::printed_lines::{balanced_end, whole, Cursor};

const READ: &str = "if map_has<";
const BOUND: &str = "{ let _if";

/// `text` with every form this module knows, or `None` where there is none.
/// With `named`, `string_from_str(name)` as a key is the name.
pub(super) fn spelled(text: &str, named: bool) -> Option<String> {
    let reads = map_reads(text, named);
    let inner = reads.as_deref().unwrap_or(text);
    loops(inner).or(reads)
}

fn map_reads(text: &str, named: bool) -> Option<String> {
    let mut output = String::with_capacity(text.len());
    let (mut copied, mut from) = (0, 0);
    loop {
        let rest = &text[from..];
        let start = match (rest.find(READ), rest.find(BOUND)) {
            (Some(read), Some(bound)) => read.min(bound),
            (read, bound) => match read.or(bound) {
                Some(start) => start,
                None => break,
            },
        } + from;
        let mut cursor = Cursor { text, at: start };
        let read = if text[start..].starts_with(BOUND) {
            bound_read(&mut cursor, named)
        } else {
            read(&mut cursor).map(|read| read.spelled(None, named))
        };
        if let Some(read) = read {
            output.push_str(&text[copied..start]);
            output.push_str(&read);
            copied = cursor.at;
            from = cursor.at;
        } else {
            // Both patterns start with ASCII.
            from = start + 1;
        }
    }
    if copied == 0 {
        return None;
    }
    output.push_str(&text[copied..]);
    Some(output)
}

/// One lookup: the map, its key, and whether a missing key is `None`.
struct Read<'a> {
    map: &'a str,
    key: &'a str,
    optional: bool,
}

impl Read<'_> {
    fn spelled(&self, key: Option<&str>, named: bool) -> String {
        let key = key.unwrap_or(self.key);
        let key = key
            .strip_prefix("string_from_str(")
            .and_then(|rest| rest.strip_suffix(')'))
            .filter(|name| named && is_name(name))
            .unwrap_or(key);
        if self.optional {
            format!("{}.get({key})", self.map)
        } else {
            format!("{}[{key}]", self.map)
        }
    }
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `{ let _if1 = key; if map_has<K, V>(m, _if1) … }`.
fn bound_read(cursor: &mut Cursor<'_>, named: bool) -> Option<String> {
    cursor.eat("{ let ")?;
    let name = cursor.name()?;
    cursor.eat(" = ")?;
    let key = cursor.value()?;
    cursor.eat("; ")?;
    let read = read(cursor)?;
    cursor.eat(" }")?;
    let inner = map_reads(key, named);
    (read.key == name).then(|| read.spelled(Some(inner.as_deref().unwrap_or(key)), named))
}

fn read<'a>(cursor: &mut Cursor<'a>) -> Option<Read<'a>> {
    cursor.eat("if map_has")?;
    let types = cursor.until("(")?;
    cursor.eat("(")?;
    let map = cursor.name()?;
    cursor.eat(", ")?;
    let key = cursor.argument()?;
    cursor.eat(") { ")?;
    let element = if cursor.eat("Option<").is_some() {
        let element = cursor.until(">::Some")?;
        cursor.eat(">::Some { value: ")?;
        Some(element)
    } else {
        None
    };
    cursor.eat(&format!("map_get_or{types}({map}, {key}, "))?;
    cursor.argument()?;
    cursor.eat(") ")?;
    cursor.eat(&match element {
        Some(element) => format!("}} }} else {{ Option<{element}>::None {{}} }}"),
        None => format!("}} else {{ map_value_at{types}({map}, map_len{types}({map})) }}"),
    })?;
    Some(Read {
        map,
        key,
        optional: element.is_some(),
    })
}

fn loops(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut output: Vec<String> = Vec::with_capacity(lines.len());
    let mut at = 0;
    let mut found = false;
    while at < lines.len() {
        if let Some((header, width)) = header(&lines[at..]) {
            found = true;
            output.push(header);
            at += width;
        } else {
            output.push(lines[at].to_owned());
            at += 1;
        }
    }
    found.then(|| output.join("\n"))
}

/// `let name = value;` or `let mut name = value;`.
fn binding(line: &str) -> Option<(bool, &str, &str)> {
    let rest = line.strip_prefix("let ")?;
    let (mutable, rest) = match rest.strip_prefix("mut ") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let (name, value) = rest.split_once(" = ")?;
    let value = value.strip_suffix(';')?;
    (is_name(name) && whole(value)).then_some((mutable, name, value))
}

fn generated(name: &str) -> bool {
    name.strip_prefix("_if")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// The lines of a generated loop from its first `let` on, without their
/// indentation.
struct Lines<'a> {
    rest: &'a [&'a str],
    indent: String,
    taken: usize,
}

impl<'a> Lines<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.rest
            .get(self.taken)?
            .strip_prefix(self.indent.as_str())
            .filter(|line| !line.starts_with(' '))
    }

    fn take(&mut self) -> Option<&'a str> {
        let line = self.peek()?;
        self.taken += 1;
        Some(line)
    }

    fn is(&mut self, line: &str) -> Option<()> {
        (self.peek()? == line).then(|| self.taken += 1)
    }

    /// The name that the next line binds to `value`.
    fn reads(&mut self, value: &str) -> Option<&'a str> {
        match binding(self.peek()?)? {
            (false, name, bound) if bound == value => {
                self.taken += 1;
                Some(name)
            }
            _ => None,
        }
    }

    fn enter(&mut self) {
        self.indent.push_str("    ");
    }
}

/// The header that `lines` start with, and how many lines it stands for.
fn header(lines: &[&str]) -> Option<(String, usize)> {
    let first = lines.first()?;
    let indent = first[..first.len() - first.trim_start_matches(' ').len()].to_owned();
    if !first[indent.len()..].starts_with("let ") {
        return None;
    }
    let mut lines = Lines {
        rest: lines,
        indent: indent.clone(),
        taken: 0,
    };
    let (mutable, name, value) = binding(lines.take()?)?;
    if !generated(name) {
        return None;
    }
    let source = if mutable && lines.is(&format!("while {name} > 0usize {{")).is_some() {
        lines.enter();
        backwards(&mut lines, name, value)?
    } else {
        let (other_mutable, other, limit) = binding(lines.take()?)?;
        if !generated(other) || mutable == other_mutable {
            return None;
        }
        let sign = lines
            .peek()
            .filter(|_| mutable)
            .filter(|line| *line == format!("while {name} < {other} {{"))
            .map_or('>', |_| '<');
        let (counter, bound) = if mutable {
            (name, other)
        } else {
            (other, name)
        };
        lines.is(&format!("while {counter} {sign} {bound} {{"))?;
        lines.enter();
        if mutable {
            forwards(&mut lines, [counter, bound], [value, limit], sign)?
        } else {
            let one = lines
                .take()?
                .strip_prefix(&format!("{counter} = {counter} - "))?
                .strip_suffix(';')?;
            literal(one).filter(|one| *one == "1")?;
            let item = lines.reads(counter)?;
            format!("{item} in ({value}..{limit}).rev()")
        }
    };
    Some((format!("{indent}for {source} {{"), lines.taken))
}

/// The digits of an integer literal, without its suffix.
fn literal(text: &str) -> Option<&str> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    (end > 0 && matches!(&text[end..], "" | "usize" | "i32" | "u8")).then(|| &text[..end])
}

/// `for x in v.rev()`, whose counter starts at the length.
fn backwards(lines: &mut Lines<'_>, counter: &str, length: &str) -> Option<String> {
    let (element, list) = call(length, "vec_len")?;
    lines.is(&format!("{counter} = {counter} - 1usize;"))?;
    let item = lines.reads(&element_read(element, list, counter))?;
    Some(format!("{item} in {list}.rev()"))
}

/// The type arguments and the single argument of `name<T>(argument)`.
fn call<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let (types, argument) = text.strip_prefix(name)?.split_once('(')?;
    let argument = argument.strip_suffix(')')?;
    is_name(argument).then_some((types, argument))
}

fn element_read(types: &str, list: &str, counter: &str) -> String {
    if types == "<string>" {
        format!("vec_str_at({list}, {counter})")
    } else {
        format!("vec_get{types}({list}, {counter})")
    }
}

fn forwards(
    lines: &mut Lines<'_>,
    [counter, bound]: [&str; 2],
    [first, limit]: [&str; 2],
    sign: char,
) -> Option<String> {
    let next = format!("{counter} = {counter} + 1usize;");
    if let Some((types, map)) = call(limit, "map_len").filter(|_| first == "0usize") {
        let key = lines.reads(&format!("map_key_at{types}({map}, {counter})"));
        let value = lines.reads(&format!("map_value_at{types}({map}, {counter})"));
        lines.is(&next)?;
        return Some(match (key, value) {
            (Some(key), Some(value)) => format!("({key}, {value}) in {map}"),
            (Some(key), None) => format!("{key} in {map}"),
            (None, Some(value)) => format!("{value} in {map}.values()"),
            (None, None) => return None,
        });
    }
    let index = lines.reads(counter);
    if let Some((types, list)) = call(limit, "vec_len").filter(|_| first == "0usize") {
        if let Some(item) = lines.reads(&element_read(types, list, counter)) {
            lines.is(&next)?;
            let index = index.unwrap_or("_");
            return Some(format!("({index}, {item}) in {list}.enumerate()"));
        }
    }
    let index = index?;
    // `c + 3`, or `if … { n } else { c + 3 }` where the step could overflow.
    let go = if sign == '<' { '+' } else { '-' };
    let advance = lines
        .take()?
        .strip_prefix(&format!("{counter} = "))?
        .strip_suffix(';')?;
    let step = format!("{counter} {go} ");
    let amount = match advance.strip_prefix(&step) {
        Some(amount) => amount,
        None => advance
            .strip_prefix("if ")?
            .split_once(&format!(" {{ {bound} }} else {{ {step}"))?
            .1
            .strip_suffix(" }")?,
    };
    let amount = literal(amount)?;
    Some(if sign == '<' {
        format!("{index} in ({first}..{limit}).step_by({amount})")
    } else {
        format!("{index} in range({first}, {limit}, -{amount})")
    })
}

impl<'a> Cursor<'a> {
    /// The text up to `end`, which stays unread.
    fn until(&mut self, end: &str) -> Option<&'a str> {
        let text: &'a str = self.text;
        let rest = &text[self.at..];
        let length = rest.find(end)?;
        self.at += length;
        Some(&rest[..length])
    }

    /// The last argument of a call, up to its `)`.
    fn argument(&mut self) -> Option<&'a str> {
        let text: &'a str = self.text;
        let rest = text[self.at..].split('\n').next()?;
        let end = balanced_end(rest)?;
        (rest.as_bytes().get(end) == Some(&b')')).then(|| {
            self.at += end;
            &rest[..end]
        })
    }
}
