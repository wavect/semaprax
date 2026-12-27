//! `fmt` keeps the small forms: `x += 1`, `a + b`, `Some(x)`, `v.len()`,
//! `[1, 2]`, `if let`.
//!
//! ```text
//! total = total + n;                                   total += n;
//! string_concat(string_concat(a, ", "), b)             a + ", " + b
//! Option<i64>::Some { value: n }                       Some(n)
//! Result::Err { error: e }                             Err(e)
//! vec_len<i64>(v)   map_get_or<string, i64>(m, k, 0)   v.len()   m.get_or(k, 0)
//! vec_of<i64>(1, 2)   vec_get<i64>(v, i)               [1, 2]   v[i]
//! m = map_set<string, i64>(m, k, 1);                   m.insert(k, 1);
//! let _if1 = match found { P => { a; 0 }, _ => { 0 }, };   if let P = found { a; }
//! { let mut _if1 = ""; for _if3 in s { … - 32 … } … }  string_to_upper(s)
//! { let _if1 = arg_utf8(0usize); string_from_str(_if1) }   arg_utf8(0usize)
//! string_as_str(name)   str"lit"                       name   "lit"
//! ```
//!
//! `generated_names` holds the kinds that read a form with a generated name:
//! a tuple, a write into a map, an `if let` with a value, `env_get_or`.
//! `method_forms` holds `text.split(",")` and its kin, `a..=b`, the arm of a
//! `match` without a value and the early `return`; `match_forms` holds the
//! `match` that gives a variant or assigns; `text_forms` holds what a
//! text that is read, an index and a number between two types take;
//! `uses_lines` holds the `uses` that a single file derives.
//!
//! Each kind reads the text of a program and names the places where a shorter
//! spelling may stand. It decides nothing and knows no type: the caller keeps
//! a place only when a parse of the result prints the text it was made from,
//! byte for byte. What is kept is a function of that text alone, so two files
//! of one program are printed alike. All places are tried at once; when that
//! does not fit, the kinds are tried by halves, and a kind that does not fit
//! by the halves of its places, so one `+` that the parser reads as
//! arithmetic does not lose the others. The declarations of a file are
//! searched side by side: one parse answers for each of them. One file takes
//! at most [`PARSES`] parses here, and a large file fewer.

use super::printed_lines::Cursor;

/// The parses one file may take here.
pub(super) const PARSES: usize = 40;

/// The bytes of candidates that one file may have parsed here: a file larger
/// than `BYTES / PARSES` takes fewer parses, and no file fewer than [`LEAST`].
const BYTES: usize = 1_000_000;

/// The parses that the largest file may still take here.
const LEAST: usize = 8;

/// The most parses that `side_by_side` gives the places of one kind, beside
/// the last one that checks them together: 256 places of one declaration are
/// told apart, and more stay long.
const ROUNDS: usize = 9;

/// A place of a text and what may stand there.
pub(super) struct Edit {
    from: usize,
    to: usize,
    text: String,
}

pub(super) fn edit(from: usize, to: usize, text: String) -> Edit {
    Edit { from, to, text }
}

/// `text` with the edits that `kept` marks; they are in order and apart.
fn applied(text: &str, edits: &[Edit], kept: &[bool]) -> String {
    let mut output = String::with_capacity(text.len());
    let mut copied = 0;
    for (place, _) in edits.iter().zip(kept).filter(|(_, kept)| **kept) {
        output.push_str(&text[copied..place.from]);
        output.push_str(&place.text);
        copied = place.to;
    }
    output.push_str(&text[copied..]);
    output
}

/// The edits in order, without one that begins inside the one before it.
pub(super) fn apart(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.sort_by_key(|place| place.from);
    let mut end = 0;
    edits.retain(|place| {
        let free = place.from >= end;
        if free {
            end = place.to;
        }
        free
    });
    edits
}

/// `text` with every one of `edits`.
pub(super) fn rewritten(text: &str, edits: &[Edit]) -> String {
    applied(text, edits, &vec![true; edits.len()])
}

/// `text` with every place of `kind`.
fn inner(text: &str, kind: Kind) -> String {
    rewritten(text, &kind(text))
}

pub(super) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

pub(super) fn is_name(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(is_word) && !text.as_bytes()[0].is_ascii_digit()
}

/// Where the value that begins `text` ends: at one of `stops` outside every
/// bracket and literal, at the closing bracket of an outer level, or at the
/// end. `None` in a text of several lines or with an open literal.
pub(super) fn end_at(text: &str, stops: &[u8]) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            quote @ (b'"' | b'\'') => {
                at += 1;
                while *bytes.get(at)? != quote {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return Some(at),
            b')' | b']' | b'}' => depth -= 1,
            b'\n' => return None,
            byte if depth == 0 && stops.contains(&byte) => return Some(at),
            _ => {}
        }
        at += 1;
    }
    (depth == 0).then_some(at)
}

/// The parts of `text` between the blanks outside every bracket and literal.
pub(super) fn top_words(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut from = 0;
    loop {
        let Some(end) = end_at(&text[from..], b" ") else {
            return Vec::new();
        };
        words.push(&text[from..from + end]);
        if text.as_bytes().get(from + end) != Some(&b' ') {
            // A closing bracket that nothing here opened ends no word.
            return if from + end == text.len() {
                words
            } else {
                Vec::new()
            };
        }
        from += end + 1;
    }
}

/// The places where `key` stands and `read` reads a shorter spelling. With
/// `whole`, `key` begins a name: no letter, `:` or `.` stands before it.
pub(super) fn scan(
    text: &str,
    key: &str,
    whole: bool,
    read: impl Fn(&str, usize) -> Option<(usize, String)>,
) -> Vec<Edit> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = text[from..].find(key) {
        let start = from + offset;
        let before = start.checked_sub(1).map(|at| text.as_bytes()[at]);
        // The `.` of a method stands before a name; the `..` of a range does not.
        let range = text[..start].ends_with("..");
        let inside = whole
            && before.is_some_and(|byte| is_word(byte) || byte == b':' || (byte == b'.' && !range));
        match (!inside).then(|| read(text, start)).flatten() {
            Some((end, written)) if end > start => {
                found.push(edit(start, end, written));
                from = end;
            }
            _ => from = start + key.len(),
        }
    }
    found
}

/// Where a statement may begin: the first letter of a line, and behind
/// `{ `, `; ` and `} `.
pub(super) fn starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut fresh = true;
    for (at, byte) in bytes.iter().enumerate() {
        if fresh && *byte != b' ' {
            found.push(at);
        }
        fresh = *byte == b'\n' || (fresh && *byte == b' ');
        if matches!(byte, b'{' | b';' | b'}') && bytes.get(at + 1) == Some(&b' ') {
            found.push(at + 2);
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

/// Behind the `>` that closes the type arguments opening at `open`.
fn after_types(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, byte) in text.bytes().enumerate().skip(open) {
        match byte {
            b'<' => depth += 1,
            b'>' if depth <= 1 => return Some(at + 1),
            b'>' => depth -= 1,
            b'(' | b')' | b'{' | b'}' | b';' | b'"' | b'\n' => return None,
            _ => {}
        }
    }
    None
}

/// The arguments of the call whose `(` stands before `at`, and where the call
/// ends. The `,` between type arguments ends none.
pub(super) fn arguments(text: &str, mut at: usize) -> Option<(Vec<&str>, usize)> {
    let mut found = Vec::new();
    loop {
        let mut end = end_at(&text[at..], b",")?;
        while text.as_bytes().get(at + end) == Some(&b',') {
            let before = &text[at..at + end];
            let types = before.rfind('<').is_some_and(|open| {
                before[..open].bytes().next_back().is_some_and(is_word)
                    && before[open + 1..]
                        .bytes()
                        .all(|byte| is_word(byte) || b", <>".contains(&byte))
            });
            if !types {
                break;
            }
            end += 1 + end_at(&text[at + end + 1..], b",")?;
        }
        found.push(text[at..at + end].trim());
        match *text.as_bytes().get(at + end)? {
            b')' => return Some((found, at + end + 1)),
            b',' => at += end + 1,
            _ => return None,
        }
    }
}

/// The arguments of `name<…>(…)` at `start`, and where the call ends.
pub(super) fn generic<'a>(
    text: &'a str,
    start: usize,
    name: &str,
) -> Option<(Vec<&'a str>, usize)> {
    let open = after_types(text, start + name.len())?;
    if text.as_bytes().get(open) != Some(&b'(') {
        return None;
    }
    arguments(text, open + 1)
}

/// `string_to_upper(s)` and `string_to_lower(s)` for the loop over the
/// characters that spells one.
fn cases(text: &str) -> Vec<Edit> {
    scan(text, "{ let mut ", false, |text, start| {
        let mut cursor = Cursor { text, at: start };
        cursor.eat("{ let mut ")?;
        let built = cursor.name()?;
        cursor.eat(" = \"\"; for ")?;
        let each = cursor.name()?;
        cursor.eat(" in ")?;
        let rest = &text[cursor.at..];
        let subject = &rest[..rest.find(" { let ")?];
        if end_at(subject, b"") != Some(subject.len()) {
            return None;
        }
        cursor.at += subject.len();
        cursor.eat(" { let ")?;
        let code = cursor.name()?;
        cursor.eat(&format!(
            " = i64_from_char({each}); {built} = string_concat({built}, string_from_char(char_from_i64(if {code} < "
        ))?;
        let tail = |low: u8, high: u8, step: char| {
            format!(
                "{low} {{ {code} }} else {{ if {code} > {high} {{ {code} }} else {{ {code} {step} 32 }} }}))); 0 }} string_concat({built}, \"\") }}"
            )
        };
        let function = if cursor.eat(&tail(97, 122, '-')).is_some() {
            "string_to_upper"
        } else {
            cursor.eat(&tail(65, 90, '+'))?;
            "string_to_lower"
        };
        Some((cursor.at, format!("{function}({subject})")))
    })
}

/// The block at `start` that names the view of `arg_utf8(index)` and calls
/// a function with it: the index, the function, its further arguments with
/// their `,`, and where the block ends.
fn argument_block(text: &str, start: usize) -> Option<(&str, &str, &str, usize)> {
    let mut cursor = Cursor { text, at: start };
    cursor.eat("{ let ")?;
    let view = cursor.name()?;
    cursor.eat(" = arg_utf8(")?;
    let rest = &text[cursor.at..];
    let index = &rest[..end_at(rest, b"")?];
    cursor.at += index.len();
    cursor.eat("); ")?;
    let function = cursor.name()?;
    cursor.eat(&format!("({view}"))?;
    let rest = &text[cursor.at..];
    let further = if rest.starts_with(',') {
        &rest[..end_at(rest, b"")?]
    } else {
        ""
    };
    cursor.at += further.len();
    cursor.eat(") }")?;
    Some((index, function, further, cursor.at))
}

/// `arg_utf8(i)` for the block that copies its view, where the text is
/// declared a `string`.
fn arguments_owned(text: &str) -> Vec<Edit> {
    scan(text, "{ let _if", false, |text, start| {
        let (index, function, further, end) = argument_block(text, start)?;
        (function == "string_from_str" && further.is_empty())
            .then(|| (end, format!("arg_utf8({index})")))
    })
}

/// `f(arg_utf8(i), …)` for the block that names the view first.
fn arguments_read(text: &str) -> Vec<Edit> {
    scan(text, "{ let _if", false, |text, start| {
        let (index, function, further, end) = argument_block(text, start)?;
        Some((end, format!("{function}(arg_utf8({index}){further})")))
    })
}

/// The body of a block that ends in the value `0`, without that value.
fn without_value(block: &str) -> Option<&str> {
    let block = block.trim_end();
    if block == "0" {
        Some("")
    } else if block.ends_with("; 0") || block.ends_with("} 0") {
        Some(&block[..block.len() - 2])
    } else {
        block.ends_with(';').then_some(block)
    }
}

/// `if let P = x { … } else { … }` for the `match` of two arms that spells it.
fn if_lets(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for start in starts(text) {
        let mut cursor = Cursor { text, at: start };
        let read = (|| {
            if cursor.eat("let ").is_some() {
                cursor.name().filter(|name| name.starts_with("_if"))?;
                cursor.eat(" = ")?;
            }
            cursor.eat("match ")?;
            let from = cursor.at;
            let mut open = from;
            let subject = loop {
                open += text[open..].find(" { ")?;
                let subject = &text[from..open];
                if end_at(subject, b"") == Some(subject.len()) {
                    break subject;
                }
                open += 1;
            };
            cursor.at = open + 3;
            let rest = &text[cursor.at..];
            let pattern = &rest[..rest.find(" => { ")?];
            if end_at(pattern, b",") != Some(pattern.len()) {
                return None;
            }
            cursor.at += pattern.len() + 6;
            let rest = &text[cursor.at..];
            let body = &rest[..end_at(rest, b"")?];
            cursor.at += body.len();
            cursor.eat("}, _ => { ")?;
            let rest = &text[cursor.at..];
            let other = &rest[..end_at(rest, b"")?];
            cursor.at += other.len();
            cursor.eat("}, };")?;
            let (body, other) = (without_value(body)?, without_value(other)?);
            let blank = if body.is_empty() { "" } else { " " };
            let mut written = format!("if let {pattern} = {subject} {{ {body}{blank}}}");
            if !other.is_empty() {
                written.push_str(&format!(" else {{ {other} }}"));
            }
            Some((cursor.at, written))
        })();
        if let Some((end, written)) = read {
            found.push(edit(start, end, written));
        }
    }
    apart(found)
}

/// `Option::Some` for `Option<i64>::Some`: the short constructors follow.
fn typed(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    for head in ["Option<", "Result<"] {
        found.extend(scan(text, head, true, |text, start| {
            let end = after_types(text, start + head.len() - 1)?;
            text[end..]
                .starts_with("::")
                .then(|| (end, head[..head.len() - 1].to_owned()))
        }));
    }
    apart(found)
}

/// `Some(x)`, `None`, `Ok(x)` and `Err(e)`, as values and as patterns.
fn options(text: &str) -> Vec<Edit> {
    const WRAPPED: [(&str, &str); 3] = [
        ("Option::Some { value: ", "Some("),
        ("Result::Ok { value: ", "Ok("),
        ("Result::Err { error: ", "Err("),
    ];
    const NONE: &str = "Option::None {}";
    let mut found = scan(text, NONE, true, |_, start| {
        Some((start + NONE.len(), "None".to_owned()))
    });
    for (key, short) in WRAPPED {
        found.extend(scan(text, key, true, |text, start| {
            let from = start + key.len();
            let end = from + end_at(&text[from..], b"")?;
            let value = text[from..end].strip_suffix(' ')?;
            (text.as_bytes().get(end) == Some(&b'}'))
                .then(|| (end + 1, format!("{short}{})", inner(value, options))))
        }));
    }
    apart(found)
}

/// The `a + b` of the `string_concat(a, b)` at `start`, and where that ends.
fn concat_at(text: &str, start: usize) -> Option<(usize, String)> {
    const CALL: &str = "string_concat(";
    let (sides, end) = arguments(text, start + CALL.len())?;
    let [left, right] = sides[..] else {
        return None;
    };
    let side = |operand: &str, first: bool| {
        if operand.starts_with(CALL) {
            if let Some((end, chain)) = concat_at(operand, 0) {
                if end == operand.len() {
                    return Some(if first { chain } else { format!("({chain})") });
                }
            }
        }
        let written = inner(operand, concats);
        (top_words(&written).len() == 1).then_some(written)
    };
    Some((
        end,
        format!("{} + {}", side(left, true)?, side(right, false)?),
    ))
}

fn concats(text: &str) -> Vec<Edit> {
    scan(text, "string_concat(", true, concat_at)
}

/// `receiver.short(rest)` for `function<…>(receiver, rest)` on a name.
fn method(text: &str, function: &str, short: &str) -> Vec<Edit> {
    scan(text, &format!("{function}<"), true, |text, start| {
        let (found, end) = generic(text, start, function)?;
        let (receiver, rest) = found.split_first()?;
        is_name(receiver).then(|| (end, format!("{receiver}.{short}({})", rest.join(", "))))
    })
}

fn lengths(text: &str) -> Vec<Edit> {
    method(text, "vec_len", "len")
}

fn map_lengths(text: &str) -> Vec<Edit> {
    method(text, "map_len", "len")
}

fn reads_or(text: &str) -> Vec<Edit> {
    method(text, "map_get_or", "get_or")
}

/// `[a, b]` for `vec_of<T>(a, b)`.
fn lists(text: &str) -> Vec<Edit> {
    scan(text, "vec_of<", true, |text, start| {
        let (found, end) = generic(text, start, "vec_of")?;
        let elements: Vec<String> = found
            .iter()
            .filter(|element| !element.is_empty())
            .map(|element| inner(element, lists))
            .collect();
        Some((end, format!("[{}]", elements.join(", "))))
    })
}

/// `v[i]` for `vec_get<T>(v, i)` on a name.
fn indexed(text: &str) -> Vec<Edit> {
    scan(text, "vec_get<", true, |text, start| {
        let (found, end) = generic(text, start, "vec_get")?;
        let [list, index] = found[..] else {
            return None;
        };
        is_name(list).then(|| (end, format!("{list}[{index}]")))
    })
}

/// The name, with its fields, that the statement at `start` assigns to, and
/// where the value begins.
pub(super) fn assigned(text: &str, start: usize) -> Option<(&str, usize)> {
    let rest = &text[start..];
    let length = rest
        .bytes()
        .take_while(|byte| is_word(*byte) || *byte == b'.')
        .count();
    (length > 0 && rest[length..].starts_with(" = ")).then(|| (&rest[..length], start + length + 3))
}

/// `m.insert(k, x);` for `m = map_set<K, V>(m, k, x);`.
fn inserts(text: &str) -> Vec<Edit> {
    const CALL: &str = "map_set";
    let mut found = Vec::new();
    for start in starts(text) {
        let Some((map, value)) = assigned(text, start) else {
            continue;
        };
        if !text[value..].starts_with("map_set<") {
            continue;
        }
        let Some((given, end)) = generic(text, value, CALL) else {
            continue;
        };
        if let [first, key, element] = given[..] {
            if first == map && text.as_bytes().get(end) == Some(&b';') {
                found.push(edit(start, end, format!("{map}.insert({key}, {element})")));
            }
        }
    }
    apart(found)
}

/// `x += y;` for `x = x + y;`, where the rest binds at least as tightly.
fn assigns(text: &str) -> Vec<Edit> {
    const TIGHT: [&str; 3] = ["*", "/", "%"];
    let mut found = Vec::new();
    for start in starts(text) {
        let Some((target, from)) = assigned(text, start) else {
            continue;
        };
        let Some(length) = end_at(&text[from..], b";") else {
            continue;
        };
        if text.as_bytes().get(from + length) != Some(&b';') {
            continue;
        }
        let value = &text[from..from + length];
        let words = top_words(value);
        if words.len() < 3 || words.len().is_multiple_of(2) || words[0] != target {
            continue;
        }
        let operator = words[1];
        let sum = operator == "+" || operator == "-";
        if !(sum || TIGHT.contains(&operator)) || (!sum && words.len() > 3) {
            continue;
        }
        if words
            .iter()
            .skip(3)
            .step_by(2)
            .any(|later| !TIGHT.contains(later))
        {
            continue;
        }
        let rest = &value[target.len() + 3..];
        found.push(edit(
            start,
            from + length,
            format!("{target} {operator}= {rest}"),
        ));
    }
    apart(found)
}

/// A name for `string_as_str(name)`, where the parser takes the view itself.
fn views(text: &str) -> Vec<Edit> {
    const CALL: &str = "string_as_str(";
    scan(text, CALL, true, |text, start| {
        let rest = &text[start + CALL.len()..];
        let name = &rest[..rest.find(')')?];
        is_name(name).then(|| (start + CALL.len() + name.len() + 1, name.to_owned()))
    })
}

/// `"lit"` for `str"lit"`, where the parser takes the view itself.
fn literals(text: &str) -> Vec<Edit> {
    const MARK: &str = "str\"";
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = text[from..].find(MARK) {
        let start = from + offset;
        let before = start.checked_sub(1).map(|at| text.as_bytes()[at]);
        if !before.is_some_and(|byte| is_word(byte) || byte == b'"') {
            found.push(edit(start, start + 3, String::new()));
        }
        from = start + MARK.len();
    }
    found
}

/// A kind: the places of `text` where a shorter spelling may stand.
type Kind = fn(&str) -> Vec<Edit>;

const KINDS: [Kind; 64] = [
    // Before every kind that writes a statement of its block another way.
    super::generated_names::filled_cases,
    super::first_forms::popped,
    super::first_forms::pushes,
    super::first_forms::list_names,
    super::first_forms::zipped,
    super::first_forms::cell_writes,
    super::first_forms::cells,
    super::first_forms::filled,
    super::first_forms::plain_calls,
    super::first_forms::loop_ends,
    super::generated_names::environment,
    super::generated_names::tuples,
    super::generated_names::map_writes,
    super::generated_names::row_writes,
    super::generated_names::valued_if_lets,
    cases,
    arguments_owned,
    arguments_read,
    if_lets,
    typed,
    options,
    concats,
    lengths,
    map_lengths,
    reads_or,
    lists,
    indexed,
    inserts,
    assigns,
    super::text_forms::owned_texts,
    views,
    literals,
    super::method_forms::methods,
    super::method_forms::inclusive_ranges,
    super::match_forms::variant_matches,
    super::match_forms::assigned_matches,
    super::method_forms::arm_values,
    super::match_forms::bare_arms,
    super::match_forms::match_ends,
    super::text_forms::named_literals,
    super::text_forms::text_elements,
    super::text_forms::plain_indexes,
    super::text_forms::text_lengths,
    super::text_forms::text_holds,
    super::text_forms::floats,
    super::text_forms::signed_sizes,
    super::text_forms::sorts,
    super::method_forms::returns,
    super::generated_names::loop_values,
    super::first_forms::plain_sums,
    super::first_forms::element_writes,
    super::first_forms::empty_lists,
    super::first_forms::plain_loops,
    super::first_forms::casts,
    super::first_forms::literal_repeats,
    super::first_forms::sizes,
    super::first_forms::else_ifs,
    super::first_forms::constants,
    super::first_forms::element_fields,
    super::first_forms::place_sums,
    super::first_forms::plain_values,
    super::first_forms::tuple_values,
    super::first_forms::tuple_types,
    super::uses_lines::derived_uses,
];

/// The byte check: the text with everything of a candidate, and the text it
/// has to equal.
struct Check<'a> {
    written: &'a dyn Fn(&str) -> Option<String>,
    explicit: &'a str,
}

impl Check<'_> {
    fn fits(&self, candidate: &str) -> bool {
        (self.written)(candidate).as_deref() == Some(self.explicit)
    }
}

/// The parses that the small forms of a text of `length` bytes may take: the
/// most for a small file, and fewer as the file grows, so the bytes parsed
/// for one file stay bounded.
fn parses(length: usize) -> usize {
    (BYTES / length.max(1)).clamp(LEAST, PARSES)
}

/// The places of `edits` that fit, by halves: its two halves, and where a
/// half does not fit, the halves of that. All of them together do not fit.
fn by_halves(text: &str, edits: &[Edit], left: &mut usize, check: &Check<'_>) -> Vec<bool> {
    let mut kept = vec![false; edits.len()];
    let middle = edits.len() / 2;
    let mut open = vec![middle..edits.len(), 0..middle];
    while let Some(range) = open.pop() {
        if range.is_empty() {
            continue;
        }
        if *left == 0 {
            break;
        }
        *left -= 1;
        kept[range.clone()].fill(true);
        if check.fits(&applied(text, edits, &kept)) {
            continue;
        }
        kept[range.clone()].fill(false);
        if range.len() > 1 {
            let middle = range.start + range.len() / 2;
            open.push(middle..range.end);
            open.push(range.start..middle);
        }
    }
    kept
}

/// The places of `edits` that fit, the declarations of the file side by
/// side: one parse answers for every declaration at once, as a declaration
/// whose text with everything is the one wanted holds no place that does not
/// fit. Each declaration goes by halves as in `by_halves`, for at most
/// [`ROUNDS`] parses, and a last parse checks all that is kept together.
/// `None` where the declarations cannot be told apart: a candidate that does
/// not parse, another number of declarations, or two with one first line.
fn side_by_side(text: &str, edits: &[Edit], check: &Check<'_>) -> Option<Vec<bool>> {
    const BETWEEN: &str = "\n\n";
    let wanted: Vec<&str> = check.explicit.split(BETWEEN).collect();
    // The declaration of the text with everything that holds a place: the
    // one that begins with the same line.
    let home = |from: usize| {
        let begin = text[..from]
            .rfind(BETWEEN)
            .map_or(0, |at| at + BETWEEN.len());
        let first = text[begin..].split('\n').next()?;
        let mut same = (0..wanted.len()).filter(|at| wanted[*at].split('\n').next() == Some(first));
        let found = same.next()?;
        same.next().is_none().then_some(found)
    };
    let homes: Vec<usize> = edits
        .iter()
        .map(|place| home(place.from))
        .collect::<Option<_>>()?;
    let mut open = Vec::new();
    let mut from = 0;
    while from < edits.len() {
        let to = (from..edits.len())
            .find(|at| homes[*at] != homes[from])
            .unwrap_or(edits.len());
        open.push(std::iter::once(from..to).collect::<Vec<_>>());
        from = to;
    }
    let mut kept = vec![false; edits.len()];
    let mut settled = false;
    // A declaration with n places is settled in the bits of n and one round;
    // the parses follow the places found, not the size of the file, so no
    // place stays long for want of a parse.
    let most = open.iter().map(|ranges| ranges[0].len()).max().unwrap_or(0);
    let mut rounds = ((usize::BITS - most.leading_zeros()) as usize + 1).min(ROUNDS);
    loop {
        let tried: Vec<(usize, std::ops::Range<usize>)> = open
            .iter_mut()
            .enumerate()
            .filter_map(|(stack, ranges)| ranges.pop().map(|range| (stack, range)))
            .collect();
        if tried.is_empty() {
            break;
        }
        if rounds == 0 {
            settled = false;
            break;
        }
        rounds -= 1;
        for (_, range) in &tried {
            kept[range.clone()].fill(true);
        }
        let printed = (check.written)(&applied(text, edits, &kept))?;
        let printed: Vec<&str> = printed.split(BETWEEN).collect();
        if printed.len() != wanted.len() {
            return None;
        }
        settled = true;
        for (stack, range) in tried {
            let home = homes[range.start];
            if printed[home] == wanted[home] {
                continue;
            }
            settled = false;
            kept[range.clone()].fill(false);
            if range.len() > 1 {
                let middle = range.start + range.len() / 2;
                open[stack].push(middle..range.end);
                open[stack].push(range.start..middle);
            }
        }
    }
    if !settled && kept.contains(&true) && !check.fits(&applied(text, edits, &kept)) {
        return None;
    }
    Some(kept)
}

/// `text` with the places of `kind` that fit. With `failed`, all of them
/// together are known not to.
fn places(text: &mut String, kind: Kind, failed: bool, left: &mut usize, check: &Check<'_>) {
    let edits = kind(text);
    if edits.len() < 1 + usize::from(failed) {
        return;
    }
    let kept = match side_by_side(text, &edits, check) {
        Some(kept) => kept,
        None => by_halves(text, &edits, left, check),
    };
    if kept.contains(&true) {
        *text = applied(text, &edits, &kept);
    }
}

/// `text` with the kinds of `kinds` that fit, each on the text that the kinds
/// before it left: all of them, or else each half of them. `failed` says that
/// all of them are known not to fit.
fn grouped(text: &mut String, kinds: &[Kind], failed: bool, left: &mut usize, check: &Check<'_>) {
    let mut all = text.clone();
    for kind in kinds {
        all = inner(&all, *kind);
    }
    if all == *text {
        return;
    }
    // Without a parse left the kinds are still told apart, each by its
    // places (`side_by_side`).
    let checked = !failed && *left > 0;
    if checked {
        *left -= 1;
        if check.fits(&all) {
            *text = all;
            return;
        }
    }
    if let [kind] = kinds {
        places(text, *kind, failed || checked, left, check);
        return;
    }
    let (first, second) = kinds.split_at(kinds.len() / 2);
    grouped(text, first, false, left, check);
    grouped(text, second, false, left, check);
}

/// `short` with every small form that fits, or `None` where none is. A form
/// fits where `written`, the text with everything of a source, gives
/// `explicit` for the text with the form.
pub(super) fn spelled(
    short: &str,
    written: &dyn Fn(&str) -> Option<String>,
    explicit: &str,
) -> Option<String> {
    chosen(short, &KINDS, &Check { written, explicit })
}

/// `short` with every small form and every line of a template, not checked:
/// what `spelled` and then `templates` give where all of it fits.
pub(super) fn every(short: &str) -> String {
    let lines: Kind = super::captured_fields::lines;
    KINDS
        .iter()
        .chain([&lines])
        .fold(short.to_owned(), |all, kind| inner(&all, *kind))
}

/// `short` with every line of a template (`captured_fields`) that fits. A
/// text that a template takes and a line would copy keeps its call, and does
/// not cost the other forms their parses.
pub(super) fn templates(
    short: &str,
    written: &dyn Fn(&str) -> Option<String>,
    explicit: &str,
) -> Option<String> {
    chosen(
        short,
        &[super::captured_fields::lines],
        &Check { written, explicit },
    )
}

fn chosen(short: &str, kinds: &[Kind], check: &Check<'_>) -> Option<String> {
    let mut all = short.to_owned();
    for kind in kinds {
        all = inner(&all, *kind);
    }
    if all == short {
        return None;
    }
    if check.fits(&all) {
        return Some(all);
    }
    let mut left = parses(short.len()) - 1;
    let mut text = short.to_owned();
    grouped(&mut text, kinds, true, &mut left, check);
    (text != short).then_some(text)
}
