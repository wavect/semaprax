//! A single private worker for a bounded sequence of edits to one source file.
//! A request is the exact current source digest and LF. A response is the
//! unmodified full standalone receipt. No caller path travels over this pipe.
use super::{stop, LIMIT};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const REQUEST: usize = 7 + 64 + 1;
const COUNT: usize = 32;

fn invalid() -> io::Error {
    io::Error::other("invalid contract session frame")
}

fn expired() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "contract session deadline")
}

type Frame = io::Result<Option<Vec<u8>>>;

fn lines(reader: impl Read + Send + 'static, limit: u64) -> io::Result<Receiver<Frame>> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new().spawn(move || {
        let mut reader = BufReader::new(reader);
        loop {
            let mut line = Vec::new();
            let frame = match reader.by_ref().take(limit + 1).read_until(b'\n', &mut line) {
                Ok(0) => Ok(None),
                Ok(n) if n as u64 <= limit && line.ends_with(b"\n") => Ok(Some(line)),
                _ => Err(invalid()),
            };
            let done = !matches!(frame, Ok(Some(_)));
            if send.send(frame).is_err() || done {
                break;
            }
        }
    })?;
    Ok(receive)
}

fn next(receiver: &Receiver<Frame>, deadline: Instant) -> Frame {
    let left = deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(expired)?;
    receiver.recv_timeout(left).map_err(|e| match e {
        mpsc::RecvTimeoutError::Timeout => expired(),
        mpsc::RecvTimeoutError::Disconnected => invalid(),
    })?
}

fn exchange(child: &mut Child, timeout: Duration) -> io::Result<bool> {
    let requests = lines(io::stdin(), REQUEST as u64)?;
    let replies = lines(child.stdout.take().ok_or_else(invalid)?, LIMIT)?;
    // The session worker is silent on stderr. Reading only a single byte
    // also bounds a misbehaving helper without retaining its output.
    let errors = lines(child.stderr.take().ok_or_else(invalid)?.take(1), 1)?;
    let mut input = child.stdin.take().ok_or_else(invalid)?;
    let mut trust = None;
    let mut count = 0;
    while let Some(request) = next(&requests, Instant::now() + timeout)? {
        let deadline = Instant::now() + timeout;
        if count == COUNT
            || request.len() != REQUEST
            || !request.starts_with(b"sha256:")
            || !request[7..REQUEST - 1]
                .iter()
                .all(|&b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(invalid());
        }
        count += 1;
        input.write_all(&request)?;
        input.flush()?;
        let wire = next(&replies, deadline)?.ok_or_else(invalid)?;
        if !matches!(errors.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return Err(invalid());
        }
        let value: serde_json::Value = serde_json::from_slice(&wire).map_err(|_| invalid())?;
        if value["schema"] != "semaprax.contract-verification.v1"
            || value["authority"] != "none"
            || value["runtime_limits_proved"] != false
            || value["source"].as_str().map(str::as_bytes) != Some(&request[..REQUEST - 1])
            || !matches!(
                value["status"].as_str(),
                Some("proved" | "refuted" | "incomplete")
            )
            || !value["analysis"].is_object()
            || !value["tools"].is_object()
            || !value["compiler"].is_string()
        {
            return Err(invalid());
        }
        let current = (value["compiler"].clone(), value["tools"].clone());
        if trust.as_ref().is_some_and(|pinned| pinned != &current) {
            return Err(invalid());
        }
        trust = Some(current);
        if Instant::now() >= deadline {
            return Err(expired());
        }
        let mut out = io::stdout().lock();
        out.write_all(&wire)?;
        out.flush()?;
    }
    drop(input);
    let deadline = Instant::now() + timeout;
    if next(&replies, deadline)?.is_some() || next(&errors, deadline)?.is_some() {
        return Err(invalid());
    }
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(expired())
}

pub(super) fn run(command: &mut Command, timeout: Duration) -> io::Result<(u8, Vec<u8>)> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if !exchange(&mut child, timeout).inspect_err(|_| stop(&mut child))? {
        return Err(invalid());
    }
    Ok((0, Vec::new()))
}
