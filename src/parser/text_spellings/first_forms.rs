//! `fmt` writes back the forms of lists that a first try uses most.
//!
//! ```text
//! let _if3 = { let _if2 = if vec_len<T>(v) == vec_capacity<T>(v) { … };     v.push(x);
//!     v = vec_push<T>(v, x); 0 };
//! let _if1: Vec<string> = line.split(",");                                  let (a, b) = line.split(",");
//!     let _if2 = list_fits_names(vec_len<string>(_if1), 2usize);
//!     let a = vec_str_at(_if1, 0usize); let b = vec_str_at(_if1, 1usize);
//! let mut _if1 = 0usize; let _if2 = vec_len<i64>(a); let _if3 = …(b);       for (i, (x, y)) in a.zip(b).enumerate() {
//!     while _if1 < _if2 && _if1 < _if3 { let i = _if1; let x = …; let y = …;
//!     _if1 = _if1 + 1usize;
//! let mut _if1: Vec<i64> = vec_clone_at<Vec<i64>>(g, 1usize);               g[1][2] = 7;
//!     _if1 = vec_set<i64>(_if1, 2usize, 7); g = vec_replace<Vec<i64>>(g, 1usize, _if1);
//! vec_cell<Vec<i64>>(g, 1usize, 2usize)                                     g[1][2]
//! vec_filled_rows_i64(0, 3usize, 2usize)                                    [[0; 3]; 2]
//! i64_max(a, b)   f64_abs(x)   i64_from_text(c)                             max(a, b)   abs(x)   i64(c)
//! ```
//!
//! and the `0` that ends the body of a loop. These are kinds of
//! `small_forms`, which holds the rule: a kind names places and decides
//! nothing, and a place is kept only when a parse of the result prints the
//! text it was made from. Each reads the text with everything and the text
//! that `short_forms` made of it (`v.len()`, `v[i]`, `n += 1usize`).

use super::laid_out::close_of;
use super::small_forms::{
    apart, arguments, edit, end_at, is_name, is_word, rewritten, scan, starts, Edit,
};

/// One line: where it begins, its blanks, and the rest without them.
struct Line<'a> {
    at: usize,
    indent: usize,
    code: &'a str,
}

impl Line<'_> {
    fn start(&self) -> usize {
        self.at + self.indent
    }

    fn end(&self) -> usize {
        self.start() + self.code.len()
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        let code = line.trim_start_matches(' ');
        found.push(Line {
            at,
            indent: line.len() - code.len(),
            code,
        });
        at += line.len() + 1;
    }
    found
}

/// The generated name that begins `code`, and what follows it.
fn generated(code: &str) -> Option<(&str, &str)> {
    let digits = code
        .strip_prefix("_if")?
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits > 0).then(|| code.split_at(3 + digits))
}

/// The arguments of the generic call that `code` holds behind `key`, such as
/// `vec_set<`, and what follows its `)`.
fn generic_call<'a>(code: &'a str, key: &str) -> Option<(Vec<&'a str>, &'a str)> {
    let types = code.strip_prefix(key)?;
    let open = key.len() + types.find(">(")? + 2;
    let (given, end) = arguments(code, open)?;
    Some((given, &code[end..]))
}

/// An index or a count as a writer has it: `1usize` is `1` and
/// `usize_from_i64(i)` is `i`.
pub(super) fn plain(index: &str) -> &str {
    const SIZED: &str = "usize_from_i64(";
    if let Some(digits) = index.strip_suffix("usize") {
        if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return digits;
        }
    }
    if index.starts_with(SIZED) {
        if let Some((given, end)) = arguments(index, SIZED.len()) {
            if let ([one], true) = (&given[..], end == index.len()) {
                return one;
            }
        }
    }
    index
}

/// Whether `value` reads the element of `list` at `counter`.
fn reads(value: &str, list: &str, counter: &str) -> bool {
    value.ends_with(&format!("({list}, {counter});")) || value == format!("{list}[{counter}];")
}

/// The list whose length `value` is: `vec_len<T>(list);` or `list.len();`.
fn measured(value: &str) -> Option<&str> {
    let list = match value.strip_suffix(".len();") {
        Some(list) => list,
        None => value
            .strip_prefix("vec_len<")?
            .rsplit_once(">(")?
            .1
            .strip_suffix(");")?,
    };
    is_name(list).then_some(list)
}

/// `v.push(x);` for the block that makes room on a list and then pushes.
pub(super) fn pushes(text: &str) -> Vec<Edit> {
    const BEFORE: &str = "} else { 0 }; ";
    let mut found = Vec::new();
    for line in lines(text) {
        let read = (|| {
            let (_, rest) = generated(line.code.strip_prefix("let ")?)?;
            let block = rest.strip_prefix(" = { let _if")?;
            let tail = &block[block.rfind(BEFORE)? + BEFORE.len()..];
            let (list, pushed) = tail.split_once(" = vec_push<")?;
            if !is_name(list)
                || !block.contains("vec_capacity<")
                || !block.contains(&format!("{list} = vec_reserve_"))
            {
                return None;
            }
            let value = pushed
                .split_once(&format!(">({list}, "))?
                .1
                .strip_suffix("); 0 };")?;
            Some(format!("{list}.push({value});"))
        })();
        if let Some(written) = read {
            found.push(edit(line.start(), line.end(), written));
        }
    }
    found
}

/// `let (a, b) = value;` for the list of a generated name, the check of its
/// length and one `let` for each element.
pub(super) fn list_names(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, first) in lines.iter().enumerate() {
        let read = (|| {
            let (list, rest) = generated(first.code.strip_prefix("let ")?)?;
            let value = rest.split_once(" = ")?.1.strip_suffix(';')?;
            let check = lines
                .get(index + 1)
                .filter(|line| line.indent == first.indent)?;
            let (_, fits) = generated(check.code.strip_prefix("let ")?)?;
            let count = fits
                .strip_prefix(" = list_fits_names(")?
                .strip_suffix("usize);")?
                .rsplit_once(", ")?;
            if !count.0.contains(list) {
                return None;
            }
            let count: usize = count.1.parse().ok()?;
            let mut names = Vec::new();
            for element in 0..count {
                let line = lines
                    .get(index + 2 + element)
                    .filter(|line| line.indent == first.indent)?;
                let (name, read) = line.code.strip_prefix("let ")?.split_once(" = ")?;
                let at = [format!("{element}usize"), element.to_string()];
                if !is_name(name) || !at.iter().any(|at| reads(read, list, at)) {
                    return None;
                }
                names.push(name);
            }
            let last = lines.get(index + 1 + count)?;
            Some((last.end(), format!("let ({}) = {value};", names.join(", "))))
        })();
        if let Some((to, written)) = read {
            found.push(edit(first.start(), to, written));
        }
    }
    apart(found)
}

/// `for (i, (x, y)) in a.zip(b).enumerate() {`, `for (x, y) in a.zip(b) {`
/// and `for (i, x) in a.enumerate() {` for the counted `while` over one list
/// or two.
pub(super) fn zipped(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, first) in lines.iter().enumerate() {
        let read = (|| {
            let (counter, rest) = generated(first.code.strip_prefix("let mut ")?)?;
            if rest != " = 0usize;" {
                return None;
            }
            let level =
                |at: usize, indent: usize| lines.get(at).filter(|line| line.indent == indent);
            let mut next = index + 1;
            let mut lists = Vec::new();
            let mut bounds = Vec::new();
            while let Some(line) = level(next, first.indent) {
                let Some((bound, value)) = line.code.strip_prefix("let ").and_then(generated)
                else {
                    break;
                };
                lists.push(measured(value.strip_prefix(" = ")?)?);
                bounds.push(format!("{counter} < {bound}"));
                next += 1;
            }
            if lists.is_empty() || lists.len() > 2 {
                return None;
            }
            let head = level(next, first.indent)?;
            if head.code != format!("while {} {{", bounds.join(" && ")) {
                return None;
            }
            next += 1;
            let inner = first.indent + 4;
            let position = level(next, inner).and_then(|line| {
                line.code
                    .strip_prefix("let ")?
                    .strip_suffix(&format!(" = {counter};"))
                    .filter(|name| is_name(name))
            });
            next += usize::from(position.is_some());
            let mut names = Vec::new();
            for list in &lists {
                let (name, value) = level(next, inner)?
                    .code
                    .strip_prefix("let ")?
                    .split_once(" = ")?;
                if !is_name(name) || !reads(value, list, counter) {
                    return None;
                }
                names.push(name);
                next += 1;
            }
            let step = level(next, inner)?;
            let steps = [
                format!("{counter} = {counter} + 1usize;"),
                format!("{counter} += 1usize;"),
            ];
            if !steps.iter().any(|written| step.code == written) {
                return None;
            }
            let written = match (position, &names[..], &lists[..]) {
                (Some(at), [x, y], [a, b]) => {
                    format!("for ({at}, ({x}, {y})) in {a}.zip({b}).enumerate() {{")
                }
                (None, [x, y], [a, b]) => format!("for ({x}, {y}) in {a}.zip({b}) {{"),
                (Some(at), [x], [a]) => format!("for ({at}, {x}) in {a}.enumerate() {{"),
                _ => return None,
            };
            Some((step.end(), written))
        })();
        if let Some((to, written)) = read {
            found.push(edit(first.start(), to, written));
        }
    }
    apart(found)
}

/// `g[i][j] = x;` for the row that is taken out, written and put back, and
/// `g[i][j] += x;` where the value was read from that place first.
pub(super) fn cell_writes(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, first) in lines.iter().enumerate() {
        let read = (|| {
            let (row, rest) = generated(first.code.strip_prefix("let mut ")?)?;
            let taken = &rest[rest.find(" = vec_clone_at<")? + 3..];
            let (from, end) = generic_call(taken, "vec_clone_at<")?;
            let ([grid, outer], ";") = (&from[..], end) else {
                return None;
            };
            let level = |at: usize| lines.get(at).filter(|line| line.indent == first.indent);
            let set = level(index + 1)?
                .code
                .strip_prefix(row)?
                .strip_prefix(" = ")?;
            let (written, end) = generic_call(set, "vec_set<")?;
            let ([same, inner, value], ";") = (&written[..], end) else {
                return None;
            };
            let last = level(index + 2)?;
            let back = last.code.strip_prefix(grid)?.strip_prefix(" = ")?;
            let (put, end) = generic_call(back, "vec_replace<")?;
            if !is_name(grid) || same != &row || put[..] != [*grid, *outer, row] || end != ";" {
                return None;
            }
            let place = format!("{grid}[{}][{}]", plain(outer), plain(inner));
            // `let _if1 = vec_cell<Vec<T>>(g, i, j) + x;` on the line before.
            let changed = index.checked_sub(1).and_then(level).and_then(|before| {
                let cell = before
                    .code
                    .strip_prefix("let ")?
                    .strip_prefix(*value)?
                    .strip_prefix(" = ")?;
                let (read, rest) = generic_call(cell, "vec_cell<")?;
                let operator = rest
                    .get(..3)
                    .filter(|operator| [" + ", " - ", " * ", " / ", " % "].contains(operator))?;
                let operand = rest[3..].strip_suffix(';')?;
                (read[..] == [*grid, *outer, *inner]).then(|| {
                    let sign = operator.trim();
                    (before.start(), format!("{place} {sign}= {operand};"))
                })
            });
            let (from, written) =
                changed.unwrap_or_else(|| (first.start(), format!("{place} = {value};")));
            Some((from, last.end(), written))
        })();
        if let Some((from, to, written)) = read {
            found.push(edit(from, to, written));
        }
    }
    apart(found)
}

/// `g[i][j]` for `vec_cell<Vec<T>>(g, i, j)`.
pub(super) fn cells(text: &str) -> Vec<Edit> {
    const KEY: &str = "vec_cell<";
    scan(text, KEY, true, |text, start| {
        let (given, rest) = generic_call(&text[start..], KEY)?;
        let [grid, outer, inner] = given[..] else {
            return None;
        };
        let written = format!("{grid}[{}][{}]", plain(outer), plain(inner));
        is_name(grid).then(|| (text.len() - rest.len(), written))
    })
}

/// `[x; n]` for `vec_filled_i64(x, n)` and `[[x; w]; h]` for
/// `vec_filled_rows_i64(x, w, h)`, of every element type.
pub(super) fn filled(text: &str) -> Vec<Edit> {
    const KEY: &str = "vec_filled_";
    scan(text, KEY, true, |text, start| {
        let open = start + text[start..].find('(')?;
        if !is_name(&text[start..open]) {
            return None;
        }
        let (given, end) = arguments(text, open + 1)?;
        let value = |value: &str| match value.strip_prefix("str") {
            Some(text) if text.starts_with('"') => text.to_owned(),
            _ => value.to_owned(),
        };
        let rows = text[start..open].starts_with("vec_filled_rows_");
        let written = match (&given[..], rows) {
            ([element, count], false) => format!("[{}; {}]", value(element), plain(count)),
            ([element, width, count], true) => {
                format!("[[{}; {}]; {}]", value(element), plain(width), plain(count))
            }
            _ => return None,
        };
        Some((end, written))
    })
}

/// `max`, `min`, `abs`, `i64` and `f64` for the function of one type.
pub(super) fn plain_calls(text: &str) -> Vec<Edit> {
    const CALLS: [(&str, &str); 8] = [
        ("i64_max(", "max("),
        ("i64_min(", "min("),
        ("i64_abs(", "abs("),
        ("f64_max(", "max("),
        ("f64_min(", "min("),
        ("f64_abs(", "abs("),
        ("i64_from_text(", "i64("),
        ("f64_from_text(", "f64("),
    ];
    let mut found = Vec::new();
    for (long, short) in CALLS {
        found.extend(scan(text, long, true, |_, start| {
            Some((start + long.len(), short.to_owned()))
        }));
    }
    apart(found)
}

/// The body of a `for` or `while` without the `0` on its last line.
pub(super) fn loop_ends(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(outer) = line.indent.checked_sub(4) else {
            continue;
        };
        let closes = lines
            .get(index + 1)
            .is_some_and(|next| next.code == "}" && next.indent == outer);
        if line.code != "0" || !closes {
            continue;
        }
        let head = lines[..index]
            .iter()
            .rev()
            .find(|before| before.indent <= outer && !before.code.is_empty());
        let looped = head.is_some_and(|head| {
            head.indent == outer
                && (head.code.starts_with("for ") || head.code.starts_with("while "))
                && head.code.ends_with('{')
        });
        if looped {
            found.push(edit(line.at, lines[index + 1].at, String::new()));
        }
    }
    found
}

/// `s += x + y;` for `s += (x + y);`: the value of a compound assignment
/// needs no brackets around all of it.
pub(super) fn plain_sums(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for line in lines(text) {
        let read = (|| {
            let (target, value) = line.code.strip_suffix(");")?.split_once("= (")?;
            let (name, operator) = target.split_at(target.len().checked_sub(2)?);
            let compound = [" +", " -", " *", " /", " %"].contains(&operator);
            if !compound || name.contains(' ') || value.contains(['"', '\'']) {
                return None;
            }
            // The bracket that opens the value closes it.
            let mut depth = 1usize;
            for byte in value.bytes() {
                match byte {
                    b'(' => depth += 1,
                    b')' => depth = depth.checked_sub(1).filter(|depth| *depth > 0)?,
                    _ => {}
                }
            }
            (depth == 1).then(|| format!("{target}= {value};"))
        })();
        if let Some(written) = read {
            found.push(edit(line.start(), line.end(), written));
        }
    }
    found
}

/// `v[i] = x;` for `v = vec_set<T>(v, i, x);`, and `v[i] += x;` where the two
/// lines before bind the index and the sum under generated names.
pub(super) fn element_writes(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, last) in lines.iter().enumerate() {
        let read = (|| {
            let (list, set) = last.code.split_once(" = ")?;
            let (given, end) = generic_call(set, "vec_set<")?;
            let ([same, at, value], ";") = (&given[..], end) else {
                return None;
            };
            if !is_name(list) || list.starts_with("_if") || *same != list {
                return None;
            }
            let level = |back: usize| {
                index
                    .checked_sub(back)
                    .and_then(|at| lines.get(at))
                    .filter(|line| line.indent == last.indent)
            };
            // `let _if1 = usize_from_i64(i);` and `let _if2: T = v[i] + x;`.
            let changed = (|| {
                let place = level(2)?.code.strip_prefix("let ")?.strip_prefix(*at)?;
                let place = plain(place.strip_prefix(" = ")?.strip_suffix(';')?);
                let sum = level(1)?.code.strip_prefix("let ")?.strip_prefix(*value)?;
                let sum = sum.split_once(" = ")?.1.strip_suffix(';')?;
                generated(at)?;
                generated(value)?;
                // `v[i] += x;` where the value was read from that place
                // first, and `v[i] = w;` for any other value.
                let compound = sum
                    .strip_prefix(&format!("{list}[{place}]"))
                    .and_then(|rest| {
                        let operator = rest.get(..3).filter(|operator| {
                            [" + ", " - ", " * ", " / ", " % "].contains(operator)
                        })?;
                        Some(format!(
                            "{list}[{place}] {}= {};",
                            operator.trim(),
                            &rest[3..]
                        ))
                    });
                Some((
                    level(2)?.start(),
                    compound.unwrap_or_else(|| format!("{list}[{place}] = {sum};")),
                ))
            })();
            Some(
                changed
                    .unwrap_or_else(|| (last.start(), format!("{list}[{}] = {value};", plain(at)))),
            )
        })();
        if let Some((from, written)) = read {
            found.push(edit(from, last.end(), written));
        }
    }
    apart(found)
}

/// `let mut v = [];` for `let mut v: Vec<T> = [];`, where what is pushed shows
/// the type.
pub(super) fn empty_lists(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for line in lines(text) {
        let read = (|| {
            let (name, ty) = line.code.strip_suffix(" = [];")?.split_once(": ")?;
            let bound = name.strip_prefix("let ")?;
            let bound = bound.strip_prefix("mut ").unwrap_or(bound);
            (is_name(bound) && ty.starts_with("Vec<")).then(|| format!("{name} = [];"))
        })();
        if let Some(written) = read {
            found.push(edit(line.start(), line.end(), written));
        }
    }
    found
}

/// `for item in items {` for `for borrow item in items {`.
pub(super) fn plain_loops(text: &str) -> Vec<Edit> {
    const KEY: &str = "for borrow ";
    scan(text, KEY, true, |text, start| {
        let name = text[start + KEY.len()..].split(' ').next()?;
        let rest = &text[start + KEY.len() + name.len()..];
        (is_name(name) && rest.starts_with(" in ")).then(|| (start + KEY.len(), "for ".to_owned()))
    })
}

/// `c as i64` for `i64_from_char(c)`, `(n) as char` for `char_from_i64(n)` and
/// `v.len() as i64` for an `i64_from_usize(v.len())` that has to stay.
pub(super) fn casts(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    let keys = [
        ("i64_from_char(", "i64"),
        ("char_from_i64(", "char"),
        ("i64_from_usize(", "i64"),
    ];
    for (key, ty) in keys {
        found.extend(scan(text, key, true, |text, start| {
            let (given, end) = arguments(text, start + key.len())?;
            let [value] = given[..] else {
                return None;
            };
            // A name, a character, or a chain such as `v.len()`.
            let atom = is_name(value)
                || (value.starts_with('\'') && value.ends_with('\'') && value.len() <= 4)
                || (key == "i64_from_usize(" && !value.contains(' ') && !value.starts_with('-'));
            let written = if atom {
                format!("{value} as {ty}")
            } else {
                format!("({value}) as {ty}")
            };
            Some((end, written))
        }));
    }
    apart(found)
}

/// `"#".repeat(3)` for `string_repeat("#", 3)`: the method on a text literal.
pub(super) fn literal_repeats(text: &str) -> Vec<Edit> {
    const KEY: &str = "string_repeat(";
    scan(text, KEY, true, |text, start| {
        let (given, end) = arguments(text, start + KEY.len())?;
        let [literal, count] = given[..] else {
            return None;
        };
        let plain = literal.len() >= 2
            && literal.starts_with('"')
            && literal.ends_with('"')
            && !literal[1..literal.len() - 1].contains(['"', '\\']);
        plain.then(|| (end, format!("{literal}.repeat({count})")))
    })
}

/// `2` for `2usize`, where the place shows that a size is meant.
pub(super) fn sizes(text: &str) -> Vec<Edit> {
    const MARK: &str = "usize";
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for (at, _) in text.match_indices(MARK) {
        let digits = bytes[..at]
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let before = at.checked_sub(digits + 1).map(|before| bytes[before]);
        let after = bytes.get(at + MARK.len()).copied();
        let whole = !before.is_some_and(|byte| is_word(byte) || byte == b'.')
            && !after.is_some_and(is_word);
        if digits > 0 && whole {
            found.push(edit(at, at + MARK.len(), String::new()));
        }
    }
    found
}

/// `} else if c { … }` for `} else { if c { … } }`, where the `if` is all that
/// the block holds; the chains inside it go the same way.
pub(super) fn else_ifs(text: &str) -> Vec<Edit> {
    const KEY: &str = "} else { if ";
    scan(text, KEY, false, |text, start| {
        let open = start + "} else ".len();
        let close = close_of(text, open)?;
        let inner = text[open + 1..close].trim();
        if inner.contains('\n') {
            return None;
        }
        // `if c { … }`, then `else if c { … }` any number of times, then
        // `else { … }` or nothing.
        let mut at = 0;
        loop {
            let block = at + inner[at..].find('{')?;
            let end = close_of(inner, block)? + 1;
            let rest = &inner[end..];
            if rest.is_empty() {
                break;
            }
            if rest.starts_with(" else if ") {
                at = end;
                continue;
            }
            let last = end + rest.strip_prefix(" else ").map(|_| " else ".len())?;
            if !inner[last..].starts_with('{') || close_of(inner, last)? + 1 != inner.len() {
                return None;
            }
            break;
        }
        let inner = rewritten(inner, &else_ifs(inner));
        Some((close + 1, format!("}} else {inner}")))
    })
}

/// `const SIZE: i64 = 5;` and `SIZE` for `fn SIZE() -> i64 { 5 }` and
/// `SIZE()`. The declarations and every use change together or not at all, so
/// this kind has one place.
pub(super) fn constants(text: &str) -> Vec<Edit> {
    let lines = lines(text);
    let mut whole = String::new();
    let mut copied = 0;
    let mut names = Vec::new();
    for (index, head) in lines.iter().enumerate() {
        let read = (|| {
            let (name, ty) = head.code.strip_prefix("fn ")?.split_once("() -> ")?;
            let capital = name.starts_with(|first: char| first.is_ascii_uppercase())
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
            let [open, value, close] = lines.get(index + 1..index + 4)? else {
                return None;
            };
            let shaped = head.indent == 0
                && (open.indent, open.code) == (0, "{")
                && value.indent == 4
                && (close.indent, close.code) == (0, "}");
            (capital && shaped && !value.code.ends_with(';')).then(|| {
                let written = format!("const {name}: {ty} = {};", value.code);
                (name, written, close.end())
            })
        })();
        if let Some((name, written, end)) = read {
            whole.push_str(&text[copied..head.at]);
            whole.push_str(&written);
            copied = end;
            names.push(name);
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    whole.push_str(&text[copied..]);
    for name in names {
        let call = format!("{name}()");
        let mut plain = String::with_capacity(whole.len());
        let mut from = 0;
        while let Some(offset) = whole[from..].find(&call) {
            let at = from + offset;
            let before = at.checked_sub(1).map(|before| whole.as_bytes()[before]);
            let used = !before.is_some_and(|byte| is_word(byte) || byte == b'.');
            plain.push_str(&whole[from..at]);
            plain.push_str(if used { name } else { &call });
            from = at + call.len();
        }
        plain.push_str(&whole[from..]);
        whole = plain;
    }
    changed(text, &whole)
}

/// The statements of `text` that end in `;` on their line, in a block of one
/// line too: where each begins, and its text with the `;`.
fn statements(text: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    for start in starts(text) {
        let Some(length) = end_at(&text[start..], b";") else {
            continue;
        };
        if text.as_bytes().get(start + length) == Some(&b';') {
            found.push((start, &text[start..=start + length]));
        }
    }
    found
}

/// `if let Some(x) = v.pop() {` for the `if` that asks whether the list holds
/// an element, names the last one and takes it off, and
/// `v.pop().unwrap_or(d)` where that `if` is a value. The parser takes names
/// for a `pop`, so the lines after it read back only together with it.
pub(super) fn popped(text: &str) -> Vec<Edit> {
    const KEY: &str = "if vec_len<";
    scan(text, KEY, true, |text, start| {
        let rest = &text[start + KEY.len()..];
        let (ty, rest) = rest.split_once(">(")?;
        let (list, rest) = rest.split_once(')')?;
        if !is_name(list) || ty.contains([';', '{', '\n']) {
            return None;
        }
        let rest = rest.strip_prefix(" != 0usize { let ")?;
        let (name, rest) = rest.split_once(" = ")?;
        let taken = format!(
            "vec_get<{ty}>({list}, vec_len<{ty}>({list}) - 1usize); {list} = vec_pop<{ty}>({list}); "
        );
        let rest = rest.strip_prefix(taken.as_str())?;
        if !is_name(name) {
            return None;
        }
        let body = text.len() - rest.len();
        let value = generated(name)
            .filter(|(_, after)| after.is_empty())
            .and_then(|_| rest.strip_prefix(name)?.strip_prefix(" } else { "));
        match value {
            Some(otherwise) => {
                let open = text.len() - otherwise.len() - 2;
                let close = close_of(text, open)?;
                let fallback = text[open + 1..close].trim();
                (!fallback.contains([';', '{', '\n']))
                    .then(|| (close + 1, format!("{list}.pop().unwrap_or({fallback})")))
            }
            None => Some((body, format!("if let Some({name}) = {list}.pop() {{ "))),
        }
    })
}

/// `v[i].f` for `vec_field<T>(v, i, "f")`, and `v[i].f = x;` for
/// `v = vec_update_field<T>(v, i, x, "f");`.
pub(super) fn element_fields(text: &str) -> Vec<Edit> {
    const READ: &str = "vec_field<";
    const WRITE: &str = "vec_update_field<";
    let field = |quoted: &str| {
        let name = quoted.strip_prefix('"')?.strip_suffix('"')?;
        is_name(name).then(|| name.to_owned())
    };
    let mut found = Vec::new();
    for (start, code) in statements(text) {
        let written = (|| {
            let (list, value) = code.split_once(" = ")?;
            let (given, end) = generic_call(value, WRITE)?;
            let ([same, at, value, name], ";") = (&given[..], end) else {
                return None;
            };
            (is_name(list) && *same == list)
                .then(|| field(name))
                .flatten()
                .map(|name| format!("{list}[{}].{name} = {value};", plain(at)))
        })();
        if let Some(written) = written {
            found.push(edit(start, start + code.len(), written));
        }
    }
    found.extend(scan(text, READ, true, |text, start| {
        let (given, rest) = generic_call(&text[start..], READ)?;
        let [list, at, name] = given[..] else {
            return None;
        };
        let written = format!("{list}[{}].{}", plain(at), field(name)?);
        is_name(list).then(|| (text.len() - rest.len(), written))
    }));
    apart(found)
}

/// `v[i].f += x;` for `v[i].f = v[i].f + (x);`: the compound assignment of a
/// place that is no name alone.
pub(super) fn place_sums(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    let mut previous = None;
    for (start, code) in statements(text) {
        let prior = previous.replace((start, code));
        let written = (|| {
            let (target, value) = code.split_once(" = ")?;
            if !target.contains('[') || target.starts_with("let ") {
                return None;
            }
            // A field update stages the sum before it writes the element.
            // Recover only adjacent statements with the exact same temporary
            // and target. The usual canonical read-back checks the combined edit.
            let (from, value) = if let Some((name, ";")) = generated(value) {
                let (from, binding) = prior?;
                if !text.get(from + binding.len()..start)?.trim().is_empty() {
                    return None;
                }
                let (bound, sum) = binding.strip_prefix("let ")?.split_once(" = ")?;
                if bound != name {
                    return None;
                }
                (from, sum)
            } else {
                (start, value)
            };
            let rest = value.strip_prefix(target)?.strip_suffix(';')?;
            let operator = rest
                .get(..3)
                .filter(|operator| [" + ", " - ", " * ", " / ", " % "].contains(operator))?;
            let mut value = &rest[3..];
            // `(x)` around all of the value.
            if let Some((given, end)) = value.strip_prefix('(').and_then(|_| arguments(value, 1)) {
                if let ([whole], true) = (&given[..], end == value.len()) {
                    value = *whole;
                }
            }
            Some(edit(
                from,
                start + code.len(),
                format!("{target} {}= {value};", operator.trim()),
            ))
        })();
        if let Some(written) = written {
            found.push(written);
        }
    }
    apart(found)
}

/// A character among the values of a format without `string_from_char`,
/// `match f(x)` for `match own f(x)`, and `|x| e` for `fn(x: T) -> U { e }`.
pub(super) fn plain_values(text: &str) -> Vec<Edit> {
    const TEXT: &str = "string_from_char(";
    const OWN: &str = "match own ";
    const CLOSURE: &str = "fn(";
    let mut found = scan(text, TEXT, true, |text, start| {
        let (given, end) = arguments(text, start + TEXT.len())?;
        let [value] = given[..] else {
            return None;
        };
        is_name(value).then(|| (end, value.to_owned()))
    });
    found.extend(scan(text, OWN, true, |_, start| {
        Some((start + OWN.len(), "match ".to_owned()))
    }));
    found.extend(scan(text, CLOSURE, true, |text, start| {
        let (given, end) = arguments(text, start + CLOSURE.len())?;
        let [parameter] = given[..] else {
            return None;
        };
        let (name, _) = parameter.split_once(": ")?;
        let open = end + text[end..].strip_prefix(" -> ")?.find(" { ")? + " -> ".len() + 1;
        if text[end..open].contains(['\n', ';', '(']) || !is_name(name) {
            return None;
        }
        let close = close_of(text, open)?;
        let body = text[open + 1..close].trim();
        (!body.contains([';', '{', '\n'])).then(|| (close + 1, format!("|{name}| {body}")))
    }));
    apart(found)
}

/// One place for all of `whole` where it is another text than `text`: from
/// the first byte that changes to the last one.
fn changed(text: &str, whole: &str) -> Vec<Edit> {
    if text == whole {
        return Vec::new();
    }
    let same = |a: &[u8], b: &[u8]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let front = same(text.as_bytes(), whole.as_bytes());
    let back = text.as_bytes()[front..]
        .iter()
        .rev()
        .zip(whole.as_bytes()[front..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    vec![edit(
        front,
        text.len() - back,
        whole[front..whole.len() - back].to_owned(),
    )]
}

const TUPLE_FIELDS: [&str; 4] = ["first", "second", "third", "fourth"];

/// The record of a tuple as `text` declares it: from its `@id` line to behind
/// the blank line after it, its name and the types of its fields.
struct TupleRecord<'a> {
    from: usize,
    to: usize,
    name: &'a str,
    types: Vec<&'a str>,
}

fn tuple_records(text: &str) -> Vec<TupleRecord<'_>> {
    let lines = lines(text);
    let mut found = Vec::new();
    for (index, head) in lines.iter().enumerate() {
        let read = (|| {
            let name = head.code.strip_prefix("record ")?.strip_suffix(" {")?;
            if head.indent != 0 || !name.starts_with("Tuple") || !is_name(name) {
                return None;
            }
            let mut types = Vec::new();
            let mut at = index + 1;
            loop {
                let line = lines.get(at)?;
                if (line.indent, line.code) == (0, "}") {
                    break;
                }
                if !line.code.starts_with("@id(") {
                    let field = TUPLE_FIELDS.get(types.len())?;
                    let ty = line.code.strip_prefix(field)?.strip_prefix(": ")?;
                    types.push(ty.strip_suffix(',')?);
                }
                at += 1;
            }
            let first = index
                .checked_sub(1)
                .and_then(|before| lines.get(before))
                .filter(|line| line.indent == 0 && line.code.starts_with("@id("))
                .unwrap_or(head);
            let mut to = lines[at].end();
            for _ in 0..2 {
                to += usize::from(text.as_bytes().get(to) == Some(&b'\n'));
            }
            (types.len() >= 2).then_some(TupleRecord {
                from: first.at,
                to,
                name,
                types,
            })
        })();
        found.extend(read);
    }
    found
}

/// The values of `records` in `text` as tuples.
fn tuples_in(text: &str, records: &[TupleRecord<'_>]) -> Vec<Edit> {
    let mut found = Vec::new();
    for record in records {
        let key = format!("{} {{ ", record.name);
        found.extend(scan(text, &key, true, |text, start| {
            let open = start + key.len() - 2;
            let close = close_of(text, open)?;
            let inner = text[open + 1..close].trim();
            let count = record.types.len();
            let mut values = Vec::new();
            let mut rest = inner;
            for (index, field) in TUPLE_FIELDS.iter().take(count).enumerate() {
                let value = rest.strip_prefix(*field)?.strip_prefix(": ")?;
                let length = end_at(value, b",")?;
                let (value, behind) = value.split_at(length);
                values.push(rewritten(value, &tuples_in(value, records)));
                rest = if index + 1 < count {
                    behind.strip_prefix(", ")?
                } else {
                    behind
                };
            }
            (values.len() == count && rest.is_empty())
                .then(|| (close + 1, format!("({})", values.join(", "))))
        }));
    }
    apart(found)
}

/// `(a, b)` for `TupleI64I64 { first: a, second: b }`, the value of a tuple.
pub(super) fn tuple_values(text: &str) -> Vec<Edit> {
    tuples_in(text, &tuple_records(text))
}

/// `(i64, i64)` for `TupleI64I64` and no declaration of that record, where no
/// value of it is written as a record: all of them together or none, so this
/// kind has one place.
pub(super) fn tuple_types(text: &str) -> Vec<Edit> {
    let records = tuple_records(text);
    let named = |text: &str, name: &str, from: usize| {
        let at = from + text[from..].find(name)?;
        let before = at.checked_sub(1).map(|before| text.as_bytes()[before]);
        let behind = text.as_bytes().get(at + name.len()).copied();
        let alone = !before.is_some_and(is_word) && !behind.is_some_and(is_word);
        Some((at, alone))
    };
    // Without the declarations, the last first.
    let mut whole = text.to_owned();
    let mut gone = Vec::new();
    for record in records.iter().rev() {
        let outside = [&text[..record.from], &text[record.to..]];
        let value = format!("{} {{", record.name);
        if outside.iter().any(|part| part.contains(&value)) {
            continue;
        }
        whole.replace_range(record.from..record.to, "");
        gone.push(record);
    }
    // A type may hold another tuple, so once more for each record.
    for _ in 0..gone.len() {
        for record in &gone {
            let ty = format!("({})", record.types.join(", "));
            let mut from = 0;
            while let Some((at, alone)) = named(&whole, record.name, from) {
                if alone {
                    whole.replace_range(at..at + record.name.len(), &ty);
                    from = at + ty.len();
                } else {
                    from = at + record.name.len();
                }
            }
        }
    }
    changed(text, &whole)
}
