//! Reusable per-document index for zero-based UTF-16 editor coordinates.
use super::Diagnostic;
use sha2::{Digest, Sha256};

pub const STRIDE: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

struct Line {
    start: usize,
    end: usize,
    first: usize,
}
struct Point {
    byte: usize,
    units: usize,
}

pub struct PositionIndex<'a> {
    path: &'a str,
    text: &'a str,
    revision: [u8; 32],
    lines: Vec<Line>,
    points: Vec<Point>,
}

impl<'a> PositionIndex<'a> {
    pub fn new(path: &'a str, text: &'a str) -> Self {
        let mut hash = Sha256::new();
        hash.update(b"semaprax.editor.v1\0");
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path);
        hash.update(text);
        let mut lines = Vec::new();
        let mut points = Vec::new();
        let (mut start, mut first, mut units, mut count) = (0, 0, 0, 0);
        let mut unicode = false;
        let mut chars = text.char_indices().peekable();
        while let Some((byte, c)) = chars.next() {
            if matches!(c, '\n' | '\r') {
                lines.push(Line {
                    start,
                    end: byte,
                    first,
                });
                start = byte + 1;
                if c == '\r' && chars.next_if(|&(_, n)| n == '\n').is_some() {
                    start += 1;
                }
                first = points.len();
                units = 0;
                count = 0;
                unicode = false;
            } else {
                if !unicode {
                    if c.is_ascii() {
                        units += 1;
                        continue;
                    }
                    unicode = true;
                    // Defer the first checkpoint until the prefix ends. A
                    // short prefix counts toward the first Unicode block.
                    if units >= STRIDE {
                        points.push(Point { byte, units });
                    } else {
                        count = units;
                    }
                }
                units += c.len_utf16();
                count += 1;
                if count == STRIDE {
                    points.push(Point {
                        byte: byte + c.len_utf8(),
                        units,
                    });
                    count = 0;
                }
            }
        }
        lines.push(Line {
            start,
            end: text.len(),
            first,
        });
        Self {
            path,
            text,
            revision: hash.finalize().into(),
            lines,
            points,
        }
    }
    pub fn revision(&self) -> [u8; 32] {
        self.revision
    }
    /// Heap capacity in bytes, excluding borrowed text and allocator overhead.
    pub fn storage_bytes(&self) -> usize {
        self.lines.capacity() * std::mem::size_of::<Line>()
            + self.points.capacity() * std::mem::size_of::<Point>()
    }
    fn line(&self, index: usize) -> Option<(&Line, &[Point], usize)> {
        let row = self.lines.get(index)?;
        let last = self
            .lines
            .get(index + 1)
            .map_or(self.points.len(), |l| l.first);
        let points = &self.points[row.first..last];
        // UTF-8 bytes and UTF-16 units coincide only throughout ASCII.
        // Without any checkpoint, either the whole line is ASCII or it
        // has fewer than STRIDE scalars. A bounded prefix distinguishes them.
        let ascii_end = match points.first() {
            Some(p) if p.byte - row.start == p.units => p.byte,
            None if self.text.as_bytes()[row.start..row.end.min(row.start + STRIDE)].is_ascii() => {
                row.end
            }
            _ => row.start,
        };
        Some((row, points, ascii_end))
    }

    /// Reject a split scalar and the boundary inside a CRLF terminator.
    pub fn byte_to_position(&self, byte: usize) -> Option<Position> {
        let line = self.lines.partition_point(|l| l.start <= byte) - 1;
        let (row, points, ascii_end) = self.line(line)?;
        if byte > row.end {
            return None;
        }
        let character = if byte <= ascii_end {
            byte - row.start
        } else {
            let (start, units) = match points.partition_point(|p| p.byte <= byte) {
                0 => (row.start, 0),
                n => (points[n - 1].byte, points[n - 1].units),
            };
            units + self.text.get(start..byte)?.encode_utf16().count()
        };
        Some(Position { line, character })
    }

    /// Out-of-line offsets and the middle of a surrogate pair have no byte.
    pub fn position_to_byte(&self, pos: Position) -> Option<usize> {
        let (row, points, ascii_end) = self.line(pos.line)?;
        if pos.character > row.end - row.start {
            return None;
        }
        if pos.character <= ascii_end - row.start {
            return Some(row.start + pos.character);
        }
        let (mut byte, mut units) = match points.partition_point(|p| p.units <= pos.character) {
            0 => (row.start, 0),
            n => (points[n - 1].byte, points[n - 1].units),
        };
        for c in self.text[byte..row.end].chars() {
            if units >= pos.character {
                break;
            }
            byte += c.len_utf8();
            units += c.len_utf16();
        }
        (units == pos.character).then_some(byte)
    }
    /// Supply the revision captured alongside the diagnostic at parse time.
    pub fn diagnostic_range(
        &self,
        d: &Diagnostic,
        revision: [u8; 32],
    ) -> Option<std::ops::Range<Position>> {
        let span = d.span?;
        if self.revision != revision
            || d.path.as_deref() != Some(self.path)
            || span.start > span.end
        {
            return None;
        }
        Some(self.byte_to_position(span.start)?..self.byte_to_position(span.end)?)
    }
}
