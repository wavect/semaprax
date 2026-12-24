//! `fmt` keeps the lines of the author where its own are no form it wrote back.
//!
//! ```text
//! the file                         the text of the program             fmt prints
//! total += n;                      total = total + n;                  total += n;
//! if let Some(x) = found {         let _if1 = match found { … };       if let Some(x) = found {
//! let name = if short {            let name = if short { "a" } else …  let name = if short {
//!     "a"                                                                  "a"
//! } else {                                                             } else {
//! ```
//!
//! The text of a program spells every short form out, and prints a value of
//! several lines on one. `printed_lines`, `short_forms`, `printed_fields` and
//! `grown` write some forms back; this keeps the rest as the file has them.
//! It compares the lines of the file with the lines of the text, and where
//! they differ it takes the lines of the file when
//!
//! - they say the same on more lines, or
//! - they say something else, unless the text's lines are shorter (blanks
//!   aside) and hold a form that `fmt` wrote back, a line that the text with
//!   everything does not have: `println(x)` stays for the block that a file
//!   spells out, and a provided function or the `0` of a loop body that the
//!   text leaves out stays out.
//!
//! A place that leaves a bracket open on one side alone runs on to the next.
//! A place with a comment is the text's: where a comment stands is not read
//! back, so no parse could tell (`docs/CANONICAL-COMMENTS-V1.md`).
//! Lines that differ in blanks alone are the text's, so the layout of `fmt`
//! holds everywhere else, and so are lines that differ in an `@id` that `fmt`
//! adds. A line that the text adds between lines of the file, the `permit` and
//! `uses` of a file that prints, is not added: the parser reads them into the
//! file as it is (`implied_output`). Like the
//! other modules here this decides nothing: the caller keeps a line of the
//! file only when a parse of the result prints the text of the program, byte
//! for byte. All differing places are tried at once, then by halves, in at
//! most [`PARSES`] parses; a place that was not reached keeps the text's lines.

use std::collections::BTreeSet;
use std::ops::Range;

/// The parses one file may take here.
pub(super) const PARSES: usize = 24;
/// The table of two files that are compared, in cells: beyond it the text
/// stays as it is.
const CELLS: usize = 4_000_000;

/// Lines of the file and the lines of the text in their place.
struct Place {
    file: Range<usize>,
    text: Range<usize>,
}

fn bare(lines: &[&str]) -> String {
    lines
        .iter()
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect()
}

fn written(lines: &[&str]) -> usize {
    lines.iter().filter(|line| !line.trim().is_empty()).count()
}

/// The brackets that `lines` open and leave open, literals aside.
fn depth(lines: &[&str]) -> i64 {
    let mut depth = 0;
    for line in lines {
        let mut bytes = line.bytes();
        while let Some(byte) = bytes.next() {
            match byte {
                b'"' => {
                    while let Some(inner) = bytes.next() {
                        match inner {
                            b'\\' => drop(bytes.next()),
                            b'"' => break,
                            _ => {}
                        }
                    }
                }
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => depth -= 1,
                _ => {}
            }
        }
    }
    depth
}

/// Whether a line of `lines` holds a comment.
fn noted(lines: &[&str]) -> bool {
    lines.iter().any(|line| {
        let bytes = line.as_bytes();
        let (mut at, mut literal) = (0, false);
        while at < bytes.len() {
            match bytes[at] {
                b'\\' if literal => at += 1,
                b'"' => literal = !literal,
                b'/' if !literal && bytes.get(at + 1) == Some(&b'/') => return true,
                _ => {}
            }
            at += 1;
        }
        false
    })
}

/// Whether the lines of the file are to stand for the lines of the text.
/// `known` are the lines of the text with everything: a line of the text
/// that is none of them is a form that `fmt` wrote back.
fn wanted(file: &[&str], text: &[&str], known: &BTreeSet<&str>) -> bool {
    // Where a comment stands is the formatter's (`CANONICAL-COMMENTS-V1`).
    if noted(file) || noted(text) {
        return false;
    }
    let ours = bare(file);
    // An `@id` line that `fmt` adds is no difference: it stays where the
    // rest says the same.
    let added = |line: &&str| line.trim().starts_with("@id(") && !ours.contains(&bare(&[*line]));
    let said: Vec<&str> = text.iter().filter(|line| !added(*line)).copied().collect();
    let theirs = bare(&said);
    if ours == theirs {
        return written(file) > written(text);
    }
    let form = text.iter().any(|line| !known.contains(line.trim()));
    !(theirs.len() < ours.len() && (theirs.is_empty() || form))
}

/// The places where the lines differ, blanks aside.
fn places(file: &[&str], text: &[&str]) -> Option<Vec<Place>> {
    let said =
        |lines: &[&str]| -> Vec<String> { lines.iter().map(|line| bare(&[*line])).collect() };
    let (ours, theirs) = (said(file), said(text));
    let same = |row: usize, column: usize| ours[row] == theirs[column];
    let mut head = 0;
    while head < file.len() && head < text.len() && same(head, head) {
        head += 1;
    }
    let mut tail = 0;
    while tail < file.len() - head
        && tail < text.len() - head
        && same(file.len() - 1 - tail, text.len() - 1 - tail)
    {
        tail += 1;
    }
    let (rows, columns) = (file.len() - head - tail, text.len() - head - tail);
    if rows.checked_mul(columns)? > CELLS {
        return None;
    }
    // common[row][column]: the longest run of lines that both keep from there.
    let width = columns + 1;
    let mut common = vec![0u32; (rows + 1) * width];
    for row in (0..rows).rev() {
        for column in (0..columns).rev() {
            common[row * width + column] = if same(head + row, head + column) {
                common[(row + 1) * width + column + 1] + 1
            } else {
                common[(row + 1) * width + column].max(common[row * width + column + 1])
            };
        }
    }
    let mut found = Vec::new();
    let (mut row, mut column) = (0, 0);
    let (mut from_row, mut from_column) = (0, 0);
    loop {
        let end = row == rows || column == columns;
        if end || same(head + row, head + column) {
            let (to_row, to_column) = if end { (rows, columns) } else { (row, column) };
            if to_row > from_row || to_column > from_column {
                let place = Place {
                    file: head + from_row..head + to_row,
                    text: head + from_column..head + to_column,
                };
                // A place that leaves a bracket open on one side alone goes
                // on to the next one: `}` is a line of both wherever it is.
                match found.last_mut() {
                    Some(open)
                        if depth(&file[open.file.clone()]) != depth(&text[open.text.clone()]) =>
                    {
                        open.file.end = place.file.end;
                        open.text.end = place.text.end;
                    }
                    _ => found.push(place),
                }
            }
            if end {
                return Some(found);
            }
            row += 1;
            column += 1;
            (from_row, from_column) = (row, column);
        } else if common[(row + 1) * width + column] >= common[row * width + column + 1] {
            row += 1;
        } else {
            column += 1;
        }
    }
}

/// The blanks before the first written line of `lines`.
fn indent(lines: &[&str]) -> Option<usize> {
    let first = lines.iter().find(|line| !line.trim().is_empty())?;
    Some(first.len() - first.trim_start().len())
}

/// The text with the kept places. The lines of a place begin where the
/// text's lines begin there, and keep their steps from one another.
fn built(file: &[&str], text: &[&str], places: &[Place], kept: &[bool]) -> String {
    let mut lines: Vec<String> = Vec::with_capacity(text.len());
    let mut copied = 0;
    for (place, _) in places.iter().zip(kept).filter(|(_, kept)| **kept) {
        lines.extend(
            text[copied..place.text.start]
                .iter()
                .map(|line| (*line).to_owned()),
        );
        let ours = &file[place.file.clone()];
        let from = indent(ours).unwrap_or(0);
        let to = indent(&text[place.text.clone()]).unwrap_or(from);
        for line in ours {
            let written = line.trim();
            let own = line.len() - line.trim_start().len();
            let width = if written.is_empty() {
                0
            } else {
                (own + to).saturating_sub(from)
            };
            lines.push(format!("{}{written}", " ".repeat(width)));
        }
        copied = place.text.end;
    }
    lines.extend(text[copied..].iter().map(|line| (*line).to_owned()));
    lines.join("\n")
}

/// `short` with the lines of `source` where they are wanted and `fits` says
/// that the result is read as the same program; `None` where no line is kept.
/// `explicit` is the text with everything that `short` was made from.
pub(super) fn spelled(
    source: &str,
    short: &str,
    explicit: &str,
    mut fits: impl FnMut(&str) -> bool,
) -> Option<String> {
    let file: Vec<&str> = source.split('\n').collect();
    let text: Vec<&str> = short.split('\n').collect();
    let known: BTreeSet<&str> = explicit.split('\n').map(str::trim).collect();
    let mut places = places(&file, &text)?;
    places.retain(|place| wanted(&file[place.file.clone()], &text[place.text.clone()], &known));
    let mut kept = vec![false; places.len()];
    let mut open = vec![0..places.len()];
    let mut left = PARSES;
    while let Some(range) = open.pop() {
        if range.is_empty() {
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
        kept[range.clone()].fill(true);
        if fits(&built(&file, &text, &places, &kept)) {
            continue;
        }
        kept[range.clone()].fill(false);
        if range.len() > 1 {
            let middle = range.start + range.len() / 2;
            open.push(middle..range.end);
            open.push(range.start..middle);
        }
    }
    kept.contains(&true)
        .then(|| built(&file, &text, &places, &kept))
}
