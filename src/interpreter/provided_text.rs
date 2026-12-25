//! The text and list functions that the compiler provides as source
//! (`docs/TEXT-TOOLKIT-V1.md`), run as one operation.
//!
//! `run` is a shortcut and never an authority. It answers only where the source
//! would return, and gives its value, its steps and its stage work. Where the
//! source would fail, reach the step budget, or be watched node by node, it
//! declines, and the source runs from its first step: a status, its position and
//! the last counted step are always those of the source.
//!
//! The step counts below are those of the resolved source. They depend on how the
//! parser and the resolver lower it, so each function is compared with its source
//! once in an evaluation, on arguments that take every branch
//! ([`ProvidedText::probes`]). A function that disagrees stays with its source.
//!
//! `f64_shortest_text` and `string_to_f64` are counted another way. Their sources
//! take thousands of steps for one long number, so a call has a fixed charge
//! ([`ProvidedText::charge`]) on every route. Where something counts texts or
//! stage work the source still runs and gives the value; only its steps are not
//! those that count.

use super::owned_vec::OwnedVecValue;
use super::*;

mod numbers;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ProvidedText {
    Split,
    Lines,
    Words,
    Count,
    Replace,
    Join,
    EndsWith,
    Repeat,
    PadLeft,
    PadRight,
    TrimStart,
    TrimEnd,
    TrimChars,
    Chars,
    IndexOf,
    Reverse,
    SumI64,
    SumF64,
    ToF64,
    ShortestF64,
}

use ProvidedText::{
    Chars, Count, EndsWith, IndexOf, Join, Lines, PadLeft, PadRight, Repeat, Replace, Reverse,
    ShortestF64, Split, SumF64, SumI64, ToF64, TrimChars, TrimEnd, TrimStart, Words,
};

/// What is known of an operation in this evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Compared {
    NotYet,
    Agrees,
    Differs,
}

const NAMES: [(&str, ProvidedText); 20] = [
    ("string_split", Split),
    ("string_lines", Lines),
    ("string_words", Words),
    ("string_count", Count),
    ("string_replace", Replace),
    ("string_join", Join),
    ("string_ends_with", EndsWith),
    ("string_repeat", Repeat),
    ("string_pad_left", PadLeft),
    ("string_pad_right", PadRight),
    ("string_trim_start", TrimStart),
    ("string_trim_end", TrimEnd),
    ("string_trim_chars", TrimChars),
    ("string_chars", Chars),
    ("vec_index_of_string", IndexOf),
    ("vec_reverse_string", Reverse),
    ("vec_sum_i64", SumI64),
    ("vec_sum_f64", SumF64),
    ("string_to_f64", ToF64),
    ("f64_shortest_text", ShortestF64),
];

/// What the source would have used. Nothing where the charge is fixed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Work {
    steps: u64,
    /// Stage work: one for the frame and one for each loop iteration.
    units: u64,
}

impl Work {
    /// `base` steps and `count * each` for every branch, when they fit in `room`.
    fn within(room: u64, units: usize, base: u64, branches: &[(usize, u64)]) -> Option<Self> {
        let steps = branches.iter().try_fold(base, |steps, (count, each)| {
            steps.checked_add((*count as u64).checked_mul(*each)?)
        })?;
        (steps <= room).then_some(Self {
            steps,
            units: (units as u64).checked_add(1)?,
        })
    }
}

/// Room of a vector that starts with 8 and doubles when it is full, and how
/// often it doubled.
fn grown(length: usize) -> (usize, usize) {
    let (mut room, mut times) = (8usize, 0);
    while room < length {
        room *= 2;
        times += 1;
    }
    (room, times)
}

fn joined(parts: &[&str]) -> Option<Value> {
    let length = parts
        .iter()
        .try_fold(0usize, |length, part| length.checked_add(part.len()))?;
    if length as u64 > crate::string_ops::MAX_TEXT_BYTES {
        return None;
    }
    string_operations::joined_text(parts)
        .ok()
        .map(Value::String)
}

/// `piece` as often as `count`, between `before` and `after`.
fn repeated(before: &str, piece: &str, count: usize, after: &str) -> Option<Value> {
    let length = piece
        .len()
        .checked_mul(count)?
        .checked_add(before.len())?
        .checked_add(after.len())?;
    if length as u64 > crate::string_ops::MAX_TEXT_BYTES {
        return None;
    }
    let mut text = String::new();
    text.try_reserve_exact(length).ok()?;
    text.push_str(before);
    if !piece.is_empty() {
        (0..count).for_each(|_| text.push_str(piece));
    }
    text.push_str(after);
    Some(Value::String(text))
}

/// `generation` counts from one: a push and a reservation each add one.
fn vector(
    declarations: &hir::DeclarationIndex,
    element: ResolvedType,
    capacity: usize,
    reserved: usize,
    items: impl Iterator<Item = Option<Value>>,
) -> Option<Value> {
    if capacity as u64 > hir::owned_leaf_collection::capacity(declarations, &element) {
        return None;
    }
    let mut values = Vec::new();
    values.try_reserve_exact(capacity).ok()?;
    for item in items {
        values.push(item?);
    }
    Some(Value::Vec(Arc::new(OwnedVecValue {
        generation: 1 + reserved as u64 + values.len() as u64,
        element,
        values,
        capacity,
    })))
}

fn text(value: &Value) -> Option<&str> {
    match value {
        Value::BorrowedStr(text) => std::str::from_utf8(text.bytes.as_ref()).ok(),
        Value::String(text) => Some(text),
        _ => None,
    }
}

fn list<'v>(value: &'v Value, element: &ResolvedType) -> Option<&'v [Value]> {
    match value {
        Value::Vec(vector) if vector.element == *element => Some(&vector.values),
        _ => None,
    }
}

fn texts(value: &Value) -> Option<Vec<&str>> {
    list(value, &ResolvedType::String)?
        .iter()
        .map(text)
        .collect()
}

const SPACES: [char; 6] = [' ', '\n', '\t', '\r', '\u{b}', '\u{c}'];

/// How far one end of a text was trimmed, and through which branches.
#[derive(Default)]
struct Trimmed {
    bytes: usize,
    /// Characters read, the one that stays included.
    read: usize,
    /// Their bytes after the first.
    inner: usize,
    at_end: usize,
    /// Reads that a byte from 192 on stopped.
    lead: usize,
    stopped: bool,
}

fn trimmed_start(text: &str, set: &str) -> Trimmed {
    let mut trimmed = Trimmed::default();
    let mut buffer = [0; 4];
    for (start, letter) in text.char_indices() {
        let next = start + letter.len_utf8();
        trimmed.read += 1;
        trimmed.inner += letter.len_utf8() - 1;
        match text.as_bytes().get(next) {
            None => trimmed.at_end += 1,
            Some(192..) => trimmed.lead += 1,
            Some(_) => {}
        }
        if !set.contains(&*letter.encode_utf8(&mut buffer)) {
            trimmed.stopped = true;
            break;
        }
        trimmed.bytes = next;
    }
    trimmed
}

fn trimmed_end(text: &str, set: &str) -> Trimmed {
    let mut trimmed = Trimmed::default();
    let mut buffer = [0; 4];
    for letter in text.chars().rev() {
        trimmed.read += 1;
        trimmed.inner += letter.len_utf8() - 1;
        trimmed.lead += usize::from(!letter.is_ascii());
        if !set.contains(&*letter.encode_utf8(&mut buffer)) {
            trimmed.stopped = true;
            break;
        }
        trimmed.bytes += letter.len_utf8();
    }
    trimmed
}

impl ProvidedText {
    /// The operation of `function`, when it is the compiler's own source. Every
    /// token of a provided function has the span of the call that brought it in,
    /// so its body and the value of its body have one span. A written body has
    /// its braces around that value.
    pub(super) fn of(function: &ResolvedFunction) -> Option<Self> {
        let (_, name) = function.id.as_str().rsplit_once('.')?;
        let (_, operation) = NAMES.iter().find(|(known, _)| *known == name)?;
        let ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
            return None;
        };
        (tail.span == function.body.span && function.ensures.is_empty()).then_some(*operation)
    }

    /// The steps of one call, where they are fixed and not those of the source.
    fn charge(self, values: &[(ValueId, Value)]) -> Option<usize> {
        match (self, values) {
            (ShortestF64, _) => Some(numbers::TEXT_STEPS),
            (ToF64, [(_, whole)]) => {
                numbers::NUMBER_STEPS.checked_add(text(whole).map_or(0, str::len))
            }
            _ => None,
        }
    }

    fn run(
        self,
        declarations: &hir::DeclarationIndex,
        values: &[&Value],
        room: u64,
    ) -> Option<(Value, Work)> {
        let work =
            |units, base, branches: &[(usize, u64)]| Work::within(room, units, base, branches);
        let owned = |part: &str| {
            string_operations::joined_text(&[part])
                .ok()
                .map(Value::String)
        };
        Some(match (self, values) {
            (Split, [whole, mark]) => {
                let (whole, mark) = (text(whole)?, text(mark)?);
                if mark.is_empty() {
                    return None;
                }
                let marks = whole.matches(mark).count();
                let work = work(2 * marks + 1, 71, &[(marks, 47)])?;
                let parts = whole.split(mark).map(owned);
                let fields = vector(declarations, ResolvedType::String, marks + 1, 0, parts)?;
                (fields, work)
            }
            (Lines, [whole]) => {
                let lines = || text(whole).unwrap_or_default().split_terminator('\n');
                text(whole)?;
                let (mut count, mut filled, mut returns) = (0, 0, 0);
                for line in lines() {
                    count += 1;
                    filled += usize::from(!line.is_empty());
                    returns += usize::from(line.ends_with('\r'));
                }
                let (room, times) = grown(count);
                let work = work(
                    count,
                    18,
                    &[(count, 44), (filled, 8), (returns, 2), (times, 9)],
                )?;
                let parts = lines().map(|line| owned(line.strip_suffix('\r').unwrap_or(line)));
                let lines = vector(declarations, ResolvedType::String, room, times, parts)?;
                (lines, work)
            }
            (Words, [whole]) => {
                let whole = text(whole)?;
                let words = || whole.split(SPACES).filter(|word| !word.is_empty());
                let count = words().count();
                let (capacity, times) = grown(count);
                let work = match whole.as_bytes().split_last() {
                    None => work(0, 39, &[])?,
                    Some((_, before)) => {
                        let space = |byte: &&u8| SPACES.contains(&char::from(**byte));
                        // The four rarer separators are looked for again only
                        // behind one of them.
                        let rare = |byte: &&u8| matches!(**byte, b'\t' | b'\r' | 0x0b | 0x0c);
                        let turns = before.iter().filter(space).count() + 1;
                        let again = before.iter().filter(rare).count() + 1;
                        work(
                            turns,
                            94,
                            &[(turns, 56), (again, 42), (count, 17), (times, 9)],
                        )?
                    }
                };
                let parts = words().map(owned);
                let words = vector(declarations, ResolvedType::String, capacity, times, parts)?;
                (words, work)
            }
            (Count, [whole, mark]) => {
                let (whole, mark) = (text(whole)?, text(mark)?);
                if mark.is_empty() {
                    return None;
                }
                let marks = whole.matches(mark).count();
                (
                    Value::Int(i64::try_from(marks).ok()?),
                    work(marks, 27, &[(marks, 16)])?,
                )
            }
            (Replace, [whole, mark, other]) => {
                let (whole, mark, other) = (text(whole)?, text(mark)?, text(other)?);
                if mark.is_empty() {
                    return None;
                }
                let marks = whole.matches(mark).count();
                let work = work(marks, 34, &[(marks, 30)])?;
                let length = (whole.len() - marks * mark.len())
                    .checked_add(marks.checked_mul(other.len())?)?;
                if length as u64 > crate::string_ops::MAX_TEXT_BYTES {
                    return None;
                }
                let mut replaced = String::new();
                replaced.try_reserve_exact(length).ok()?;
                for (index, part) in whole.split(mark).enumerate() {
                    if index > 0 {
                        replaced.push_str(other);
                    }
                    replaced.push_str(part);
                }
                (Value::String(replaced), work)
            }
            (Join, [parts, mark]) => {
                let (parts, mark) = (texts(parts)?, text(mark)?);
                let count = parts.len();
                let first = usize::from(count > 0);
                let work = work(count, 12, &[(first, 24), (count - first, 29)])?;
                let mut pieces = Vec::new();
                pieces.try_reserve_exact(2 * count).ok()?;
                for (index, part) in parts.into_iter().enumerate() {
                    if index > 0 {
                        pieces.push(mark);
                    }
                    pieces.push(part);
                }
                (joined(&pieces)?, work)
            }
            (EndsWith, [whole, end]) => {
                let (whole, end) = (text(whole)?, text(end)?);
                let compared = usize::from(whole.len() >= end.len());
                (
                    Value::Bool(whole.ends_with(end)),
                    work(0, 18, &[(compared, 7)])?,
                )
            }
            (Repeat, [piece, Value::Int(count)]) => {
                let count = usize::try_from(*count).ok()?;
                let work = work(count, 12, &[(count, 15)])?;
                (repeated("", text(piece)?, count, "")?, work)
            }
            (PadLeft | PadRight, [whole, Value::Int(width), fill]) => {
                let (whole, fill) = (text(whole)?, text(fill)?);
                if fill.is_empty() {
                    return None;
                }
                let missing = i128::from(*width) - whole.chars().count() as i128;
                let count = missing.max(0) / fill.chars().count() as i128;
                let count = usize::try_from(count).ok()?;
                if self == PadLeft {
                    let work = work(count, 32, &[(count, 15)])?;
                    (repeated("", fill, count, whole)?, work)
                } else {
                    let work = work(count, 26, &[(count, 15)])?;
                    (repeated(whole, fill, count, "")?, work)
                }
            }
            (TrimStart | TrimEnd | TrimChars, [whole, set]) => {
                let (whole, set) = (text(whole)?, text(set)?);
                let start = if self == TrimEnd {
                    Trimmed::default()
                } else {
                    trimmed_start(whole, set)
                };
                let rest = &whole[start.bytes..];
                let end = if self == TrimStart {
                    Trimmed::default()
                } else {
                    trimmed_end(rest, set)
                };
                let base = match self {
                    TrimStart => 23,
                    TrimEnd => 22,
                    _ => 30,
                };
                let spared = 6 * start.at_end
                    + 3 * usize::from(start.stopped)
                    + 3 * usize::from(end.stopped);
                let mut work = work(
                    start.read + start.inner + end.read + end.inner,
                    base,
                    &[
                        (start.read, 35),
                        (start.inner, 23),
                        (start.lead, 6),
                        (end.read, 31),
                        (end.inner, 19),
                        (end.lead, 6),
                    ],
                )?;
                work.steps -= spared as u64;
                (owned(&rest[..rest.len() - end.bytes])?, work)
            }
            (Chars, [whole]) => {
                let whole = text(whole)?;
                let mut widths = [0usize; 3];
                for letter in whole.chars() {
                    widths[letter.len_utf8().min(3) - 1] += 1;
                }
                let count = widths.iter().sum();
                let work = work(
                    count,
                    21,
                    &[(widths[0], 22), (widths[1], 27), (widths[2], 32)],
                )?;
                let letters = whole
                    .chars()
                    .map(|letter| Some(Value::Char(u32::from(letter))));
                let letters = vector(declarations, ResolvedType::Char, count, 0, letters)?;
                (letters, work)
            }
            (IndexOf, [values, wanted]) => {
                let (values, wanted) = (list(values, &ResolvedType::String)?, text(wanted)?);
                let mut passed = 0;
                while passed < values.len() && text(&values[passed])? != wanted {
                    passed += 1;
                }
                let found = passed < values.len();
                let at = if found {
                    i64::try_from(passed).ok()?
                } else {
                    -1
                };
                (
                    Value::Int(at),
                    work(passed, 17, &[(passed, 16), (usize::from(found), 7)])?,
                )
            }
            (Reverse, [values]) => {
                let values = texts(values)?;
                let count = values.len();
                let work = work(count, 12, &[(count, 18)])?;
                let parts = values.into_iter().rev().map(owned);
                let turned = vector(declarations, ResolvedType::String, count, 0, parts)?;
                (turned, work)
            }
            (SumI64, [values]) => {
                let values = list(values, &ResolvedType::I64)?;
                let total = values.iter().try_fold(0i64, |total, value| match value {
                    Value::Int(value) => total.checked_add(*value),
                    _ => None,
                })?;
                let count = values.len();
                (Value::Int(total), work(count, 13, &[(count, 18)])?)
            }
            (SumF64, [values]) => {
                let values = list(values, &ResolvedType::F64)?;
                let total = values.iter().try_fold(0f64, |total, value| match value {
                    Value::Float64(value) => Some(total + value),
                    _ => None,
                })?;
                let count = values.len();
                (Value::Float64(total), work(count, 13, &[(count, 18)])?)
            }
            (ToF64, [whole]) => {
                let number = numbers::number(text(whole)?);
                let number = copy_try::option(
                    ResolvedType::Nominal {
                        declaration: hir::DeclarationId::new(crate::prelude::OPTION_ID),
                        arguments: vec![ResolvedType::F64],
                    },
                    number.map(Value::Float64),
                );
                (number, Work::default())
            }
            (ShortestF64, [Value::Float64(value)]) => {
                (owned(&numbers::shortest_text(*value))?, Work::default())
            }
            _ => return None,
        })
    }

    /// Arguments that together take every branch of the source that has a count
    /// of its own.
    fn probes(self, function: &ResolvedFunction) -> Option<Vec<Vec<Value>>> {
        let view = |index: usize, text: &str| {
            Some(Value::BorrowedStr(BorrowedStrValue {
                invocation_root: function.params.get(index)?.id.clone().into(),
                bytes: Arc::<[u8]>::from(text.as_bytes()).into(),
            }))
        };
        let row = |element: ResolvedType, values: Vec<Value>| {
            Value::Vec(Arc::new(OwnedVecValue {
                element,
                capacity: values.len(),
                generation: 1,
                values,
            }))
        };
        let names = |names: &[&str]| {
            row(
                ResolvedType::String,
                names
                    .iter()
                    .map(|name| Value::String((*name).to_owned()))
                    .collect(),
            )
        };
        let trimmed = |text: &str| Some(vec![view(0, text)?, view(1, " \u{e9}\u{6f22}")?]);
        let probes = match self {
            Split => vec![vec![view(0, "a,,b,\u{e9}")?, view(1, ",")?]],
            Lines => vec![vec![view(0, "a\n\nb\r\n\r\nc\nd\ne\nf\ng\nh\ni")?]],
            Words => vec![
                vec![view(
                    0,
                    " a b\tc\n\nd\re \u{e9}\u{b}f\u{c}g\t h i jk l m n o p q r",
                )?],
                vec![view(0, "")?],
            ],
            Count => vec![vec![view(0, "abcabcab")?, view(1, "ab")?]],
            Replace => vec![vec![view(0, "abcabcab")?, view(1, "ab")?, view(2, "xyz")?]],
            Join => vec![
                vec![names(&["a", "", "bc"]), view(1, ", ")?],
                vec![names(&[]), view(1, ", ")?],
            ],
            EndsWith => vec![
                vec![view(0, "abc")?, view(1, "bc")?],
                vec![view(0, "c")?, view(1, "bc")?],
            ],
            Repeat => vec![vec![view(0, "ab")?, Value::Int(3)]],
            PadLeft | PadRight => {
                vec![vec![view(0, "ab")?, Value::Int(7), view(2, "\u{e9}.")?]]
            }
            TrimStart | TrimEnd | TrimChars => vec![
                trimmed("  \u{e9}\u{6f22} a\u{e9}b \u{6f22}\u{e9} ")?,
                trimmed(" \u{e9}\u{6f22}")?,
            ],
            Chars => vec![vec![view(0, "ab\u{e9}\u{6f22}\u{1f600}")?]],
            IndexOf => vec![
                vec![names(&["a", "b", "c"]), view(1, "c")?],
                vec![names(&["a", "b"]), view(1, "c")?],
            ],
            Reverse => vec![vec![names(&["a", "b", "c"])]],
            SumI64 => vec![vec![row(
                ResolvedType::I64,
                vec![Value::Int(3), Value::Int(4)],
            )]],
            SumF64 => vec![vec![row(
                ResolvedType::F64,
                vec![Value::Float64(0.5), Value::Float64(4.0)],
            )]],
            // No number; one below eighteen digits; one that all digits decide.
            ToF64 => vec![
                vec![view(0, "1e")?],
                vec![view(0, "-2.5E-7")?],
                vec![view(0, "9007199254740993.00000000000000000001")?],
            ],
            // A quotient, an exponent, digits from the exact arithmetic, and two
            // numbers that are equally near.
            ShortestF64 => vec![
                vec![Value::Float64(-1234.5)],
                vec![Value::Float64(1e22)],
                vec![Value::Float64(5.684341886080802e-14)],
                vec![Value::Float64(2.9802322387695312e-8)],
            ],
        };
        probes
            .iter()
            .all(|values| values.len() == function.params.len())
            .then_some(probes)
    }
}

impl Evaluator<'_> {
    /// The value of a call of `function`, or `None` where its source has to run.
    pub(super) fn provided_text(
        &mut self,
        (operation, known): (ProvidedText, Compared),
        function: &ResolvedFunction,
        values: &[(ValueId, Value)],
        depth: usize,
    ) -> Option<Value> {
        if depth == 0 || self.is_watched() || !self.agrees(operation, known, function, depth) {
            return None;
        }
        let arguments = values.iter().map(|(_, value)| value).collect::<Vec<_>>();
        let room = self.budget.checked_sub(self.steps)? as u64;
        let (value, work) = operation.run(self.declarations, &arguments, room)?;
        if !self.semantic.take(work.units) {
            return None;
        }
        self.steps += work.steps as usize;
        #[cfg(test)]
        tests::TAKEN.with(|taken| taken.set(taken.get() + 1));
        Some(value)
    }

    /// A call whose charge is fixed, or `None` for every other call. The steps
    /// are charged one by one, so a step profile, a cancellation and the budget
    /// see them as they see the steps of a source.
    pub(super) fn charged_text(
        &mut self,
        (operation, known): (ProvidedText, Compared),
        function: &ResolvedFunction,
        values: &mut Vec<(ValueId, Value)>,
        depth: usize,
    ) -> Option<Result<Value, Flow>> {
        if depth == 0 {
            return None;
        }
        let steps = operation.charge(values)?;
        for _ in 0..steps {
            if let Err(flow) = self.charge() {
                return Some(Err(flow));
            }
        }
        if self.counts_texts_or_work() {
            let values = std::mem::take(values);
            return Some(self.uncounted_source(function, values));
        }
        let arguments = values.iter().map(|(_, value)| value).collect::<Vec<_>>();
        if self.agrees(operation, known, function, depth) {
            if let Some((value, _)) = operation.run(self.declarations, &arguments, u64::MAX) {
                #[cfg(test)]
                tests::TAKEN.with(|taken| taken.set(taken.get() + 1));
                return Some(self.semantic_charge().map(|()| value));
            }
        }
        let values = std::mem::take(values);
        Some(self.uncounted_source(function, values))
    }

    /// Whether the texts or the stage work inside a provided function count, so
    /// that its source has to do them.
    fn counts_texts_or_work(&self) -> bool {
        self.semantic.is_reported()
            || self.checked_allocation.is_some()
            || self.partition.is_some()
            || !self.fused.is_idle()
            || !matches!(
                self.utf8_materialization_budget,
                Utf8MaterializationBudget::UnlimitedLegacy
            )
            || !matches!(self.resumption, resumable::Resumption::Refused)
    }

    /// The outcome of the source of `function`, whose steps nothing sees. The
    /// frames below it do not count either: an operation has none.
    fn uncounted_source(
        &mut self,
        function: &ResolvedFunction,
        values: Vec<(ValueId, Value)>,
    ) -> Result<Value, Flow> {
        let steps = std::mem::replace(&mut self.steps, 0);
        let budget = std::mem::replace(&mut self.budget, usize::MAX);
        let trace_limit = std::mem::replace(&mut self.trace_limit, 0);
        let frames = std::mem::replace(&mut self.frame_facts.extra, 0);
        let cancellation = std::mem::replace(&mut self.cancellation, PreparedCancellation::Never);
        let observer = self.observer.take();
        let outcome = self.source_frames(function, values, 1, &None);
        self.steps = steps;
        self.budget = budget;
        self.trace_limit = trace_limit;
        self.frame_facts.extra = frames;
        self.cancellation = cancellation;
        self.observer = observer;
        outcome
    }

    /// Whether the operation of `function` agrees with its source, compared at
    /// its first use.
    fn agrees(
        &mut self,
        operation: ProvidedText,
        known: Compared,
        function: &ResolvedFunction,
        depth: usize,
    ) -> bool {
        if known != Compared::NotYet {
            return known == Compared::Agrees;
        }
        let agrees = operation.probes(function).is_some_and(|probes| {
            probes
                .into_iter()
                .all(|probe| self.agrees_with_source(operation, function, probe, depth))
        });
        self.settle_provided_text(function, agrees);
        agrees
    }

    /// Whether something counts or records more of the run than its steps, so
    /// that the source has to run node by node.
    pub(super) fn is_watched(&self) -> bool {
        self.trace_limit != 0
            || self.observer.is_some()
            || self.checked_allocation.is_some()
            || self.partition.is_some()
            || !self.fused.is_idle()
            || !matches!(self.cancellation, PreparedCancellation::Never)
            || !matches!(
                self.utf8_materialization_budget,
                Utf8MaterializationBudget::UnlimitedLegacy
            )
            || !matches!(self.resumption, resumable::Resumption::Refused)
            || super::contract_trace::is_active()
    }

    /// Run the source once beside the operation, outside every count.
    fn agrees_with_source(
        &mut self,
        operation: ProvidedText,
        function: &ResolvedFunction,
        arguments: Vec<Value>,
        depth: usize,
    ) -> bool {
        let declarations = self.declarations;
        let borrowed = arguments.iter().collect::<Vec<_>>();
        let Some((expected, work)) = operation.run(declarations, &borrowed, u64::MAX) else {
            return false;
        };
        let steps = std::mem::replace(&mut self.steps, 0);
        let budget = std::mem::replace(&mut self.budget, 100_000);
        let watched = (
            std::mem::replace(&mut self.trace_limit, 0),
            std::mem::replace(&mut self.cancellation, PreparedCancellation::Never),
            self.observer.take(),
        );
        let semantic = std::mem::take(&mut self.semantic);
        let failure = self.failure_detail.take();
        let allocated = (self.next_byte_allocation, self.allocated_byte_payload);
        let values = function
            .params
            .iter()
            .map(|param| param.id.clone())
            .zip(arguments)
            .collect::<Vec<_>>();
        let fixed = operation.charge(&values).is_some();
        let outcome = self.source_frames(function, values, depth, &None);
        let agrees = matches!(&outcome, Ok(value) if *value == expected)
            && (fixed || self.steps as u64 == work.steps && self.semantic.used() == work.units)
            && allocated == (self.next_byte_allocation, self.allocated_byte_payload);
        (self.next_byte_allocation, self.allocated_byte_payload) = allocated;
        self.steps = steps;
        self.budget = budget;
        (self.trace_limit, self.cancellation, self.observer) = watched;
        self.semantic = semantic;
        self.failure_detail = failure;
        agrees
    }
}

#[cfg(test)]
mod tests;
