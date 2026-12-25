//! Standard output and standard error of a single-file program on the
//! interpreter while it runs (`docs/PRINTLN-V1.md`, "When output appears").
//! The native program has the same rules (`src/codegen/native_output_stream.rs`).

use std::io::{self, IsTerminal, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The bytes a regular file is owed before they are written.
const BLOCK: usize = 65_536;
/// The longest time a regular file is owed bytes. An interrupted run ends
/// without another step, so a second thread writes what waits.
const WAIT: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A terminal gets each write.
    Writes,
    /// A pipe gets each write that ends or crosses a line.
    Lines,
    /// A regular file gets full blocks.
    Blocks,
}

#[derive(Default)]
struct Held {
    bytes: Vec<u8>,
    error: Option<io::Error>,
}

impl Held {
    fn flush(&mut self) -> bool {
        if !self.bytes.is_empty() && self.error.is_none() {
            let mut stdout = io::stdout().lock();
            let written = stdout.write_all(&self.bytes).and_then(|()| stdout.flush());
            self.error = written.err();
        }
        self.bytes.clear();
        self.error.is_none()
    }
}

/// The sink of one run.
pub(crate) struct ProgramOutput {
    mode: Mode,
    held: Arc<Mutex<Held>>,
}

fn lock(held: &Mutex<Held>) -> MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ProgramOutput {
    pub(crate) fn new() -> Self {
        let held = Arc::new(Mutex::new(Held::default()));
        let mode = if io::stdout().is_terminal() {
            Mode::Writes
        } else if stdout_is_file() {
            Mode::Blocks
        } else {
            Mode::Lines
        };
        if mode == Mode::Blocks {
            let held = Arc::downgrade(&held);
            // It ends with the run: the sink then holds no bytes any more.
            std::thread::spawn(move || loop {
                std::thread::sleep(WAIT);
                match held.upgrade() {
                    Some(held) => lock(&held).flush(),
                    None => return,
                };
            });
        }
        Self { mode, held }
    }

    /// Write what is still held. The first error of the run, if there was one.
    pub(crate) fn finish(&self) -> io::Result<()> {
        let mut held = lock(&self.held);
        held.flush();
        held.error.take().map_or(Ok(()), Err)
    }
}

impl semaprax::source_command::ProgramOutput for ProgramOutput {
    fn publish(&mut self, to_stderr: bool, bytes: &[u8]) -> bool {
        let mut held = lock(&self.held);
        if to_stderr {
            // What stdout holds goes first, so both keep the program's order.
            if held.flush() {
                held.error = io::stderr().write_all(bytes).err();
            }
            return held.error.is_none();
        }
        held.bytes.extend_from_slice(bytes);
        let now = match self.mode {
            Mode::Writes => true,
            Mode::Lines => bytes.contains(&b'\n'),
            Mode::Blocks => false,
        };
        if now || held.bytes.len() >= BLOCK {
            held.flush();
        }
        held.error.is_none()
    }
}

#[cfg(unix)]
fn stdout_is_file() -> bool {
    use std::os::fd::AsFd;

    let stdout = io::stdout().as_fd().try_clone_to_owned();
    stdout
        .and_then(|stdout| std::fs::File::from(stdout).metadata())
        .is_ok_and(|target| target.is_file())
}

/// The native program holds output only for a Unix file.
#[cfg(not(unix))]
fn stdout_is_file() -> bool {
    false
}
