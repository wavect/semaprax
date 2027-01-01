//! One running checked program that redraws between terminal events.
use semaprax::agent_runtime::AgentCancellation;
use semaprax::hir::ResolvedProgram;
use semaprax::hosted_interpreter::terminal_events::{
    session::{run_script, ScriptStep, SessionEnd, SessionError, SessionGrant, SessionResult},
    Error,
};
use semaprax::interpreter::ResolvedEvaluationOutcome;
use std::io::ErrorKind;
use std::time::Duration;

const PROGRAM: &str = include_str!("../../examples/terminal_app.spx");

fn resolved(source: &str) -> ResolvedProgram {
    let program =
        semaprax::check(source, "terminal_app.spx").unwrap_or_else(|error| panic!("{error:?}"));
    semaprax::hir::resolve(&program).unwrap_or_else(|error| panic!("{error:?}"))
}

fn grant(milliseconds: u64) -> Option<SessionGrant> {
    Some(SessionGrant::new(Duration::from_millis(milliseconds)).unwrap())
}

fn status(result: &SessionResult) -> i64 {
    match result.command.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(status) => status,
        ref other => panic!("{other:?}"),
    }
}

fn bytes(text: &str) -> ScriptStep {
    ScriptStep::Bytes(text.as_bytes().to_vec())
}

fn replay(steps: Vec<ScriptStep>) -> (SessionResult, String) {
    let result = run_script(
        &resolved(PROGRAM),
        grant(1),
        steps,
        &AgentCancellation::new(),
    )
    .unwrap();
    let output = String::from_utf8(result.command.stdout.clone()).unwrap();
    (result, output)
}

#[test]
fn replay_is_deterministic_and_keeps_state_between_events() {
    let steps = vec![
        ScriptStep::Resize {
            rows: 24,
            columns: 80,
        },
        bytes("a"),
        ScriptStep::Timeout,
        ScriptStep::Bytes(vec![0xc3]),
        ScriptStep::Bytes(vec![0xa9]),
        // A paste and a reply are data, also where they spell controls.
        bytes("\x1b[200~\x03\r\x1b[201~\x1b]0;rm -rf\x07"),
        bytes("\r"),
        // The program has stopped and never asks for this key.
        bytes("z"),
    ];
    let (result, output) = replay(steps.clone());
    assert_eq!(status(&result), 0);
    assert_eq!(result.end, SessionEnd::Program);
    assert_eq!(
        output,
        "ready\r\n\
         resize keys=0 line= size=24x80\r\n\
         key keys=1 line=a size=24x80\r\n\
         idle keys=1 line=a size=24x80\r\n\
         key keys=2 line=aé size=24x80\r\n\
         paste keys=2 line=aé size=24x80\r\n\
         reply keys=2 line=aé size=24x80\r\n\
         done keys=2 line=aé size=24x80\r\n"
    );
    assert_eq!(replay(steps).1, output);
}

#[test]
fn a_session_outlasts_the_file_operation_limit() {
    let (result, output) = replay(vec![bytes(&"x".repeat(200))]);
    assert_eq!((status(&result), result.end), (0, SessionEnd::Input));
    assert!(output.contains("key keys=200 "));
}

#[test]
fn replay_reports_end_cancellation_failure_and_refused_input() {
    let long = format!("\x1b]{}\x07typed\r", "a".repeat(5_000));
    for (step, expected, end) in [
        (None, 0, SessionEnd::Input),
        (Some(ScriptStep::Cancel), 4, SessionEnd::Cancelled),
        (
            Some(ScriptStep::Fail(ErrorKind::BrokenPipe)),
            3,
            SessionEnd::Io(ErrorKind::BrokenPipe),
        ),
        (
            Some(ScriptStep::Bytes(vec![0xff])),
            3,
            SessionEnd::Refused(Error::Invalid),
        ),
        (Some(bytes(&long)), 3, SessionEnd::Refused(Error::Capacity)),
    ] {
        let steps = [Some(bytes("k")), step].into_iter().flatten().collect();
        let (result, output) = replay(steps);
        assert_eq!((status(&result), result.end), (expected, end), "{output}");
        // Nothing but the first key was ever typed.
        assert!(output.contains("key keys=1 line=k "), "{output}");
        assert!(!output.contains("keys=2"), "{output}");
    }
}

/// A program that reads `path` once, by `operation`.
fn reader(operation: &str, path: &str) -> String {
    format!(
        "module t;\n\npermit {{ fs.read }}\n\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let path = \"{path}\";\n    let view = string_as_str(path);\n    {operation}\n}}\n"
    )
}

#[test]
fn the_source_answers_one_path_and_a_status_query_takes_no_event() {
    let run = |source: &str| {
        run_script(
            &resolved(source),
            grant(1),
            vec![bytes("a")],
            &AgentCancellation::new(),
        )
        .unwrap()
    };
    let read = "let text = file_read_text(view);\n    string_len(text)";
    assert_eq!(status(&run(&reader(read, "terminal/event"))), 5);
    let denied = run(&reader(read, "Cargo.toml"));
    assert!(matches!(
        denied.command.evaluation.outcome,
        ResolvedEvaluationOutcome::LanguageFailure(ref status) if status.code() == 6
    ));
    let queried = run(&reader("file_status(view)", "terminal/event"));
    assert_eq!((status(&queried), queried.end), (6, SessionEnd::Program));
}

#[test]
fn grants_are_bounded() {
    assert!(SessionGrant::new(Duration::ZERO).is_none());
    assert!(SessionGrant::new(Duration::from_secs(61)).is_none());
    let denied = run_script(
        &resolved(PROGRAM),
        None,
        Vec::new(),
        &AgentCancellation::new(),
    );
    assert!(matches!(denied, Err(SessionError::Denied)));
}

#[cfg(unix)]
mod physical {
    use super::*;
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use rustix::termios::{tcgetattr, tcgetwinsize, tcsetwinsize, SpecialCodeIndex, Termios};
    use semaprax::hosted_interpreter::terminal_events::session::run_terminal;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsFd, BorrowedFd};
    use std::time::Instant;

    fn pty() -> (File, File) {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let path = ptsname(&master, Vec::new()).unwrap();
        let slave = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path.to_str().unwrap())
            .unwrap();
        fcntl_setfl(&slave, fcntl_getfl(&slave).unwrap() | OFlags::NONBLOCK).unwrap();
        resize(&slave, 24, 80);
        (File::from(master), slave)
    }

    fn resize(terminal: &File, rows: u16, columns: u16) {
        let mut size = tcgetwinsize(terminal).unwrap();
        size.ws_row = rows;
        size.ws_col = columns;
        tcsetwinsize(terminal, size).unwrap();
    }

    /// The person at the other end: sees output and sends input.
    struct Peer {
        master: File,
        seen: String,
        bytes: Vec<u8>,
    }

    impl Peer {
        /// Wait until the output after the previous match contains `text`.
        fn expect(&mut self, text: &str) {
            let start = Instant::now();
            loop {
                let found = self
                    .bytes
                    .windows(text.len())
                    .position(|window| window == text.as_bytes());
                if let Some(at) = found {
                    let taken: Vec<u8> = self.bytes.drain(..at + text.len()).collect();
                    self.seen.push_str(std::str::from_utf8(&taken).unwrap());
                    return;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "no {text:?} after {:?}: {:?}",
                    self.seen,
                    String::from_utf8_lossy(&self.bytes)
                );
                let mut polled = [PollFd::new(&self.master, PollFlags::IN)];
                let wait = Timespec {
                    tv_sec: 0,
                    tv_nsec: 50_000_000,
                };
                if poll(&mut polled, Some(&wait)).unwrap() != 0 {
                    let mut chunk = [0u8; 1024];
                    let count = self.master.read(&mut chunk).unwrap();
                    self.bytes.extend_from_slice(&chunk[..count]);
                }
            }
        }

        fn send(&mut self, bytes: &[u8]) {
            self.master.write_all(bytes).unwrap();
        }
    }

    /// Modes and control characters. Darwin sets PENDIN until canonical
    /// processing has resumed, so one line is read first; it must arrive
    /// alone, which also shows that no session input was left behind.
    fn assert_restored(peer: &mut Peer, slave: &File, before: &Termios) {
        assert!(fcntl_getfl(slave).unwrap().contains(OFlags::NONBLOCK));
        peer.send(b"ok\n");
        let mut fds = [PollFd::new(slave, PollFlags::IN)];
        assert_eq!(
            poll(
                &mut fds,
                Some(&Timespec {
                    tv_sec: 1,
                    tv_nsec: 0
                })
            )
            .unwrap(),
            1
        );
        let mut line = [0; 64];
        let mut input = slave;
        let count = input.read(&mut line).unwrap();
        assert_eq!(&line[..count], b"ok\n");
        let after = tcgetattr(slave).unwrap();
        assert_eq!(before.input_modes, after.input_modes);
        assert_eq!(before.output_modes, after.output_modes);
        assert_eq!(before.control_modes, after.control_modes);
        assert_eq!(before.local_modes, after.local_modes);
        for index in [
            SpecialCodeIndex::VMIN,
            SpecialCodeIndex::VTIME,
            SpecialCodeIndex::VINTR,
            SpecialCodeIndex::VEOF,
        ] {
            assert_eq!(before.special_codes[index], after.special_codes[index]);
        }
    }

    /// Run the program on a new terminal while `person` uses the other end.
    fn session(
        wait: u64,
        person: impl FnOnce(&mut Peer, &File, &AgentCancellation) + Send,
    ) -> (SessionResult, String) {
        let program = resolved(PROGRAM);
        let (master, mut slave) = pty();
        let before = tcgetattr(&slave).unwrap();
        let window = slave.try_clone().unwrap();
        let cancellation = AgentCancellation::new();
        let mut peer = Peer {
            master,
            seen: String::new(),
            bytes: Vec::new(),
        };
        let result = std::thread::scope(|scope| {
            let (peer, window, cancel) = (&mut peer, &window, cancellation.clone());
            let person = scope.spawn(move || {
                // A failed expectation must not leave the session waiting.
                struct Stop(AgentCancellation);
                impl Drop for Stop {
                    fn drop(&mut self) {
                        if std::thread::panicking() {
                            self.0.cancel();
                        }
                    }
                }
                let _stop = Stop(cancel.clone());
                person(peer, window, &cancel);
            });
            let result = run_terminal(&program, grant(wait), &mut slave, &cancellation);
            person.join().unwrap();
            result.unwrap()
        });
        assert_eq!(result.restored, Ok(()));
        assert_restored(&mut peer, &slave, &before);
        (result, peer.seen)
    }

    #[test]
    fn a_pty_session_redraws_before_the_next_key() {
        let (result, seen) = session(30_000, |peer, window, _| {
            peer.expect("ready\r\n");
            peer.expect("resize keys=0 line= size=24x80\r\n");
            peer.send(b"a");
            // The second key is sent only after this frame has arrived.
            peer.expect("key keys=1 line=a size=24x80\r\n");
            peer.send(b"\xc3");
            peer.send(b"\xa9");
            peer.expect("key keys=2 line=aé size=24x80\r\n");
            resize(window, 30, 100);
            peer.expect("resize keys=2 line=aé size=30x100\r\n");
            peer.send(b"\r");
            peer.expect("done keys=2 line=aé size=30x100\r\n");
        });
        assert_eq!((status(&result), result.end), (0, SessionEnd::Program));
        // The same events from a script give the same bytes.
        let (_, scripted) = replay(vec![
            ScriptStep::Resize {
                rows: 24,
                columns: 80,
            },
            bytes("aé"),
            ScriptStep::Resize {
                rows: 30,
                columns: 100,
            },
            bytes("\r"),
        ]);
        assert_eq!(seen, scripted);
    }

    #[test]
    fn escape_survives_short_waits() {
        let (result, _) = session(10, |peer, _, _| {
            peer.expect("resize keys=0 line= size=24x80\r\n");
            peer.send(b"\x1b");
            peer.expect("other keys=0 line= size=24x80\r\n");
            peer.send(b"\r");
        });
        assert_eq!(status(&result), 0);
    }

    #[test]
    fn refuses_blocking_handles_without_changing_them() {
        let (_master, mut slave) = pty();
        let flags = fcntl_getfl(&slave).unwrap() & !OFlags::NONBLOCK;
        fcntl_setfl(&slave, flags).unwrap();
        let before = tcgetattr(&slave).unwrap();
        let result = run_terminal(
            &resolved(PROGRAM),
            grant(10),
            &mut slave,
            &AgentCancellation::new(),
        );
        assert!(matches!(
            result,
            Err(SessionError::Terminal(ErrorKind::InvalidInput))
        ));
        assert_eq!(fcntl_getfl(&slave).unwrap(), flags);
        assert_eq!(before.local_modes, tcgetattr(&slave).unwrap().local_modes);
    }

    #[test]
    fn a_full_terminal_times_out_and_restores_modes() {
        let (mut master, mut slave) = pty();
        let before = tcgetattr(&slave).unwrap();
        let program = resolved(PROGRAM);
        let mut blocked = false;
        for _ in 0..1024 {
            match slave.write(&[b'x'; 4096]) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    blocked = true;
                    break;
                }
                Ok(n) if n > 0 => {}
                other => panic!("unexpected write {other:?}"),
            }
        }
        assert!(blocked);
        let result =
            run_terminal(&program, grant(5), &mut slave, &AgentCancellation::new()).unwrap();
        assert_eq!(result.end, SessionEnd::Io(ErrorKind::TimedOut));
        assert_eq!(result.restored, Ok(()));
        // Drain the simulated slow reader before checking that the restored
        // line discipline can echo and deliver an entire canonical line.
        fcntl_setfl(&master, fcntl_getfl(&master).unwrap() | OFlags::NONBLOCK).unwrap();
        loop {
            match master.read(&mut [0u8; 4096]) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) => panic!("draining pseudo-terminal: {error}"),
            }
        }
        let mut peer = Peer {
            master,
            seen: String::new(),
            bytes: Vec::new(),
        };
        assert_restored(&mut peer, &slave, &before);
    }

    #[test]
    fn a_pty_session_times_out_and_is_cancelled() {
        let (result, _) = session(100, |peer, _, cancellation| {
            peer.expect("idle keys=0 line= size=24x80\r\n");
            peer.send(b"a");
            peer.expect("key keys=1 line=a size=24x80\r\n");
            peer.expect("idle keys=1 line=a size=24x80\r\n");
            cancellation.cancel();
        });
        assert_eq!(result.end, SessionEnd::Cancelled);
    }

    #[test]
    fn a_reply_over_the_bound_is_never_typed_input() {
        let (result, seen) = session(30_000, |peer, _, _| {
            peer.expect("resize keys=0 line= size=24x80\r\n");
            peer.send(b"a");
            peer.expect("key keys=1 line=a size=24x80\r\n");
            // Chunks stay below the input queue of a Darwin terminal.
            peer.send(b"\x1b]");
            for _ in 0..10 {
                peer.send(&[b'b'; 500]);
                std::thread::sleep(Duration::from_millis(5));
            }
            peer.send(b"\x07typed\r");
            peer.expect("input refused keys=1 line=a size=24x80\r\n");
        });
        assert_eq!(
            (status(&result), result.end),
            (3, SessionEnd::Refused(Error::Capacity))
        );
        assert!(!seen.contains('b') && !seen.contains("keys=2"), "{seen}");
    }

    /// A handle that fails the test when anything uses it.
    struct Untouched;

    impl AsFd for Untouched {
        fn as_fd(&self) -> BorrowedFd<'_> {
            panic!("a refused session used the terminal");
        }
    }

    #[test]
    fn a_refused_session_performs_no_physical_io() {
        let program = resolved(PROGRAM);
        let open = AgentCancellation::new();
        assert!(matches!(
            run_terminal(&program, None, &mut Untouched, &open),
            Err(SessionError::Denied)
        ));
        let wider = PROGRAM.replace("permit { fs.read,", "permit { fs.read, process.args.read,");
        assert_ne!(wider, PROGRAM);
        assert!(matches!(
            run_terminal(&resolved(&wider), grant(1), &mut Untouched, &open),
            Err(SessionError::Authority)
        ));
        let cancelled = AgentCancellation::new();
        cancelled.cancel();
        assert!(matches!(
            run_terminal(&program, grant(1), &mut Untouched, &cancelled),
            Err(SessionError::Cancelled)
        ));
        let mut plain = File::open(env!("CARGO_MANIFEST_DIR")).unwrap();
        assert!(matches!(
            run_terminal(&program, grant(1), &mut plain, &open),
            Err(SessionError::Terminal(_))
        ));
    }
}
