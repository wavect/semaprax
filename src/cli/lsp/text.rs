//! Positions and document names: UTF-16 line positions to UTF-8 byte offsets
//! and `file:` URIs to paths.
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

/// The start of the line that holds `offset`. `\n`, `\r\n` and `\r` end a line.
fn line_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    std::iter::once(0).chain((0..bytes.len()).filter_map(move |index| {
        let ends = bytes[index] == b'\n'
            || (bytes[index] == b'\r' && bytes.get(index + 1) != Some(&b'\n'));
        ends.then_some(index + 1)
    }))
}

/// A position past the end of its line means the line end. A position inside
/// a surrogate pair means the start of that character.
pub(super) fn offset(text: &str, position: &Value) -> Option<usize> {
    let line = usize::try_from(position["line"].as_u64()?).ok()?;
    let mut units = position["character"].as_u64()?;
    let Some(start) = line_starts(text).nth(line) else {
        return Some(text.len());
    };
    let mut at = start;
    for ch in text[start..].chars() {
        let width = ch.len_utf16() as u64;
        if ch == '\n' || ch == '\r' || width > units {
            break;
        }
        units -= width;
        at += ch.len_utf8();
    }
    Some(at)
}

pub(super) fn position(text: &str, offset: usize) -> Value {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let (line, start) = line_starts(text)
        .enumerate()
        .take_while(|(_, start)| *start <= offset)
        .last()
        .unwrap_or((0, 0));
    let character: usize = text[start..offset].chars().map(char::len_utf16).sum();
    json!({"line": line, "character": character})
}

pub(super) fn range(text: &str, start: usize, end: usize) -> Value {
    json!({"start": position(text, start), "end": position(text, end.max(start))})
}

/// The local path of a `file:` URI, or `None` for every other document.
pub(super) fn path(uri: &str) -> Option<PathBuf> {
    let (scheme, rest) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") || !rest.starts_with('/') || rest.contains(['?', '#']) {
        return None;
    }
    let path = if let Some(authority) = rest.strip_prefix("//") {
        let slash = authority.find('/')?;
        let host = &authority[..slash];
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        &authority[slash..]
    } else {
        rest
    };
    let mut bytes = Vec::new();
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = char::from(rest.next()?).to_digit(16)?;
        let low = char::from(rest.next()?).to_digit(16)?;
        bytes.push(u8::try_from(high * 16 + low).ok()?);
    }
    let text = String::from_utf8(bytes).ok()?;
    // Decoding must not introduce a network or device path.
    if text.starts_with("//") || text.contains('\\') {
        return None;
    }
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => &text[1..],
        _ => text.as_str(),
    };
    let path = PathBuf::from(text);
    let plain = !text.contains('\0')
        && path.is_absolute()
        && !path
            .components()
            .any(|part| matches!(part, Component::ParentDir));
    plain.then_some(path)
}

pub(super) fn uri(path: &Path) -> Option<String> {
    let mut text = path.to_str()?.to_owned();
    if cfg!(windows) {
        text = text.replace('\\', "/");
    }
    let mut uri = String::from(if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(uri)
}
