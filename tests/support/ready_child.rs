use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// A child that signals readiness after it acquires its fixture resources.
/// The parent keeps its stdin open until the test releases or kills it.
pub(super) struct ReadyChild(Child);

impl ReadyChild {
    pub(super) fn spawn(
        command: &mut Command,
        ready: &Path,
        timeout: Duration,
    ) -> io::Result<Self> {
        let mut child = Self(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()?,
        );
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.0.try_wait()? {
                return Err(io::Error::other(format!(
                    "child exited before becoming ready at {}: {status}",
                    ready.display()
                )));
            }
            if ready.is_file() {
                return Ok(child);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("child did not become ready at {}", ready.display()),
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub(super) fn finish(mut self, timeout: Duration) -> io::Result<ExitStatus> {
        drop(self.0.stdin.take());
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self.0.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "child did not exit after stdin EOF",
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub(super) fn terminate(mut self) -> io::Result<ExitStatus> {
        self.0.kill()?;
        self.0.wait()
    }
}

impl Drop for ReadyChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(super) fn signal_ready_and_wait(ready: &Path, marker: &[u8]) {
    std::fs::write(ready, marker).unwrap();
    assert_eq!(io::stdin().read(&mut [0]).unwrap(), 0);
}
