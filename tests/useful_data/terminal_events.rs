//! Explicit terminal input, bounded decoding, and terminal restoration.
use semaprax::hosted_interpreter::terminal_events::{Decoder, Error, Event, Key};

#[test]
fn split_unicode_paste_replies_resize_and_end() {
    let mut input = Decoder::new();
    for chunk in [
        &b"\xc3"[..],
        &b"\xa9\x1b["[..],
        &b"A\x1b[200~hello "[..],
        &b"\xf0\x9f"[..],
        &b"\x99\x82\x1b[201~\x1b[12;"[..],
        &b"34R"[..],
    ] {
        input.feed(chunk).unwrap();
    }
    input.feed(b"\x03").unwrap();
    input.resize(24, 80).unwrap();
    input.finish().unwrap();
    for expected in [
        Event::Key(Key::Character('é')),
        Event::Key(Key::Up),
        Event::Paste("hello 🙂".into()),
        Event::Reply("\x1b[12;34R".into()),
        Event::Key(Key::Control('c')),
        Event::Resize {
            rows: 24,
            columns: 80,
        },
        Event::End,
    ] {
        assert_eq!(input.next_event().unwrap(), Some(expected));
    }
    assert_eq!(input.next_event().unwrap(), None);
    assert_eq!(input.feed(b"x"), Err(Error::Closed));
}

#[test]
fn invalid_truncated_and_oversized_input_fails_closed() {
    for bytes in [&b"\xff"[..], &b"\x1b[201~"[..], &b"\xc0\x80"[..]] {
        let mut input = Decoder::new();
        assert_eq!(input.feed(bytes), Err(Error::Invalid));
        assert_eq!(input.next_event(), Err(Error::Invalid));
    }
    let mut input = Decoder::new();
    input.feed(b"\xe2\x82").unwrap();
    assert_eq!(input.finish(), Err(Error::Invalid));
    let mut input = Decoder::new();
    input.feed(b"\x1b[").unwrap();
    assert_eq!(input.feed(&vec![b'1'; 4097]), Err(Error::Capacity));
    let mut input = Decoder::new();
    input.feed(b"\x1b").unwrap();
    input.flush_escape().unwrap();
    assert_eq!(input.next_event().unwrap(), Some(Event::Key(Key::Escape)));
}

#[test]
fn control_string_replies_survive_every_split_and_preserve_next_key() {
    for reply in [
        "\x1b]0;é🙂\x07",
        "\x1b]8;;url\x1b\\",
        "\x1bP1;é\x1b\\",
        "\x1b_payload🙂\x1b\\",
    ] {
        let bytes = reply.as_bytes();
        for split in 0..=bytes.len() {
            let mut input = Decoder::new();
            input.feed(&bytes[..split]).unwrap();
            input.feed(&bytes[split..]).unwrap();
            input.feed(b"x").unwrap();
            input.finish().unwrap();
            assert_eq!(
                input.next_event().unwrap(),
                Some(Event::Reply(reply.into()))
            );
            assert_eq!(
                input.next_event().unwrap(),
                Some(Event::Key(Key::Character('x')))
            );
            assert_eq!(input.next_event().unwrap(), Some(Event::End));
        }
    }
    let mut input = Decoder::new();
    input.feed(b"\x1b]a\x07\x1bPb\x1b\\\x1b_c\x1b\\z").unwrap();
    for expected in [
        Event::Reply("\x1b]a\x07".into()),
        Event::Reply("\x1bPb\x1b\\".into()),
        Event::Reply("\x1b_c\x1b\\".into()),
        Event::Key(Key::Character('z')),
    ] {
        assert_eq!(input.next_event().unwrap(), Some(expected));
    }
    let mut input = Decoder::new();
    input
        .feed(b"\x1b[200~\x1b]x\x07\x1bPy\x1b\\\x1b[201~")
        .unwrap();
    assert_eq!(
        input.next_event().unwrap(),
        Some(Event::Paste("\x1b]x\x07\x1bPy\x1b\\".into()))
    );
}

#[test]
fn control_string_limits_and_malformed_input_fail_closed() {
    for (prefix, terminator) in [("\x1b]", "\x07"), ("\x1bP", "\x1b\\"), ("\x1b_", "\x1b\\")] {
        let body = "a".repeat(4096 - prefix.len() - terminator.len());
        let exact = format!("{prefix}{body}{terminator}");
        let mut input = Decoder::new();
        for byte in exact.as_bytes() {
            input.feed(&[*byte]).unwrap();
        }
        assert_eq!(input.next_event().unwrap(), Some(Event::Reply(exact)));
        let mut input = Decoder::new();
        let over = format!("{prefix}{body}a{terminator}");
        assert_eq!(input.feed(over.as_bytes()), Err(Error::Capacity));
        assert_eq!(input.next_event(), Err(Error::Capacity));
    }
    for bytes in [
        &b"\x1b]x\x1bX"[..],
        &b"\x1bPx\x07"[..],
        &b"\x1b_x\n"[..],
        &b"\x1b]\xff\x07"[..],
    ] {
        let mut input = Decoder::new();
        input.feed(b"x").unwrap();
        assert_eq!(input.feed(bytes), Err(Error::Invalid));
        assert_eq!(input.next_event(), Err(Error::Invalid));
    }
    for bytes in [&b"\x1b]x"[..], &b"\x1bP\xc3"[..], &b"\x1b_x\x1b"[..]] {
        let mut input = Decoder::new();
        input.feed(bytes).unwrap();
        assert_eq!(input.finish(), Err(Error::Invalid));
    }
}

const PROGRAM: &str = include_str!("../../examples/terminal_events.spx");

fn resolved(source: &str) -> semaprax::hir::ResolvedProgram {
    let program =
        semaprax::check(source, "terminal_events.spx").unwrap_or_else(|error| panic!("{error:?}"));
    semaprax::hir::resolve(&program).unwrap_or_else(|error| panic!("{error:?}"))
}

/// The line that `terminal.describe` prints, computed independently.
fn described(label: &str, text: &str) -> String {
    let digest = text.bytes().fold(7u64, |value, byte| {
        (value * 257 + u64::from(byte) + 1) % 1_000_003
    });
    format!("{label} bytes={} digest={digest}\n", text.len())
}

fn run(program: &semaprax::hir::ResolvedProgram, input: Decoder) -> (i64, String) {
    use semaprax::hosted_interpreter::{terminal_events::run_program, CommandSteps};
    use semaprax::interpreter::ResolvedEvaluationOutcome;
    let settled = run_program(program, input, CommandSteps::ForInput).unwrap();
    assert!(settled.stderr.is_empty());
    let ResolvedEvaluationOutcome::ReturnedI64(status) = settled.evaluation.outcome else {
        panic!("{:?}", settled.evaluation.outcome);
    };
    (status, String::from_utf8(settled.stdout).unwrap())
}

#[test]
fn checked_program_consumes_every_event_kind() {
    let program = resolved(PROGRAM);
    let mut input = Decoder::new();
    // The paste holds the framing characters of the transcript itself.
    for chunk in [
        &b"\xc3"[..],
        &b"\xa9:\x03\x1b[A\x1b[B\x1b[C\x1b"[..],
        &b"[D\r\x7f\x1b[200~e0:\nu0:\xf0\x9f"[..],
        &b"\x99\x82\x1b[201~\x1b[200~\x1b[201~\x1b[12;34R\x1bPabc\x1b\\\x1b_\xc3\xa9\x1b\\\x1b"[..],
    ] {
        input.feed(chunk).unwrap();
    }
    input.flush_escape().unwrap();
    input.resize(24, 80).unwrap();
    input.resize(65_535, 1).unwrap();
    input.finish().unwrap();
    let expected = [
        described("character", "é"),
        described("character", ":"),
        described("control", "c"),
        "up\ndown\nright\nleft\nenter\nbackspace\n".to_owned(),
        described("paste", "e0:\nu0:🙂"),
        described("paste", ""),
        described("reply", "\x1b[12;34R"),
        described("reply", "\x1bPabc\x1b\\"),
        described("reply", "\x1b_é\x1b\\"),
        "escape\nresize rows=24 columns=80\nresize rows=65535 columns=1\nend\n".to_owned(),
    ]
    .concat();
    assert_eq!(run(&program, input), (0, expected));
}

#[test]
fn control_string_transcript_preserves_framing_through_checked_program() {
    let reply = "\x1b]title🙂\x07";
    let mut input = Decoder::new();
    input.feed(reply.as_bytes()).unwrap();
    input.finish().unwrap();
    let mut transcript = Decoder::new();
    transcript.feed(reply.as_bytes()).unwrap();
    transcript.finish().unwrap();
    assert_eq!(
        transcript.into_transcript().unwrap(),
        format!(
            "semaprax.terminal-events.v1\nq{}:{reply}\ne0:\n",
            reply.len()
        )
        .into_bytes()
    );
    let (status, output) = run(&resolved(PROGRAM), input);
    assert_eq!(status, 0);
    assert_eq!(output, described("reply", reply) + "end\n");
}

#[test]
fn checked_program_accepts_the_host_event_and_paste_limits() {
    let program = resolved(PROGRAM);
    let mut input = Decoder::new();
    let paste = "p".repeat(4_096);
    input
        .feed(format!("\x1b[200~{paste}\x1b[201~").as_bytes())
        .unwrap();
    input.feed(&[b'x'; 4_094]).unwrap();
    input.finish().unwrap();
    let expected =
        described("paste", &paste) + &described("character", "x").repeat(4_094) + "end\n";
    let (status, output) = run(&program, input);
    assert_eq!(status, 0);
    assert!(output == expected, "{} bytes of output", output.len());
}

#[test]
fn transcript_requires_whole_input_and_only_the_stdin_grant() {
    use semaprax::hosted_interpreter::terminal_events::{run_program, RunError, TRANSCRIPT_HEADER};
    use semaprax::hosted_interpreter::CommandSteps;
    assert_eq!(Decoder::new().into_transcript(), Err(Error::Incomplete));
    let mut input = Decoder::new();
    input.feed(b"ab").unwrap();
    input.finish().unwrap();
    input.next_event().unwrap();
    assert_eq!(input.into_transcript(), Err(Error::Incomplete));
    let mut input = Decoder::new();
    assert_eq!(input.feed(b"\xff"), Err(Error::Invalid));
    assert_eq!(input.into_transcript(), Err(Error::Invalid));
    let mut input = Decoder::new();
    input.feed(b"a").unwrap();
    input.finish().unwrap();
    assert_eq!(
        input.into_transcript().unwrap(),
        format!("{TRANSCRIPT_HEADER}c1:a\ne0:\n").into_bytes()
    );

    let program = resolved(PROGRAM);
    assert!(matches!(
        run_program(&program, Decoder::new(), CommandSteps::ForInput),
        Err(RunError::Input(Error::Incomplete))
    ));
    for source in [
        PROGRAM.replace("permit { process.stdin.read", "permit { process.args.read, process.stdin.read"),
        PROGRAM.replace("permit { process.stdin.read", "permit { fs.read, process.stdin.read"),
        "module t;\n\npermit { process.stdout.write }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n".to_owned(),
    ] {
        assert_ne!(source, PROGRAM);
        let mut input = Decoder::new();
        input.finish().unwrap();
        assert!(matches!(
            run_program(&resolved(&source), input, CommandSteps::ForInput),
            Err(RunError::Authority)
        ));
    }
}

#[test]
fn checked_program_refuses_forged_transcripts_without_output() {
    use semaprax::hosted_interpreter::{execute_source_command_with_stdin, CommandSteps};
    use semaprax::interpreter::ResolvedEvaluationOutcome;
    let program = resolved(PROGRAM);
    let execute = |bytes: &[u8]| {
        execute_source_command_with_stdin(
            &program,
            program.entrypoint.as_str(),
            &[],
            bytes,
            None,
            None,
            CommandSteps::ForInput,
        )
        .unwrap()
    };
    let oversized = format!("p4097:{}\ne0:\n", "a".repeat(4_097));
    for records in [
        "",
        "u0:\n",
        "u0:",
        "e0:",
        "u0:\ne0:\nu0:\n",
        "e0:\ne0:\n",
        "u1:a\ne0:\n",
        "?0:\ne0:\n",
        "c2:ab\ne0:\n",
        "c0:\ne0:\n",
        "c01:a\ne0:\n",
        "c-1:a\ne0:\n",
        "c:a\ne0:\n",
        "c1:abe0:\n",
        "c9:a\ne0:\n",
        "c99999:a\ne0:\n",
        "t1:A\ne0:\n",
        "q3:abc\ne0:\n",
        "q3:\x1b]x\ne0:\n",
        "q3:\x1bP\x07\ne0:\n",
        "q5:\x1b_\x07\x1b\\\ne0:\n",
        "q3:\x1b[1\ne0:\n",
        "q4:\x1b[AR\ne0:\n",
        "z3:0x1\ne0:\n",
        "z7:65536x1\ne0:\n",
        "z5:1x2x3\ne0:\n",
        "z2:24\ne0:\n",
        oversized.as_str(),
    ] {
        let settled = execute(format!("semaprax.terminal-events.v1\n{records}").as_bytes());
        assert!(
            matches!(
                settled.evaluation.outcome,
                ResolvedEvaluationOutcome::ReturnedI64(2)
            ),
            "{records:?}: {:?}",
            settled.evaluation.outcome
        );
        assert!(
            settled.stdout.is_empty() && settled.stderr.is_empty(),
            "{records:?}"
        );
    }
    let settled = execute(b"semaprax.terminal-events.v2\ne0:\n");
    assert!(matches!(
        settled.evaluation.outcome,
        ResolvedEvaluationOutcome::ReturnedI64(2)
    ));
    for bytes in [
        &b"semaprax.terminal-events.v1\nc1:\xff\ne0:\n"[..],
        "semaprax.terminal-events.v1\nc1:é\ne0:\n".as_bytes(),
    ] {
        let settled = execute(bytes);
        assert!(!matches!(
            settled.evaluation.outcome,
            ResolvedEvaluationOutcome::ReturnedI64(0)
        ));
        assert!(settled.stdout.is_empty() && settled.stderr.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn pty_input_reaches_the_checked_program_after_restoration() {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use rustix::termios::{tcgetattr, tcgetwinsize, tcsetwinsize};
    use semaprax::hosted_interpreter::terminal_events::RawMode;
    use std::io::{Read, Write};
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let path = ptsname(&master, Vec::new()).unwrap();
    let mut slave = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.to_str().unwrap())
        .unwrap();
    let mut size = tcgetwinsize(&slave).unwrap();
    size.ws_row = 24;
    size.ws_col = 80;
    tcsetwinsize(&slave, size).unwrap();
    let before = tcgetattr(&slave).unwrap();
    let mut master = std::fs::File::from(master);
    let mut input = Decoder::new();
    {
        let guard = RawMode::acquire(&mut slave).unwrap();
        let sent = "é\x1b[A\x03".as_bytes();
        master.write_all(sent).unwrap();
        let mut received = vec![0; sent.len()];
        let mut terminal = guard.input();
        terminal.read_exact(&mut received).unwrap();
        input.feed(&received).unwrap();
        let (rows, columns) = guard.size().unwrap();
        input.resize(rows, columns).unwrap();
        guard.close().unwrap();
    }
    check_canonical_line(&master, &slave);
    assert_eq!(before.local_modes, tcgetattr(&slave).unwrap().local_modes);
    input.finish().unwrap();
    let expected = described("character", "é")
        + "up\n"
        + &described("control", "c")
        + "resize rows=24 columns=80\nend\n";
    assert_eq!(run(&resolved(PROGRAM), input), (0, expected));
}

#[cfg(unix)]
#[test]
fn explicit_pty_restores_on_close_and_drop_and_refuses_nonterminal() {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use rustix::termios::tcgetattr;
    use semaprax::hosted_interpreter::terminal_events::RawMode;
    use std::fs::OpenOptions;
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let path = ptsname(&master, Vec::new()).unwrap();
    let mut slave = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.to_str().unwrap())
        .unwrap();
    let before = tcgetattr(&slave).unwrap();
    {
        let guard = RawMode::acquire(&mut slave).unwrap();
        let during = tcgetattr(guard.input()).unwrap();
        assert_ne!(before.local_modes, during.local_modes);
        guard.close().unwrap();
    }
    check_canonical_line(&master, &slave);
    assert_eq!(before.local_modes, tcgetattr(&slave).unwrap().local_modes);
    {
        let _cancelled = RawMode::acquire(&mut slave).unwrap();
    }
    check_canonical_line(&master, &slave);
    assert_eq!(before.local_modes, tcgetattr(&slave).unwrap().local_modes);
    let cancelled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = RawMode::acquire(&mut slave).unwrap();
        panic!("cancel");
    }));
    assert!(cancelled.is_err());
    check_canonical_line(&master, &slave);
    assert_eq!(before.local_modes, tcgetattr(&slave).unwrap().local_modes);
    let mut plain = std::fs::File::open(env!("CARGO_MANIFEST_DIR")).unwrap();
    assert!(RawMode::acquire(&mut plain).is_err());
}

/// Darwin sets PENDIN when canonical processing resumes. Read one line so
/// the kernel processes pending input before checking the exact mode bits.
#[cfg(unix)]
fn check_canonical_line(master: &impl std::os::fd::AsFd, slave: &std::fs::File) {
    use std::io::Read;
    assert_eq!(rustix::io::write(master, b"ok\n").unwrap(), 3);
    let mut line = [0; 3];
    let mut input = slave;
    input.read_exact(&mut line).unwrap();
    assert_eq!(&line, b"ok\n");
}
