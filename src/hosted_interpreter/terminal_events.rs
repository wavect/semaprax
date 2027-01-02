//! Bounded terminal-event decoding for caller-owned input; no ambient handles.

use std::collections::VecDeque;

pub mod session;
mod transcript;
pub use transcript::{run_program, RunError, TRANSCRIPT_HEADER};

const MAX_INPUT: usize = 65_536;
const MAX_PENDING: usize = 8_192;
const MAX_EVENT: usize = 4_096;
const MAX_EVENTS: usize = 4_096;
const PASTE_START: &[u8] = b"\x1b[200~";
const PASTE_END: &[u8] = b"\x1b[201~";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Key {
    Character(char),
    Control(char),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Backspace,
    Escape,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    Key(Key),
    Paste(String),
    Resize { rows: u16, columns: u16 },
    Reply(String),
    End,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Capacity,
    Invalid,
    Closed,
    Incomplete,
}

/// One caller-supplied byte stream. Invalid input and exhaustion are sticky.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
    // Next unexamined byte of an OSC/DCS/APC payload. A trailing ESC is
    // retained for the next chunk so split ST terminators are recognized.
    control_scan: usize,
    ready: VecDeque<Event>,
    bytes: usize,
    events: usize,
    ended: bool,
    error: Option<Error>,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    fn fail<T>(&mut self, error: Error) -> Result<T, Error> {
        self.pending.clear();
        self.control_scan = 0;
        self.ready.clear();
        self.error = Some(error);
        Err(error)
    }

    fn enqueue(&mut self, event: Event) -> Result<(), Error> {
        if self.events >= MAX_EVENTS {
            return self.fail(Error::Capacity);
        }
        self.events += 1;
        self.ready.push_back(event);
        Ok(())
    }

    /// Deliver one ordered chunk. The caller retains all input authority.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.ended {
            return Err(Error::Closed);
        }
        let Some(total) = self.bytes.checked_add(bytes.len()) else {
            return self.fail(Error::Capacity);
        };
        if total > MAX_INPUT || bytes.len() > MAX_PENDING.saturating_sub(self.pending.len()) {
            return self.fail(Error::Capacity);
        }
        self.bytes = total;
        self.pending.extend_from_slice(bytes);
        self.parse(false)
    }

    /// Add a host-observed size; no ambient signal or terminal is read.
    pub fn resize(&mut self, rows: u16, columns: u16) -> Result<(), Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.ended {
            return Err(Error::Closed);
        }
        if rows == 0 || columns == 0 {
            return self.fail(Error::Invalid);
        }
        self.enqueue(Event::Resize { rows, columns })
    }

    /// Resolve a standalone Escape after the host-selected input timeout.
    pub fn flush_escape(&mut self) -> Result<(), Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.ended {
            return Err(Error::Closed);
        }
        if self.pending != b"\x1b" {
            return self.fail(Error::Invalid);
        }
        self.pending.clear();
        self.enqueue(Event::Key(Key::Escape))
    }

    pub fn finish(&mut self) -> Result<(), Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.ended {
            return Err(Error::Closed);
        }
        if self.pending == b"\x1b" {
            self.flush_escape()?;
        }
        self.parse(true)?;
        if !self.pending.is_empty() {
            return self.fail(Error::Invalid);
        }
        self.ended = true;
        self.enqueue(Event::End)
    }

    pub fn next_event(&mut self) -> Result<Option<Event>, Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok(self.ready.pop_front())
    }

    fn parse(&mut self, eof: bool) -> Result<(), Error> {
        loop {
            if self.pending.is_empty() {
                return Ok(());
            }
            let data = self.pending.as_slice();
            let (length, event) = if data[0] == 0x1b {
                if PASTE_START.starts_with(data) && data.len() < PASTE_START.len() {
                    break;
                }
                if data.starts_with(PASTE_START) {
                    let rest = &data[PASTE_START.len()..];
                    let Some(end) = rest.windows(PASTE_END.len()).position(|at| at == PASTE_END)
                    else {
                        if rest.len() > MAX_EVENT + PASTE_END.len() - 1 {
                            return self.fail(Error::Capacity);
                        }
                        break;
                    };
                    if end > MAX_EVENT {
                        return self.fail(Error::Capacity);
                    }
                    let Ok(text) = std::str::from_utf8(&rest[..end]) else {
                        return self.fail(Error::Invalid);
                    };
                    (
                        PASTE_START.len() + end + PASTE_END.len(),
                        Event::Paste(text.to_owned()),
                    )
                } else if data.len() >= 2 && matches!(data[1], b']' | b'P' | b'_') {
                    let mut at = self.control_scan.max(2);
                    let mut end = None;
                    while at < data.len() {
                        let byte = data[at];
                        if byte == 0x1b {
                            if at + 1 == data.len() {
                                break;
                            }
                            if data[at + 1] != b'\\' {
                                return self.fail(Error::Invalid);
                            }
                            end = Some(at + 2);
                            break;
                        }
                        if byte == 0x07 && data[1] == b']' {
                            end = Some(at + 1);
                            break;
                        }
                        if byte < 0x20 || byte == 0x7f {
                            return self.fail(Error::Invalid);
                        }
                        at += 1;
                    }
                    self.control_scan = at;
                    let Some(length) = end else {
                        if data.len() >= MAX_EVENT {
                            return self.fail(Error::Capacity);
                        }
                        break;
                    };
                    if length > MAX_EVENT {
                        return self.fail(Error::Capacity);
                    }
                    let Ok(text) = std::str::from_utf8(&data[..length]) else {
                        return self.fail(Error::Invalid);
                    };
                    (length, Event::Reply(text.to_owned()))
                } else {
                    if data.len() < 2 {
                        break;
                    }
                    if data[1] != b'[' {
                        return self.fail(Error::Invalid);
                    }
                    let Some(end) = data[2..].iter().position(|&b| (0x40..=0x7e).contains(&b))
                    else {
                        if data.len() > MAX_EVENT {
                            return self.fail(Error::Capacity);
                        }
                        break;
                    };
                    let length = end + 3;
                    if length > MAX_EVENT
                        || !data[2..length - 1]
                            .iter()
                            .all(|&b| (0x20..=0x3f).contains(&b))
                    {
                        return self.fail(Error::Invalid);
                    }
                    let event = match &data[..length] {
                        b"\x1b[A" => Event::Key(Key::Up),
                        b"\x1b[B" => Event::Key(Key::Down),
                        b"\x1b[C" => Event::Key(Key::Right),
                        b"\x1b[D" => Event::Key(Key::Left),
                        b"\x1b[201~" => return self.fail(Error::Invalid),
                        bytes => Event::Reply(
                            String::from_utf8(bytes.to_vec()).map_err(|_| Error::Invalid)?,
                        ),
                    };
                    (length, event)
                }
            } else if data[0] == b'\r' || data[0] == b'\n' {
                (1, Event::Key(Key::Enter))
            } else if data[0] == 0x7f || data[0] == 0x08 {
                (1, Event::Key(Key::Backspace))
            } else if (1..=26).contains(&data[0]) {
                (1, Event::Key(Key::Control(char::from(b'a' + data[0] - 1))))
            } else {
                if data[0] < 0x20 {
                    return self.fail(Error::Invalid);
                }
                let size = match data[0] {
                    0x20..=0x7e => 1,
                    0xc2..=0xdf => 2,
                    0xe0..=0xef => 3,
                    0xf0..=0xf4 => 4,
                    _ => return self.fail(Error::Invalid),
                };
                if data.len() < size {
                    break;
                }
                let Ok(text) = std::str::from_utf8(&data[..size]) else {
                    return self.fail(Error::Invalid);
                };
                (
                    size,
                    Event::Key(Key::Character(text.chars().next().unwrap())),
                )
            };
            self.pending.drain(..length);
            self.control_scan = 0;
            self.enqueue(event)?;
        }
        if eof {
            self.fail(Error::Invalid)
        } else {
            Ok(())
        }
    }
}

/// Raw mode only on an explicitly supplied terminal handle. Drop restores it.
#[cfg(unix)]
pub struct RawMode<'a, F: std::os::fd::AsFd> {
    input: &'a mut F,
    original: Option<rustix::termios::Termios>,
}

#[cfg(unix)]
impl<'a, F: std::os::fd::AsFd> RawMode<'a, F> {
    pub fn acquire(input: &'a mut F) -> std::io::Result<Self> {
        use rustix::termios::{tcgetattr, tcsetattr, OptionalActions};
        let original = tcgetattr(&*input)?;
        let mut raw = original.clone();
        raw.make_raw();
        tcsetattr(&*input, OptionalActions::Now, &raw)?;
        Ok(Self {
            input,
            original: Some(original),
        })
    }
    pub fn input(&self) -> &F {
        &*self.input
    }

    /// Query only this same caller-supplied terminal; the host decides when to poll.
    pub fn size(&self) -> std::io::Result<(u16, u16)> {
        let size = rustix::termios::tcgetwinsize(&*self.input)?;
        if size.ws_row == 0 || size.ws_col == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "terminal size unavailable",
            ));
        }
        Ok((size.ws_row, size.ws_col))
    }
    pub fn close(mut self) -> std::io::Result<()> {
        self.restore()
    }
    fn restore(&mut self) -> std::io::Result<()> {
        if let Some(original) = &self.original {
            rustix::termios::tcsetattr(
                &*self.input,
                rustix::termios::OptionalActions::Now,
                original,
            )?;
            self.original = None;
        }
        Ok(())
    }
}

#[cfg(unix)]
impl<F: std::os::fd::AsFd> Drop for RawMode<'_, F> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
