//! Flat wall-clock partition of one single-file native CLI build.
//!
//! Each [`lap`] charges the time since the previous lap to one phase, so the
//! phases add up to the total. Without a live [`Capture`] on the current thread
//! every site is inert. Only a successful build writes a report.

use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use super::{capture, Observation, Stage};

/// Names an existing empty directory that receives the report.
pub const DIRECTORY_VARIABLE: &str = "SEMAPRAX_NATIVE_BUILD_PROFILE";
pub const SCHEMA: &str = "semaprax.native-build-phases.v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Phase {
    /// Source read and parse.
    Frontend,
    Verification,
    /// Create-new reservation of the destination.
    Reservation,
    /// Lowering to C, including the resolution it performs.
    CEmission,
    /// Private scratch creation, authentication and removal.
    Scratch,
    /// The one clang invocation: driver, compilation and linking.
    ToolProcess,
    Publication,
    /// Success message and owner teardown.
    Finish,
    /// Recording by this observer.
    Observer,
}

impl Phase {
    pub const ALL: [Self; 9] = [
        Self::Frontend,
        Self::Verification,
        Self::Reservation,
        Self::CEmission,
        Self::Scratch,
        Self::ToolProcess,
        Self::Publication,
        Self::Finish,
        Self::Observer,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Frontend => "frontend",
            Self::Verification => "verification",
            Self::Reservation => "reservation",
            Self::CEmission => "c_emission",
            Self::Scratch => "scratch",
            Self::ToolProcess => "tool_process",
            Self::Publication => "publication",
            Self::Finish => "finish",
            Self::Observer => "observer",
        }
    }
}

struct Tool {
    program: String,
    arguments: Vec<String>,
    c_source: String,
}

struct Session {
    start: Instant,
    last: Instant,
    phases: [u128; Phase::ALL.len()],
    tools: u32,
    tool: Option<Tool>,
    emission: Option<Observation>,
}

impl Session {
    fn lap(&mut self, phase: Phase) {
        let now = Instant::now();
        self.phases[phase as usize] += now.duration_since(self.last).as_nanos();
        self.last = now;
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn with_session(operation: impl FnOnce(&mut Session)) {
    ACTIVE.with(|active| {
        if let Some(session) = active.borrow_mut().as_mut() {
            operation(session);
        }
    });
}

/// Charge the time since the previous lap to `phase`.
pub fn lap(phase: Phase) {
    with_session(|session| session.lap(phase));
}

/// Run C emission, also observing the nested resolver stages when captured.
pub fn emission<T>(operation: impl FnOnce() -> T) -> T {
    if !ACTIVE.with(|active| active.borrow().is_some()) {
        return operation();
    }
    let mut operation = Some(operation);
    let observed = capture(|| (operation.take().expect("emission runs once"))());
    let (value, observation) = match observed {
        Ok((value, observation)) => (value, Some(observation)),
        // A refused capture did not run its closure.
        Err(_) => ((operation.take().expect("emission has not run"))(), None),
    };
    with_session(|session| {
        session.lap(Phase::CEmission);
        session.emission = observation;
    });
    value
}

/// Record the exact compiler invocation immediately before it starts.
pub(crate) fn tool(command: &Command, source: &Path, output: &Path, c_source: &str) {
    with_session(|session| {
        session.lap(Phase::Scratch);
        session.tools += 1;
        session.tool = Some(Tool {
            program: command.get_program().to_string_lossy().into_owned(),
            arguments: command
                .get_args()
                .map(|argument| {
                    if argument == source.as_os_str() {
                        "{source}".to_owned()
                    } else if argument == output.as_os_str() {
                        "{output}".to_owned()
                    } else {
                        argument.to_string_lossy().into_owned()
                    }
                })
                .collect(),
            c_source: c_source.to_owned(),
        });
        session.lap(Phase::Observer);
    });
}

/// The live observation. Dropping it, as every refused build does, discards it.
pub struct Capture {
    directory: PathBuf,
    _current_thread: PhantomData<*const ()>,
}

impl Capture {
    pub fn begin(directory: &Path) -> io::Result<Self> {
        if fs::read_dir(directory)?.next().transpose()?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the native build profile directory is not empty",
            ));
        }
        ACTIVE.with(|active| {
            let mut active = active.borrow_mut();
            if active.is_some() {
                return Err(io::Error::other("a native build is already observed"));
            }
            let now = Instant::now();
            *active = Some(Session {
                start: now,
                last: now,
                phases: [0; Phase::ALL.len()],
                tools: 0,
                tool: None,
                emission: None,
            });
            Ok(())
        })?;
        Ok(Self {
            directory: directory.to_path_buf(),
            _current_thread: PhantomData,
        })
    }

    /// Stop the clock, then write `emitted.c` and `phases.json` as new files.
    pub fn finish(self) -> io::Result<()> {
        lap(Phase::Finish);
        let session = ACTIVE
            .with(|active| active.borrow_mut().take())
            .ok_or_else(|| io::Error::other("the native build observation ended early"))?;
        let (Some(tool), 1) = (&session.tool, session.tools) else {
            return Err(io::Error::other(
                "a profiled native build must invoke the C compiler exactly once",
            ));
        };
        let phases = Phase::ALL
            .iter()
            .map(|phase| {
                let elapsed = nanoseconds(session.phases[*phase as usize]);
                (phase.name().to_owned(), elapsed.into())
            })
            .collect::<serde_json::Map<String, serde_json::Value>>();
        let stages = session.emission.as_ref().map(|observation| {
            [Stage::Resolve, Stage::HirValidate]
                .iter()
                .map(|stage| {
                    let row = observation.stages[*stage as usize];
                    let value = serde_json::json!({
                        "calls": row.calls,
                        "inclusive_ns": nanoseconds(row.inclusive_ns),
                        "self_ns": nanoseconds(row.self_ns),
                    });
                    (stage.name().to_owned(), value)
                })
                .collect::<serde_json::Map<String, serde_json::Value>>()
        });
        let report = serde_json::json!({
            "schema": SCHEMA,
            "compiler_version": env!("CARGO_PKG_VERSION"),
            "debug_assertions": cfg!(debug_assertions),
            "complete": session.emission.as_ref().is_some_and(|seen| seen.complete),
            "total_ns": nanoseconds(session.last.duration_since(session.start).as_nanos()),
            "phases_ns": phases,
            "c_emission_stages": stages,
            "tool": { "program": tool.program, "arguments": tool.arguments },
        });
        write_new(&self.directory.join("emitted.c"), tool.c_source.as_bytes())?;
        write_new(
            &self.directory.join("phases.json"),
            format!("{report}\n").as_bytes(),
        )
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.borrow_mut().take());
    }
}

fn nanoseconds(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laps_partition_the_total_and_a_dropped_capture_leaves_no_state() {
        let directory =
            std::env::temp_dir().join(format!("semaprax-native-phases-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();

        lap(Phase::Frontend);
        assert_eq!(emission(|| 7), 7);
        ACTIVE.with(|active| assert!(active.borrow().is_none()));

        let refused = Capture::begin(&directory).unwrap();
        assert!(Capture::begin(&directory).is_err());
        drop(refused);
        assert!(fs::read_dir(&directory).unwrap().next().is_none());

        let live = Capture::begin(&directory).unwrap();
        lap(Phase::Frontend);
        assert_eq!(emission(|| 9), 9);
        let (source, output) = (Path::new("in.c"), Path::new("out"));
        let mut command = Command::new("clang");
        command.arg("-O2").arg(source).arg("-o").arg(output);
        tool(&command, source, output, "int main(void);\n");
        lap(Phase::ToolProcess);
        live.finish().unwrap();

        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(directory.join("phases.json")).unwrap()).unwrap();
        let sum = report["phases_ns"]
            .as_object()
            .unwrap()
            .values()
            .map(|value| value.as_u64().unwrap())
            .sum::<u64>();
        assert_eq!(report["total_ns"].as_u64().unwrap(), sum);
        assert_eq!(report["complete"], true);
        assert_eq!(
            report["tool"]["arguments"],
            serde_json::json!(["-O2", "{source}", "-o", "{output}"])
        );
        // Old evidence is never overwritten or mixed with a later build.
        assert!(Capture::begin(&directory).is_err());
        fs::remove_dir_all(&directory).unwrap();
    }
}
