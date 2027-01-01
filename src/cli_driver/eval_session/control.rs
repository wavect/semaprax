//! Expression sessions whose requests can time out or be cancelled.
//!
//! One thread reads frames and decides cancellations as they arrive. The
//! calling thread keeps the session, evaluates, and is the only writer, so
//! replies have the order of the requests. A reply to `cancel` therefore
//! follows the reply of the request it stopped.
//!
//! A request ends in exactly one atomic step of its [`Ticket`]: it is either
//! settled by the evaluating thread or cancelled by the reader. Only a settled
//! request may replace the session, so a cancelled mutation never does.
//!
//! Limits are cooperative. The interpreter asks before each step; the parser,
//! the checker and the loader of a Project run to their end first.

use super::{
    digest, envelope, protocol, refused, reply, Protocol, FRAMES, REQUEST, SESSION_INPUT,
    SESSION_OUTPUT,
};
use semaprax::declared_inputs::{CaseBudget, CaseRun};
use serde::de::{Deserialize, Deserializer, Error as _, MapAccess, Visitor};
use serde_json::{json, Map, Value};
use std::collections::VecDeque;
use std::io::{self, BufRead, Read as _, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Frames that are read but not yet taken. The reader then waits, so a later
/// `cancel` is seen only once there is room.
const QUEUE: usize = 8;

const INVALID: &str = "received an invalid request";
const UNREADABLE: &str = "could not read a request";

const OPEN: u8 = 0;
const SETTLED: u8 = 1;
const CANCELLED: u8 = 2;

/// The one decision of how a request ends.
struct Ticket {
    request: String,
    phase: AtomicU8,
}

impl Ticket {
    fn is(&self, phase: u8) -> bool {
        self.phase.load(Ordering::Acquire) == phase
    }

    /// Move to `phase` unless the other end was decided first.
    fn end(&self, phase: u8) -> bool {
        match self
            .phase
            .compare_exchange(OPEN, phase, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => true,
            Err(decided) => decided == phase,
        }
    }
}

struct Work {
    frame: Vec<u8>,
    fields: Map<String, Value>,
    timeout_ms: Option<u64>,
    ticket: Arc<Ticket>,
}

enum Item {
    Work(Work),
    /// A decided `cancel`, waiting for its turn to be answered.
    Cancel {
        frame: Vec<u8>,
        body: Value,
    },
    End(Result<(), &'static str>),
}

#[derive(Default)]
struct State {
    items: VecDeque<Item>,
    active: Option<Arc<Ticket>>,
    closed: bool,
}

/// The bounded line between the reader and the evaluating thread.
#[derive(Default)]
struct Line {
    state: Mutex<State>,
    changed: Condvar,
}

impl Line {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Add `item` when there is room. False once the other side has ended.
    fn push(&self, item: Item) -> bool {
        let mut state = self.lock();
        while state.items.len() >= QUEUE && !state.closed {
            state = self.wait(state);
        }
        if state.closed {
            return false;
        }
        state.items.push_back(item);
        self.changed.notify_all();
        true
    }

    fn take(&self) -> Item {
        let mut state = self.lock();
        state.active = None;
        loop {
            if let Some(item) = state.items.pop_front() {
                if let Item::Work(work) = &item {
                    state.active = Some(Arc::clone(&work.ticket));
                }
                self.changed.notify_all();
                return item;
            }
            if state.closed {
                return Item::End(Err(UNREADABLE));
            }
            state = self.wait(state);
        }
    }

    /// Cancel `request` if it is the current one: the oldest request whose end
    /// is not settled. That is the running one, or the next one to run.
    fn cancel(&self, request: &str) -> bool {
        let state = self.lock();
        let waiting = || {
            state.items.iter().find_map(|item| match item {
                Item::Work(work) => Some(&work.ticket),
                _ => None,
            })
        };
        state
            .active
            .as_ref()
            .filter(|ticket| !ticket.is(SETTLED))
            .or_else(waiting)
            .is_some_and(|ticket| ticket.request == request && ticket.end(CANCELLED))
    }
}

/// Ends the line when either side stops, also by a panic.
struct Close<'a>(&'a Line);

impl Drop for Close<'_> {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.changed.notify_all();
    }
}

/// An object in which no name occurs twice. An ordinary map would keep the
/// last one and hide the others from the strict request type.
struct Fields(Map<String, Value>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Fields;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object without duplicate fields")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Fields, A::Error> {
                let mut fields = Map::new();
                while let Some((name, value)) = access.next_entry::<String, Value>()? {
                    if fields.insert(name, value).is_some() {
                        return Err(A::Error::custom("duplicate field"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        deserializer.deserialize_map(Object)
    }
}

pub(super) fn serve<S: Protocol>(session: S) -> Result<(), u8> {
    converse(session, || io::stdin().lock(), &mut io::stdout().lock()).map_err(protocol)
}

fn converse<S: Protocol, R: BufRead>(
    mut session: S,
    input: impl FnOnce() -> R + Send + 'static,
    output: &mut impl Write,
) -> Result<(), &'static str> {
    let line = Arc::new(Line::default());
    let _close = Close(&line);
    let reader = Arc::clone(&line);
    // It only reads and never evaluates. It is not joined: after an error here
    // it may still wait for input, which ends with the process.
    std::thread::Builder::new()
        .name("semaprax-session-reader".to_owned())
        .spawn(move || {
            let _close = Close(&reader);
            read(input(), &reader);
        })
        .map_err(|_| "could not start its reader")?;
    let mut output_left = SESSION_OUTPUT;
    loop {
        let text = match line.take() {
            Item::Work(work) => answer(&mut session, work)?,
            Item::Cancel { frame, body } => envelope(&session, body, &frame),
            Item::End(end) => return end,
        };
        if text.len() > output_left {
            return Err("response limit exceeded");
        }
        output_left -= text.len();
        output
            .write_all(text.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|_| "could not write a response")?;
    }
}

/// Evaluate on a copy. It becomes the session only if the request settles
/// before a cancellation and within its time.
fn answer<S: Protocol>(session: &mut S, work: Work) -> Result<String, &'static str> {
    let Work {
        frame,
        fields,
        timeout_ms,
        ticket,
    } = work;
    let request =
        serde_json::from_value::<S::Request>(Value::Object(fields)).map_err(|_| INVALID)?;
    let mut candidate = session.clone();
    let run = if timeout_ms == Some(0) || ticket.is(CANCELLED) {
        CaseRun::NotRun
    } else {
        let start = Instant::now();
        let watched = Arc::clone(&ticket);
        // A cancellation is a clock that has reached every deadline.
        let clock = move || {
            if watched.is(CANCELLED) {
                Duration::MAX
            } else {
                start.elapsed()
            }
        };
        let limit = timeout_ms.map_or(Duration::MAX, Duration::from_millis);
        CaseBudget::with_clock(limit, clock).run(|| reply(&mut candidate, request, &frame))
    };
    if !ticket.end(SETTLED) {
        let body = refused("cancelled", "the request was cancelled; nothing changed");
        return Ok(envelope(session, body, &frame));
    }
    match run {
        CaseRun::Finished(text) => {
            *session = candidate;
            Ok(text)
        }
        CaseRun::TimedOut | CaseRun::NotRun => {
            let body = refused("timed_out", "the request timed out; nothing changed");
            Ok(envelope(session, body, &frame))
        }
    }
}

fn read(mut input: impl BufRead, line: &Line) {
    let mut input_left = SESSION_INPUT;
    let mut frames = 0;
    loop {
        let item = match next_frame(&mut input, &mut input_left, frames) {
            Ok(Some(frame)) => receive(frame, line).unwrap_or_else(|error| Item::End(Err(error))),
            Ok(None) => Item::End(Ok(())),
            Err(error) => Item::End(Err(error)),
        };
        frames += 1;
        let last = matches!(item, Item::End(_));
        if !line.push(item) || last {
            return;
        }
    }
}

/// The next frame without its LF, under the bounds of an ordinary session.
fn next_frame(
    input: &mut impl BufRead,
    input_left: &mut usize,
    frames: usize,
) -> Result<Option<Vec<u8>>, &'static str> {
    let mut frame = Vec::new();
    let read = input
        .take((REQUEST + 2).min(*input_left + 1) as u64)
        .read_until(b'\n', &mut frame)
        .map_err(|_| UNREADABLE)?;
    if read == 0 && frames != 0 {
        return Ok(None);
    }
    if frames == FRAMES || read > *input_left {
        return Err("input or frame limit exceeded");
    }
    *input_left -= read;
    if frame.pop() != Some(b'\n') || frame.contains(&b'\r') || frame.len() > REQUEST {
        return Err("expects LF-terminated JSON lines of bounded size");
    }
    Ok(Some(frame))
}

/// Decide a `cancel` now, before it waits for room or for its turn.
fn receive(frame: Vec<u8>, line: &Line) -> Result<Item, &'static str> {
    let Fields(mut fields) = serde_json::from_slice(&frame).map_err(|_| INVALID)?;
    if fields.get("op").and_then(Value::as_str) == Some("cancel") {
        let request = match fields.get("request") {
            Some(Value::String(request)) if fields.len() == 2 => request,
            _ => return Err(INVALID),
        };
        let body = if line.cancel(request) {
            json!({"status":"ok", "cancelled":request})
        } else {
            refused("not_running", "the named request is not the current one")
        };
        return Ok(Item::Cancel { frame, body });
    }
    let timeout_ms = match fields.remove("timeout_ms") {
        Some(limit) => Some(limit.as_u64().ok_or(INVALID)?),
        None => None,
    };
    let ticket = Arc::new(Ticket {
        request: digest(&frame),
        phase: AtomicU8::new(OPEN),
    });
    Ok(Item::Work(Work {
        frame,
        fields,
        timeout_ms,
        ticket,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Cursor, Read};
    use std::sync::Barrier;

    const MODULE: &str = "module app.main;\n\n@id(\"main\")\nfn main() -> i64\n{\n    1 + 2\n}\n";

    fn replies(output: &[u8]) -> Vec<Value> {
        std::str::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn standalone(input: String) -> (Result<(), &'static str>, Vec<Value>) {
        let mut output = Vec::new();
        let end = converse(
            super::super::Session::default(),
            move || Cursor::new(input.into_bytes()),
            &mut output,
        );
        (end, replies(&output))
    }

    fn work(frame: &str) -> Vec<u8> {
        frame.as_bytes().to_vec()
    }

    #[test]
    fn a_timeout_changes_nothing_and_the_same_version_recovers() {
        let input = [
            json!({"op":"reset", "at":0, "source":MODULE}),
            json!({"op":"let", "at":1, "name":"n", "expr":"41", "timeout_ms":0}),
            json!({"op":"let", "at":1, "name":"n", "expr":"41", "timeout_ms":600_000}),
            json!({"op":"eval", "at":2, "expr":"n + 1"}),
        ]
        .map(|request| format!("{request}\n"))
        .concat();
        let (end, replies) = standalone(input);
        assert_eq!(end, Ok(()));
        assert_eq!(replies[1]["code"], "timed_out");
        assert_eq!(replies[1]["version"], 1);
        assert_eq!(replies[2]["version"], 2, "{}", replies[2]);
        assert_eq!(replies[3]["value"], "42", "{}", replies[3]);
    }

    #[test]
    fn duplicate_unknown_and_mistyped_fields_end_the_session() {
        for frame in [
            r#"{"op":"eval","at":0,"expr":"1","timeout_ms":1,"timeout_ms":1}"#,
            r#"{"op":"eval","at":0,"at":0,"expr":"1"}"#,
            r#"{"op":"eval","op":"cancel","request":"x"}"#,
            r#"{"op":"eval","at":0,"expr":"1","timeout_ms":-1}"#,
            r#"{"op":"eval","at":0,"expr":"1","timeout_ms":null}"#,
            r#"{"op":"eval","at":0,"expr":"1","other":1}"#,
            r#"{"op":"cancel","request":"x","timeout_ms":1}"#,
            r#"{"op":"cancel"}"#,
            "[]",
        ] {
            let (end, replies) = standalone(format!("{frame}\n"));
            assert_eq!(end, Err(INVALID), "{frame}");
            assert!(replies.is_empty(), "{frame}");
        }
        assert!(standalone(String::new()).0.is_err());
    }

    /// Input whose next chunk may wait for another thread.
    enum Step {
        Bytes(String),
        Wait(Arc<Barrier>),
    }

    struct Script(VecDeque<Step>);

    impl Read for Script {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            loop {
                match self.0.pop_front() {
                    Some(Step::Wait(barrier)) => {
                        barrier.wait();
                    }
                    Some(Step::Bytes(bytes)) => {
                        buffer[..bytes.len()].copy_from_slice(bytes.as_bytes());
                        return Ok(bytes.len());
                    }
                    None => return Ok(0),
                }
            }
        }
    }

    #[derive(Clone)]
    struct Held {
        version: u64,
        started: Arc<Barrier>,
        finish: Arc<Barrier>,
    }

    impl Protocol for Held {
        type Request = Value;

        fn handle(&mut self, request: Value) -> Result<Value, Value> {
            if request["op"] == "hold" {
                self.started.wait();
                self.finish.wait();
            }
            self.version += 1;
            Ok(json!({"status":"ok"}))
        }

        fn describe(&self, reply: &mut Value) {
            reply["version"] = json!(self.version);
        }
    }

    #[test]
    fn a_cancelled_mutation_is_not_kept_even_when_it_finishes() {
        let started = Arc::new(Barrier::new(2));
        let finish = Arc::new(Barrier::new(2));
        let hold = r#"{"op":"hold"}"#;
        let cancel = json!({"op":"cancel", "request":digest(hold.as_bytes())});
        let script = Script(VecDeque::from([
            Step::Bytes(format!("{hold}\n")),
            Step::Wait(Arc::clone(&started)),
            Step::Bytes(format!(
                "{}\n",
                json!({"op":"cancel", "request":"sha256:0"})
            )),
            Step::Bytes(format!("{cancel}\n")),
            // The reader comes back here only after it has decided the cancel.
            Step::Wait(Arc::clone(&finish)),
            Step::Bytes("{\"op\":\"next\"}\n".to_owned()),
        ]));
        let session = Held {
            version: 0,
            started,
            finish,
        };
        let mut output = Vec::new();
        converse(session, move || BufReader::new(script), &mut output).unwrap();
        let replies = replies(&output);
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["code"], "cancelled");
        assert_eq!(replies[0]["version"], 0);
        assert_eq!(replies[1]["code"], "not_running");
        assert_eq!(replies[2]["status"], "ok");
        assert_eq!(replies[2]["cancelled"], replies[0]["request"]);
        assert_eq!(replies[2]["version"], 0);
        assert_eq!(
            (&replies[3]["status"], &replies[3]["version"]),
            (&json!("ok"), &json!(1))
        );
    }

    #[test]
    fn only_the_oldest_unsettled_request_can_be_cancelled() {
        let line = Line::default();
        let (first, second) = (r#"{"op":"a"}"#, r#"{"op":"b"}"#);
        for frame in [first, second] {
            assert!(line.push(receive(work(frame), &line).unwrap()));
        }
        assert!(!line.cancel(&digest(second.as_bytes())));
        let Item::Work(running) = line.take() else {
            panic!("expected the first request");
        };
        assert!(!line.cancel(&digest(second.as_bytes())));
        assert!(running.ticket.end(SETTLED));
        // Too late for the first one, and the second is now the current one.
        assert!(!line.cancel(&digest(first.as_bytes())));
        assert!(line.cancel(&digest(second.as_bytes())));
        let Item::Work(next) = line.take() else {
            panic!("expected the second request");
        };
        assert!(!next.ticket.end(SETTLED));
    }
}
