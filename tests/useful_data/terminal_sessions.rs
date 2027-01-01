//! Bounded pseudo-terminal sessions against local `/bin/sh` fixtures.
use semaprax::process_provider::terminal::{
    run, TerminalFailure, TerminalGrant, TerminalRequest, TerminalSize, TerminalStep,
};
use semaprax::process_provider::{ProcessFailure, ProcessRequest};
use std::path::PathBuf;

const TOOL: u64 = 7;
const SIZE: TerminalSize = TerminalSize {
    rows: 24,
    columns: 80,
};

fn process(script: &str, timeout_ms: u64, output_max: usize) -> ProcessRequest {
    let arguments = ["-c", script];
    let mut argv = (arguments.len() as u32).to_le_bytes().to_vec();
    for argument in arguments {
        argv.extend_from_slice(&(argument.len() as u32).to_le_bytes());
        argv.extend_from_slice(argument.as_bytes());
    }
    ProcessRequest::from_wire(TOOL, &argv, argv.len(), &[], 0, timeout_ms, output_max, 0).unwrap()
}

fn request(script: &str, timeout_ms: u64, steps: Vec<TerminalStep>) -> TerminalRequest {
    TerminalRequest::new(process(script, timeout_ms, 4096), SIZE, steps).unwrap()
}

fn grant() -> Result<TerminalGrant, TerminalFailure> {
    TerminalGrant::new(
        TOOL,
        PathBuf::from("/bin/sh"),
        PathBuf::from("/"),
        vec![(b"ONLY".to_vec(), b"this".to_vec())],
        |arguments| arguments.len() == 2 && arguments[0] == b"-c",
    )
}

fn wait_for(text: &str) -> TerminalStep {
    TerminalStep::Await(text.as_bytes().to_vec())
}

#[test]
fn a_session_without_a_grant_is_refused_on_every_target() {
    assert_eq!(
        run(None, &request("exit 0", 1000, vec![]), None),
        Err(ProcessFailure::AuthorityDenied.into())
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn other_targets_refuse_the_grant() {
    assert_eq!(grant().err(), Some(TerminalFailure::Unsupported));
}

#[test]
fn malformed_sessions_are_refused_before_launch() {
    let build = |size, steps| TerminalRequest::new(process("exit 0", 1000, 64), size, steps).err();
    let invalid = Some(TerminalFailure::from(ProcessFailure::InvalidInput));
    let capacity = Some(TerminalFailure::from(ProcessFailure::CapacityExceeded));
    let flat = TerminalSize { rows: 0, ..SIZE };
    assert_eq!(build(flat, vec![]), invalid);
    assert_eq!(build(SIZE, vec![TerminalStep::Resize(flat)]), invalid);
    assert_eq!(build(SIZE, vec![wait_for("")]), invalid);
    assert_eq!(
        build(SIZE, vec![TerminalStep::Disconnect, wait_for("x")]),
        invalid
    );
    assert_eq!(build(SIZE, vec![wait_for("x"); 257]), capacity);
    assert_eq!(
        build(SIZE, vec![TerminalStep::Send(vec![b'x'; 65_536])]),
        capacity
    );
}

#[cfg(target_os = "macos")]
mod physical {
    use super::*;
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::process_provider::terminal::TerminalEnd;
    use semaprax::process_provider::ProcessTermination;
    use std::time::{Duration, Instant};

    // The shell runs a trap after the foreground `sleep` returns.
    const INTERACTIVE: &str = r#"
[ -t 0 ] && [ -t 1 ] && [ -t 2 ] || exit 3
saved=$(/bin/stty -g)
/bin/stty -echo
n=0
trap 'echo "size $(/bin/stty size)"; n=$((n+1))' WINCH
echo "start $(/bin/stty size) ONLY=$ONLY CARGO_MANIFEST_DIR=${CARGO_MANIFEST_DIR-unset}"
while [ "$n" -lt 2 ]; do /bin/sleep 0.01; done
read line
echo "got=$line"
/bin/stty "$saved"
exit 7
"#;

    /// Ignores every signal that a program can ignore, and has a descendant.
    const STUBBORN: &str =
        "trap '' HUP INT TERM; /bin/sleep 60 & echo ready; while :; do /bin/sleep 1; done";

    #[test]
    fn terminal_resizes_input_exit_and_restored_modes() {
        let resize = |rows, columns| TerminalStep::Resize(TerminalSize { rows, columns });
        let steps = vec![
            wait_for("start 24 80 ONLY=this CARGO_MANIFEST_DIR=unset\r\n"),
            resize(30, 100),
            wait_for("size 30 100\r\n"),
            resize(40, 120),
            wait_for("size 40 120\r\n"),
            TerminalStep::Send(b"hello\n".to_vec()),
            wait_for("got=hello\r\n"),
        ];
        let result = run(
            Some(&grant().unwrap()),
            &request(INTERACTIVE, 10_000, steps),
            None,
        )
        .unwrap();
        assert_eq!(
            result.end,
            TerminalEnd::Exited(ProcessTermination::Exited(7))
        );
        assert!(result.modes_restored);
        let output = String::from_utf8(result.output).unwrap();
        assert_eq!(output.matches("size ").count(), 2, "{output}");
    }

    #[test]
    fn unrestored_modes_and_an_early_exit_are_reported() {
        let grant = grant().unwrap();
        let left_raw = request("/bin/stty raw -echo; echo done", 10_000, vec![]);
        let result = run(Some(&grant), &left_raw, None).unwrap();
        assert!(!result.modes_restored);
        assert!(result.output.starts_with(b"done"));
        let early = request("echo one", 10_000, vec![wait_for("one"), wait_for("two")]);
        assert_eq!(
            run(Some(&grant), &early, None),
            Err(TerminalFailure::ExitedEarly { step: 1 })
        );
    }

    // `SettlementFailed` would replace each expected result below if any
    // member of the process group remained.
    #[test]
    fn timeout_cancellation_and_disconnect_stop_the_whole_group() {
        let grant = grant().unwrap();
        let start = Instant::now();
        assert_eq!(
            run(
                Some(&grant),
                &request(STUBBORN, 500, vec![wait_for("never")]),
                None
            ),
            Err(ProcessFailure::TimedOut.into())
        );

        let cancellation = AgentCancellation::new();
        let remote = cancellation.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            remote.cancel();
        });
        let idle = request(STUBBORN, 20_000, vec![]);
        let cancelled = Err(ProcessFailure::Cancelled.into());
        assert_eq!(run(Some(&grant), &idle, Some(&cancellation)), cancelled);
        canceller.join().unwrap();
        assert_eq!(run(Some(&grant), &idle, Some(&cancellation)), cancelled);

        let steps = vec![wait_for("ready"), TerminalStep::Disconnect];
        let result = run(Some(&grant), &request(STUBBORN, 20_000, steps), None).unwrap();
        assert_eq!(result.end, TerminalEnd::Disconnected);
        assert!(result.output.starts_with(b"ready"));
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn output_and_authority_limits_hold() {
        let grant = grant().unwrap();
        let flood = process("while :; do echo xxxxxxxx; done", 10_000, 1024);
        let flood = TerminalRequest::new(flood, SIZE, vec![]).unwrap();
        assert_eq!(
            run(Some(&grant), &flood, None),
            Err(ProcessFailure::CapacityExceeded.into())
        );

        let build = |tool, program: &str, accepts| {
            TerminalGrant::new(tool, program.into(), "/".into(), vec![], accepts)
        };
        let denied = Err(ProcessFailure::AuthorityDenied.into());
        let session = request("exit 0", 1000, vec![]);
        let other_tool = build(TOOL + 1, "/bin/sh", |_| true).unwrap();
        assert_eq!(run(Some(&other_tool), &session, None), denied);
        let other_arguments = build(TOOL, "/bin/sh", |_| false).unwrap();
        assert_eq!(run(Some(&other_arguments), &session, None), denied);
        assert_eq!(
            build(TOOL, "sh", |_| true).err(),
            Some(ProcessFailure::InvalidInput.into())
        );
    }
}
