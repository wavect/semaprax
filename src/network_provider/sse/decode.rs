//! Incremental, strict HTTP/1.1 response and Server-Sent Events decoder.
//!
//! It takes one byte at a time, so the provider can stop at the byte that
//! completes an event and keep the rest unread. Every buffer is bounded, and
//! the first failure is permanent. It performs no I/O and never reconnects.
//!
//! The same framing also serves binary bodies. In that mode the caller takes
//! body bytes directly from its input and no event grammar applies.

use std::collections::VecDeque;

use super::super::NetworkFailure;

/// The status line, fields and final blank line; also each trailer section.
const MAX_HEAD_BYTES: usize = 8_192;
/// One event-stream line without its terminator, comments included.
const MAX_LINE_BYTES: usize = 8_192;
/// One delivered event: type, LF, last event ID, LF, data.
const MAX_EVENT_BYTES: usize = 65_536;
/// Ignored chunk-extension bytes on one chunk-size line.
const MAX_CHUNK_EXTENSION_BYTES: usize = 256;
/// Sixteen hexadecimal digits always fit in a `u64`.
const MAX_CHUNK_SIZE_DIGITS: usize = 16;

/// What the next wire byte belongs to.
#[derive(Clone, Copy)]
enum Framing {
    Head,
    /// Bytes left in a `Content-Length` body; never zero.
    Length(u64),
    UntilEof,
    ChunkSize {
        size: u64,
        digits: usize,
    },
    ChunkExtension {
        size: u64,
        length: usize,
    },
    ChunkSizeLf(u64),
    /// Bytes left in the chunk; never zero.
    ChunkData(u64),
    ChunkDataCr,
    ChunkDataLf,
    Trailers,
    Ended,
}

pub(super) struct Decoder {
    framing: Framing,
    /// The response head or trailer section being collected.
    block: Vec<u8>,
    events: EventStream,
    /// Body bytes still admitted in binary mode. `None` decodes events.
    body_left: Option<u64>,
    failed: Option<NetworkFailure>,
}

impl Decoder {
    /// `initial_id` is reported until the stream sets an ID. One that no
    /// stream could have set makes every later call fail.
    pub(super) fn new(initial_id: &str) -> Self {
        let valid = initial_id.len() <= MAX_LINE_BYTES
            && !initial_id
                .bytes()
                .any(|byte| matches!(byte, b'\0' | b'\r' | b'\n'));
        Self {
            framing: Framing::Head,
            block: Vec::new(),
            events: EventStream::new(if valid { initial_id } else { "" }),
            body_left: None,
            failed: (!valid).then_some(NetworkFailure::TransferFailed),
        }
    }

    /// Decode framing only, for a binary body of at most `limit` bytes.
    pub(super) fn binary(limit: u64) -> Self {
        Self {
            body_left: Some(limit),
            ..Self::new("")
        }
    }

    /// Whether the next wire byte is binary body data, which must be taken
    /// with [`Decoder::take_body`] instead of pushed.
    pub(super) fn at_body(&self) -> bool {
        self.failed.is_none()
            && self.body_left.is_some()
            && matches!(self.framing, Framing::Length(_) | Framing::ChunkData(_))
    }

    /// Take at most `max` body bytes from the front of `input`, without
    /// crossing the end of the body or of the current chunk.
    pub(super) fn take_body(&mut self, input: &mut VecDeque<u8>, max: usize) -> Vec<u8> {
        let (Framing::Length(left) | Framing::ChunkData(left)) = self.framing else {
            return Vec::new();
        };
        let count = input
            .len()
            .min(max)
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        let bytes: Vec<u8> = input.drain(..count).collect();
        let taken = count as u64;
        self.body_left = self.body_left.map(|body| body.saturating_sub(taken));
        self.framing = match (self.framing, left - taken) {
            (Framing::Length(_), 0) => Framing::Ended,
            (Framing::Length(_), left) => Framing::Length(left),
            (_, 0) => Framing::ChunkDataCr,
            (_, left) => Framing::ChunkData(left),
        };
        bytes
    }

    /// Head or trailer bytes currently held.
    pub(super) fn held(&self) -> usize {
        self.block.len()
    }

    /// In binary mode, refuse a declared size over the limit before any of its
    /// bytes, and a close-delimited body, whose truncation cannot be detected.
    fn admit(&self, framing: Framing) -> Result<Framing, NetworkFailure> {
        match (self.body_left, framing) {
            (Some(_), Framing::UntilEof) => Err(NetworkFailure::TransferFailed),
            (Some(left), Framing::Length(size) | Framing::ChunkData(size)) if size > left => {
                Err(NetworkFailure::CapacityExceeded)
            }
            _ => Ok(framing),
        }
    }

    /// Consume one wire byte and return the event it completes, if any. The
    /// byte that completes an event may also end the response.
    pub(super) fn push(&mut self, byte: u8) -> Result<Option<Vec<u8>>, NetworkFailure> {
        if let Some(failure) = self.failed {
            return Err(failure);
        }
        let result = self.step(byte);
        self.record(result)
    }

    /// Whether the response is complete. Any later byte is malformed.
    pub(super) fn ended(&self) -> bool {
        self.failed.is_none() && matches!(self.framing, Framing::Ended)
    }

    /// Report the end of the transport stream. An unfinished event is
    /// discarded; an unfinished head, body or chunk is a failure.
    pub(super) fn eof(&mut self) -> Result<(), NetworkFailure> {
        if let Some(failure) = self.failed {
            return Err(failure);
        }
        let result = match self.framing {
            Framing::Ended => Ok(()),
            Framing::UntilEof => self.finish(),
            _ => Err(NetworkFailure::TransferFailed),
        };
        self.record(result)
    }

    /// Make a failure permanent and release what was buffered.
    fn record<T>(&mut self, result: Result<T, NetworkFailure>) -> Result<T, NetworkFailure> {
        if let Err(failure) = &result {
            self.failed = Some(*failure);
            self.block = Vec::new();
            self.events = EventStream::new("");
        }
        result
    }

    fn finish(&mut self) -> Result<(), NetworkFailure> {
        self.framing = Framing::Ended;
        self.events.finish()
    }

    fn step(&mut self, byte: u8) -> Result<Option<Vec<u8>>, NetworkFailure> {
        let malformed = NetworkFailure::TransferFailed;
        self.framing = match self.framing {
            Framing::Head => {
                if !self.collect(byte)? {
                    return Ok(None);
                }
                let block = std::mem::take(&mut self.block);
                self.admit(response_framing(&block, self.body_left.is_some())?)?
            }
            Framing::Length(left) => {
                let event = self.events.push(byte)?;
                if left == 1 {
                    self.finish()?;
                } else {
                    self.framing = Framing::Length(left - 1);
                }
                return Ok(event);
            }
            Framing::UntilEof => return self.events.push(byte),
            Framing::ChunkSize { size, digits } => match byte {
                b'\r' if digits > 0 => Framing::ChunkSizeLf(size),
                b';' if digits > 0 => Framing::ChunkExtension { size, length: 0 },
                _ => {
                    let digit = char::from(byte).to_digit(16).ok_or(malformed)?;
                    if digits == MAX_CHUNK_SIZE_DIGITS {
                        return Err(NetworkFailure::CapacityExceeded);
                    }
                    Framing::ChunkSize {
                        size: (size << 4) | u64::from(digit),
                        digits: digits + 1,
                    }
                }
            },
            Framing::ChunkExtension { size, length } => match byte {
                b'\r' => Framing::ChunkSizeLf(size),
                b'\t' | b' '..=b'~' if length < MAX_CHUNK_EXTENSION_BYTES => {
                    Framing::ChunkExtension {
                        size,
                        length: length + 1,
                    }
                }
                b'\t' | b' '..=b'~' => return Err(NetworkFailure::CapacityExceeded),
                _ => return Err(malformed),
            },
            Framing::ChunkSizeLf(size) => match (byte, size) {
                (b'\n', 0) => {
                    // The CRLF just read also opens the trailer section, so an
                    // empty section ends like any other: with a blank line.
                    self.block.extend_from_slice(b"\r\n");
                    Framing::Trailers
                }
                (b'\n', size) => self.admit(Framing::ChunkData(size))?,
                _ => return Err(malformed),
            },
            Framing::ChunkData(left) => {
                let event = self.events.push(byte)?;
                self.framing = if left == 1 {
                    Framing::ChunkDataCr
                } else {
                    Framing::ChunkData(left - 1)
                };
                return Ok(event);
            }
            Framing::ChunkDataCr if byte == b'\r' => Framing::ChunkDataLf,
            Framing::ChunkDataLf if byte == b'\n' => Framing::ChunkSize { size: 0, digits: 0 },
            Framing::Trailers => {
                if self.collect(byte)? {
                    let block = std::mem::take(&mut self.block);
                    check_trailers(&block)?;
                    self.finish()?;
                }
                return Ok(None);
            }
            Framing::ChunkDataCr | Framing::ChunkDataLf | Framing::Ended => {
                return Err(malformed);
            }
        };
        if matches!(self.framing, Framing::Ended) {
            self.finish()?;
        }
        Ok(None)
    }

    /// Add a byte to the head or trailer section. True means the blank line
    /// was read. A bare CR or LF is refused at once.
    fn collect(&mut self, byte: u8) -> Result<bool, NetworkFailure> {
        let after_cr = self.block.last() == Some(&b'\r');
        if after_cr != (byte == b'\n') {
            return Err(NetworkFailure::TransferFailed);
        }
        if self.block.len() == MAX_HEAD_BYTES {
            return Err(NetworkFailure::CapacityExceeded);
        }
        self.block.push(byte);
        Ok(self.block.ends_with(b"\r\n\r\n"))
    }
}

/// Split a collected section into its first line and its `name: value` fields.
fn section(block: &[u8]) -> Result<(&str, Vec<(String, &str)>), NetworkFailure> {
    let malformed = NetworkFailure::TransferFailed;
    let text = std::str::from_utf8(block).map_err(|_| malformed)?;
    let text = text.strip_suffix("\r\n\r\n").ok_or(malformed)?;
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or_default();
    let mut fields = Vec::new();
    for line in lines {
        // An obsolete folded line starts with a space and has no valid name.
        let (name, value) = line.split_once(':').ok_or(malformed)?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            || has_control(value)
        {
            return Err(malformed);
        }
        fields.push((name.to_ascii_lowercase(), value.trim_matches([' ', '\t'])));
    }
    Ok((first, fields))
}

fn has_control(text: &str) -> bool {
    text.bytes()
        .any(|byte| byte.is_ascii_control() && byte != b'\t')
}

/// Admit only an unencoded 200 with unambiguous framing. It must be a
/// `text/event-stream` unless `binary`, which admits any media type.
fn response_framing(block: &[u8], binary: bool) -> Result<Framing, NetworkFailure> {
    let malformed = NetworkFailure::TransferFailed;
    let (status, fields) = section(block)?;
    let reason = status.strip_prefix("HTTP/1.1 200").ok_or(malformed)?;
    if !(reason.is_empty() || reason.starts_with(' ')) || has_control(reason) {
        return Err(malformed);
    }
    let (mut media, mut length, mut chunked) = (false, None, false);
    for (name, value) in fields {
        match name.as_str() {
            "content-type" if binary => {}
            "content-type" if !media && is_event_stream(value) => media = true,
            "content-length"
                if length.is_none()
                    && !value.is_empty()
                    && value.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                // Only an overflowing value can fail after the digit check.
                let parsed = value.parse::<u64>();
                length = Some(parsed.map_err(|_| NetworkFailure::CapacityExceeded)?);
            }
            "transfer-encoding" if !chunked && value.eq_ignore_ascii_case("chunked") => {
                chunked = true;
            }
            "content-encoding" if value.eq_ignore_ascii_case("identity") => {}
            "content-type" | "content-length" | "transfer-encoding" | "content-encoding" => {
                return Err(malformed);
            }
            _ => {}
        }
    }
    if !media && !binary {
        return Err(malformed);
    }
    match (chunked, length) {
        (true, Some(_)) => Err(malformed),
        (true, None) => Ok(Framing::ChunkSize { size: 0, digits: 0 }),
        (false, Some(0)) => Ok(Framing::Ended),
        (false, Some(length)) => Ok(Framing::Length(length)),
        (false, None) => Ok(Framing::UntilEof),
    }
}

/// `text/event-stream`, with at most one parameter: a UTF-8 charset.
fn is_event_stream(value: &str) -> bool {
    let (essence, parameter) = match value.split_once(';') {
        Some((essence, parameter)) => (essence, Some(parameter)),
        None => (value, None),
    };
    let blank = [' ', '\t'];
    essence
        .trim_end_matches(blank)
        .eq_ignore_ascii_case("text/event-stream")
        && parameter.is_none_or(|parameter| {
            let parameter = parameter.trim_matches(blank);
            parameter.eq_ignore_ascii_case("charset=utf-8")
                || parameter.eq_ignore_ascii_case("charset=\"utf-8\"")
        })
}

/// Trailers are discarded, but may not restate framing or the media type.
fn check_trailers(block: &[u8]) -> Result<(), NetworkFailure> {
    let (_, fields) = section(block)?;
    let forbidden = fields.iter().any(|(name, _)| {
        matches!(
            name.as_str(),
            "content-type" | "content-length" | "transfer-encoding" | "content-encoding"
        )
    });
    if forbidden {
        return Err(NetworkFailure::TransferFailed);
    }
    Ok(())
}

/// The WHATWG event-stream grammar over body bytes, except that invalid UTF-8
/// is refused instead of replaced and `retry` is ignored.
struct EventStream {
    /// The current line without its terminator.
    line: Vec<u8>,
    first_line: bool,
    /// The previous byte was CR, which already ended its line.
    after_cr: bool,
    event_type: String,
    last_id: String,
    /// Each data line followed by LF; empty when the event has none.
    data: Vec<u8>,
}

impl EventStream {
    fn new(initial_id: &str) -> Self {
        Self {
            line: Vec::new(),
            first_line: true,
            after_cr: false,
            event_type: String::new(),
            last_id: initial_id.to_owned(),
            data: Vec::new(),
        }
    }

    /// A CR ends its line at once, so an event never waits for a possible LF.
    fn push(&mut self, byte: u8) -> Result<Option<Vec<u8>>, NetworkFailure> {
        let after_cr = std::mem::replace(&mut self.after_cr, byte == b'\r');
        match byte {
            b'\n' if after_cr => Ok(None),
            b'\r' | b'\n' => self.end_line(),
            _ if self.line.len() == MAX_LINE_BYTES => Err(NetworkFailure::CapacityExceeded),
            _ => {
                self.line.push(byte);
                Ok(None)
            }
        }
    }

    fn end_line(&mut self) -> Result<Option<Vec<u8>>, NetworkFailure> {
        // CR and LF never occur inside a UTF-8 sequence, so a whole line is
        // valid exactly when its part of the stream is.
        let bytes = std::mem::take(&mut self.line);
        let mut line = std::str::from_utf8(&bytes).map_err(|_| NetworkFailure::TransferFailed)?;
        if std::mem::replace(&mut self.first_line, false) {
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        if line.is_empty() {
            return self.dispatch();
        }
        let (name, value) = match line.split_once(':') {
            Some((name, value)) => (name, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match name {
            "event" => self.event_type = value.to_owned(),
            "data" => {
                if self.data.len() + value.len() + 1 > MAX_EVENT_BYTES {
                    return Err(NetworkFailure::CapacityExceeded);
                }
                self.data.extend_from_slice(value.as_bytes());
                self.data.push(b'\n');
            }
            "id" if !value.contains('\0') => self.last_id = value.to_owned(),
            // Comments have an empty name. `retry` and unknown fields have no
            // effect, because nothing here reconnects.
            _ => {}
        }
        Ok(None)
    }

    /// A blank line. Without a data line there is no event, but an ID stays.
    fn dispatch(&mut self) -> Result<Option<Vec<u8>>, NetworkFailure> {
        let event_type = std::mem::take(&mut self.event_type);
        let mut data = std::mem::take(&mut self.data);
        if data.pop().is_none() {
            return Ok(None);
        }
        let event_type = if event_type.is_empty() {
            "message"
        } else {
            &event_type
        };
        let size = event_type.len() + self.last_id.len() + data.len() + 2;
        if size > MAX_EVENT_BYTES {
            return Err(NetworkFailure::CapacityExceeded);
        }
        let mut event = Vec::with_capacity(size);
        event.extend_from_slice(event_type.as_bytes());
        event.push(b'\n');
        event.extend_from_slice(self.last_id.as_bytes());
        event.push(b'\n');
        event.extend_from_slice(&data);
        Ok(Some(event))
    }

    /// Discard an unfinished event. A sequence cut off by the end is part of
    /// it; bytes that could never be UTF-8 are still malformed.
    fn finish(&mut self) -> Result<(), NetworkFailure> {
        let line = std::mem::take(&mut self.line);
        self.event_type = String::new();
        self.data = Vec::new();
        match std::str::from_utf8(&line) {
            Err(error) if error.error_len().is_some() => Err(NetworkFailure::TransferFailed),
            _ => Ok(()),
        }
    }
}
