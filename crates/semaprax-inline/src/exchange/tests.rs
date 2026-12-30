use super::{exchange, Report};
use crate::diagnostic;
use std::io::{self, Read, Write};
use std::process::{self, Child, Command, Stdio};
use std::time::Duration;

const MODE: &str = "SEMAPRAX_INLINE_TEST_PIPE_CHILD";
const SIZE: usize = 2 * 1024 * 1024;
const DIAGNOSTIC: &[u8] =
    b"{\"code\":\"SPX-T202\",\"schema\":\"semaprax.native-rust-sdk-diagnostic.v1\",\"span\":null}\n";

fn child(mode: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "exchange::tests::pipe_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(MODE, mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

// Run the fixture in this test executable so it needs no shell or installed SDK.
// Exit directly to avoid appending a libtest summary to the wire bytes.
#[test]
fn pipe_child() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(15));
        process::exit(124);
    });
    io::stdout().flush().unwrap();
    match mode.as_str() {
        "banner" => process::exit(0),
        "refuse" => {
            io::stderr().write_all(DIAGNOSTIC).unwrap();
            process::exit(1);
        }
        "duplex" => {
            // Neither output pipe fits its payload. The child does not read
            // any input until the parent has drained both outputs.
            io::stdout().write_all(&vec![0xa5; SIZE]).unwrap();
            io::stdout().flush().unwrap();
            io::stderr().write_all(DIAGNOSTIC).unwrap();
            io::stderr().write_all(&vec![b'x'; SIZE]).unwrap();
            let mut input = Vec::new();
            io::stdin().read_to_end(&mut input).unwrap();
            if input.len() != SIZE || input.iter().any(|&byte| byte != b'i') {
                process::exit(2);
            }
            io::stdout().write_all(b"\0complete\n").unwrap();
            io::stdout().flush().unwrap();
            process::exit(0);
        }
        _ => panic!("unknown pipe fixture mode"),
    }
}

#[test]
fn exchange_drains_both_outputs_under_backpressure_and_keeps_an_overflow_byte() {
    // Capture only the harness prefix, which can vary across toolchains.
    let banner = child("banner").wait_with_output().unwrap();
    assert!(banner.status.success() && banner.stderr.is_empty());
    for (report, capture) in [(Report::Capture, true), (Report::Discard, false)] {
        let (sent, output) = exchange(child("duplex"), &vec![b'i'; SIZE], report).unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert!(sent);
        if capture {
            let mut expected = banner.stdout.clone();
            expected.resize(expected.len() + SIZE, 0xa5);
            expected.extend_from_slice(b"\0complete\n");
            assert_eq!(output.stdout.len(), expected.len());
            assert!(output.stdout == expected);
        } else {
            assert!(output.stdout.is_empty());
            assert_eq!(output.stdout.capacity(), 0);
        }

        let mut prefix = DIAGNOSTIC.to_vec();
        prefix.resize(257, b'x');
        assert_eq!(output.stderr.len(), 257);
        assert_eq!(output.stderr, prefix);
        assert!(diagnostic::parse(DIAGNOSTIC, None, "", None).is_some());
        assert!(diagnostic::parse(&output.stderr, None, "", None).is_none());
    }
}

#[test]
fn exchange_preserves_diagnostic_when_child_exits_before_reading_input() {
    for (report, capture) in [(Report::Capture, true), (Report::Discard, false)] {
        let (sent, output) = exchange(child("refuse"), &vec![b'i'; SIZE], report).unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(!sent);
        if !capture {
            assert!(output.stdout.is_empty());
            assert_eq!(output.stdout.capacity(), 0);
        }
        assert_eq!(output.stderr, DIAGNOSTIC);
        let error = diagnostic::parse(&output.stderr, None, "", None).unwrap();
        assert_eq!(error.code, "SPX-T202");
    }
}
