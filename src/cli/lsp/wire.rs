//! Framed JSON messages with bounded headers and bodies. A refused frame is
//! skipped without being retained, and reading resumes at the next header.
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

/// One source document takes at most six JSON bytes for each of its bytes.
pub(super) const MAX_MESSAGE: u64 = 8 << 20;
const MAX_HEADER_LINE: u64 = 1024;
const LENGTH: &str = "content-length:";

pub(super) enum Frame {
    Message(Value),
    Refused(String),
}

/// Read one frame, or `None` at the end of the input.
pub(super) fn read(input: &mut impl BufRead, recovering: bool) -> io::Result<Option<Frame>> {
    let mut length = None;
    let mut started = false;
    let mut line = Vec::new();
    loop {
        line.clear();
        let limited = input
            .by_ref()
            .take(MAX_HEADER_LINE)
            .read_until(b'\n', &mut line)?;
        if limited == 0 {
            return Ok(None);
        }
        if !line.ends_with(b"\n") {
            // Discard the remainder of this one overlong field in place.
            // Neither its suffix nor its CRLF starts a new header.
            input.skip_until(b'\n')?;
            started = true;
            continue;
        }
        line.make_ascii_lowercase();
        let text = String::from_utf8_lossy(&line);
        if text == "\r\n" || text == "\n" {
            match length {
                Some(length) => return body(input, length),
                None if started => {
                    return Ok(Some(Frame::Refused(
                        "message has no valid Content-Length header".to_owned(),
                    )))
                }
                None => continue,
            }
        }
        if let Some(value) = text.strip_prefix(LENGTH) {
            length = value.trim().parse::<u64>().ok();
        } else if recovering && !started {
            // A short body can leave JSON before the next field on the same
            // line. Only try to recover a malformed first field name. Never
            // interpret a suffix of an extension field or its value.
            if let Some((name, _)) = text.split_once(':') {
                if name.bytes().any(|b| !is_field_byte(b)) {
                    if let Some((_, value)) = text.rsplit_once(LENGTH) {
                        length = value.trim().parse::<u64>().ok();
                    }
                }
            }
        }
        started = true;
    }
}

fn is_field_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

fn body(input: &mut impl BufRead, length: u64) -> io::Result<Option<Frame>> {
    let mut body = input.by_ref().take(length);
    if length > MAX_MESSAGE {
        io::copy(&mut body, &mut io::sink())?;
        return Ok(Some(Frame::Refused(format!(
            "message of {length} bytes exceeds {MAX_MESSAGE} bytes"
        ))));
    }
    let mut bytes = Vec::new();
    if body.read_to_end(&mut bytes)? as u64 != length {
        return Ok(None);
    }
    Ok(Some(match serde_json::from_slice(&bytes) {
        Ok(value) => Frame::Message(value),
        Err(error) => Frame::Refused(format!("message is not valid JSON: {error}")),
    }))
}

pub(super) fn write(output: &mut impl Write, message: &Value) -> io::Result<()> {
    let body = message.to_string();
    write!(output, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    output.flush()
}

#[test]
fn extension_fields_and_split_lines_keep_the_original_frame() {
    use std::io::BufReader;
    let message = serde_json::json!({"value": "a🐈"});
    let bytes = message.to_string();
    let real = format!("CoNtEnT-LeNgTh: {}\r\n", bytes.len());
    let prefix = format!("X: {}", "a".repeat(MAX_HEADER_LINE as usize - 3));
    for field in [
        "X-Content-Length: 1".to_owned(),
        "X-Comment: Content-Length: 0".to_owned(),
        prefix.clone(),
        format!("{prefix}Content-Length: 1"),
        format!("{prefix}{}", "a".repeat(4096)),
    ] {
        for headers in [format!("{field}\r\n{real}"), format!("{real}{field}\r\n")] {
            let frame = format!("{headers}\r\n{bytes}{real}\r\n{bytes}");
            for capacity in [1, 16, 1024, 8192] {
                for recovering in [true, false] {
                    let mut input = BufReader::with_capacity(capacity, frame.as_bytes());
                    for retry in [recovering, false] {
                        assert!(matches!(read(&mut input, retry).unwrap(),
                            Some(Frame::Message(value)) if value == message));
                    }
                    assert!(read(&mut input, false).unwrap().is_none());
                }
            }
        }
    }
}

#[test]
fn only_a_refused_frame_can_trigger_short_body_recovery() {
    let extra = b"X-Content-Length: 2\r\n\r\n{}";
    let tail = b"}Content-Length: 2\r\n\r\n{}";
    for mut header in [&extra[..], &tail[..]] {
        assert!(matches!(
            read(&mut header, false).unwrap(),
            Some(Frame::Refused(_))
        ));
    }
    assert!(matches!(
        read(&mut &extra[..], true).unwrap(),
        Some(Frame::Refused(_))
    ));
    assert!(matches!(
        read(&mut &tail[..], true).unwrap(),
        Some(Frame::Message(_))
    ));
    let mut broken = &b"Content-Length: 1\r\n\r\n{\"a\":2}Content-Length: 2\r\n\r\n{}"[..];
    assert!(matches!(
        read(&mut broken, false).unwrap(),
        Some(Frame::Refused(_))
    ));
    assert!(matches!(
        read(&mut broken, true).unwrap(),
        Some(Frame::Message(_))
    ));
}
