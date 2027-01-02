//! Interrupt a supervised native policy run through the real CLI. An inert
//! `clang` stand-in selects the phase, so no C toolchain is needed.
use crate::{piped_command, temp_dir::TempDir};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::{Command, Output};

const ECHO: &str = include_str!("../fixtures/command-policy/echo.spx");
const POLICY: &str = include_str!("../fixtures/command-policy/echo.json");

/// Every script finds the requested output, which is the last argument.
const OUTPUT: &str = "#!/bin/sh\nfor output; do :; done\n";
const STALL: &str = "env > compiling\nexec /bin/sleep 30\n";
const EXTRA: &str = "printf foreign > \"${output%/*}/extra\"\n";
const LINK: &str =
    "printf '#!/bin/sh\\n/usr/bin/env > running\\nexec /bin/sleep 30\\n' > \"$output\"\n\
                    chmod 700 \"$output\"\n";

struct Run {
    work: TempDir,
    scratch: PathBuf,
}

impl Run {
    fn new(scratch: PathBuf, compiler: &str) -> Self {
        let work = TempDir::new_canonical("policy-scratch");
        std::fs::write(work.join("app.spx"), ECHO).unwrap();
        std::fs::write(work.join("policy.json"), POLICY).unwrap();
        let clang = work.join("clang");
        std::fs::write(&clang, format!("{OUTPUT}{compiler}")).unwrap();
        std::fs::set_permissions(&clang, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { work, scratch }
    }

    fn expire(&self) -> Output {
        self.expire_with_key(None)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command
            .current_dir(&self.work)
            .env("TMPDIR", &self.scratch)
            .env("PATH", format!("{}:/usr/bin:/bin", self.work.display()))
            .args(["run", "app.spx", "--policy", "policy.json", "--native"])
            .args(["--caps", "process.stdin.read,process.stdout.write"]);
        command
    }

    fn expire_with_key(&self, key: Option<&str>) -> Output {
        let mut command = self.command();
        command.args(["--deadline-ms", "4000"]);
        if let Some(key) = key {
            command.env("SEMAPRAX_SCRATCH_INVENTORY_KEY", key);
        }
        let output = piped_command::run(&mut command, b"private sample").0;
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        output
    }
}

fn owners(scratch: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(scratch)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[test]
fn command_policy_scratch_is_reclaimed_after_interrupted_compilation() {
    let scratch = TempDir::new_canonical("policy-scratch-root");
    let run = Run::new(scratch.to_path_buf(), STALL);
    let output = run.expire();
    assert_eq!(output.stderr, b"command policy deadline exceeded\n");
    let environment = std::fs::read_to_string(run.work.join("compiling")).unwrap();
    assert!(!environment.contains("SEMAPRAX_SCRATCH_INVENTORY_KEY"));
    assert!(owners(&scratch).is_empty());
}

#[test]
fn command_policy_scratch_is_reclaimed_after_interrupted_execution() {
    let scratch = TempDir::new_canonical("policy-scratch-root");
    let run = Run::new(scratch.to_path_buf(), LINK);
    let output = run.expire();
    assert_eq!(output.stderr, b"command policy deadline exceeded\n");
    let environment = std::fs::read_to_string(run.work.join("running")).unwrap();
    assert!(!environment.contains("SEMAPRAX_SCRATCH_INVENTORY_KEY"));
    assert!(owners(&scratch).is_empty());
}

#[test]
fn command_policy_scratch_parallel_owners_keep_only_the_unexpected_file() {
    let scratch = TempDir::new_canonical("policy-scratch-root");
    let clean = Run::new(scratch.to_path_buf(), STALL);
    let extra = Run::new(scratch.to_path_buf(), &format!("{EXTRA}{STALL}"));
    let (clean_output, extra_output) = std::thread::scope(|scope| {
        let clean = scope.spawn(|| clean.expire());
        let extra = scope.spawn(|| extra.expire());
        (clean.join().unwrap(), extra.join().unwrap())
    });
    assert!(clean.work.join("compiling").exists() && extra.work.join("compiling").exists());
    assert_eq!(clean_output.stderr, b"command policy deadline exceeded\n");
    assert_eq!(
        String::from_utf8(extra_output.stderr).unwrap(),
        "command policy deadline exceeded\nprivate scratch retained; ownership unconfirmed\n"
    );
    let roots = owners(&scratch);
    assert_eq!(roots.len(), 1, "{roots:?}");
    // The recorded C source beside it is gone; the ledger and one directory stay.
    let mut kept = owners(&roots[0]);
    kept.retain(|path| path.is_dir());
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(owners(&kept[0]), [kept[0].join("extra")]);
    assert_eq!(std::fs::read(kept[0].join("extra")).unwrap(), b"foreign");
}

#[test]
fn command_policy_scratch_ordinary_run_ignores_ambient_inventory_key() {
    let scratch = TempDir::new_canonical("policy-ordinary-inventory");
    let ledger = scratch.join("inventory");
    std::fs::write(&ledger, b"").unwrap();
    let run = Run::new(scratch.to_path_buf(), "env > compiling\nexit 1\n");
    let mut command = run.command();
    command.env("SEMAPRAX_SCRATCH_INVENTORY_KEY", "0".repeat(64));
    let output = piped_command::run(&mut command, b"private sample").0;
    assert!(!output.status.success(), "{output:?}");
    let environment = std::fs::read_to_string(run.work.join("compiling")).unwrap();
    assert!(!environment.contains("SEMAPRAX_SCRATCH_INVENTORY_KEY"));
    assert_eq!(std::fs::read(&ledger).unwrap(), b"");
}

#[test]
fn command_policy_scratch_supervisor_ignores_ambient_inventory_key() {
    let scratch = TempDir::new_canonical("policy-ambient-inventory");
    let ledger = scratch.join("inventory");
    std::fs::write(&ledger, b"").unwrap();
    let run = Run::new(scratch.to_path_buf(), STALL);
    let output = run.expire_with_key(Some(
        "0000000000000000000000000000000000000000000000000000000000000000",
    ));
    assert_eq!(output.stderr, b"command policy deadline exceeded\n");
    assert_eq!(std::fs::read(&ledger).unwrap(), b"");
    assert_eq!(owners(&scratch), [ledger]);
}
