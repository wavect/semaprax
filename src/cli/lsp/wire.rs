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
pub(super) fn read(input: &mut impl BufRead) -> io::Result<Option<Frame>> {
    let mut length = None;
    let mut started = false;
    loop {
        let mut line = Vec::new();
        let limited = input
            .by_ref()
            .take(MAX_HEADER_LINE)
            .read_until(b'\n', &mut line)?;
        if limited == 0 {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&line).to_ascii_lowercase();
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
        started = true;
        // After a wrong length the next header can follow leftover bytes on
        // the same line, so the last occurrence decides.
        if let Some(at) = text.rfind(LENGTH) {
            length = text[at + LENGTH.len()..].trim().parse::<u64>().ok();
        }
    }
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
