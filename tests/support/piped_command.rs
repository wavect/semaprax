use std::io::{self, Write};
use std::process::{Command, Output, Stdio};
use std::thread;

pub(super) fn run(command: &mut Command, input: &[u8]) -> (Output, io::Result<()>) {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if input.is_empty() {
        drop(stdin);
        return (child.wait_with_output().unwrap(), Ok(()));
    }

    // Drain both output pipes while the child consumes input. Moving stdin
    // into the writer closes it as soon as the write finishes.
    thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input));
        let output = child.wait_with_output();
        let written = writer.join().unwrap();
        (output.unwrap(), written)
    })
}
