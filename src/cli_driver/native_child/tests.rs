use std::{env, process::Command};

#[cfg(unix)]
fn raw_value() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(vec![b'a', 0xff])
}

// Re-enter this test in an isolated process. An extra exact filter carries
// the stage so the environment under test needs no control variables.
fn run_stage(mut command: Command, stage: &str) {
    let thread = std::thread::current();
    let output = command
        .args(["--exact", thread.name().unwrap(), stage, "--nocapture"])
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains(stage),
        "{output:?}"
    );
}

#[test]
fn native_child_inherits_only_granted_environment() {
    const HOST: &str = "spx-3507-host";
    const NONE: &str = "spx-3507-no-grants";
    const SOME: &str = "spx-3507-selected";
    let exe = env::current_exe().unwrap();
    let stage = env::args_os().find(|arg| arg == HOST || arg == NONE || arg == SOME);
    match stage.as_deref().and_then(|s| s.to_str()) {
        None => {
            let mut host = Command::new(exe);
            host.env_clear()
                .env("SPX_ALLOWED", "value")
                .env("SPX_EMPTY", "")
                .env("SPX_UNRELATED", "private");
            #[cfg(unix)]
            host.env("SPX_RAW", raw_value());
            #[cfg(windows)]
            host.env("SystemRoot", env::var_os("SystemRoot").unwrap());
            run_stage(host, HOST);
        }
        Some(HOST) => {
            run_stage(super::command(&exe, &[]), NONE);
            let names = [
                "SPX_ALLOWED",
                "SPX_ALLOWED",
                "SPX_EMPTY",
                "SPX_MISSING",
                "SPX_RAW",
            ];
            run_stage(super::command(&exe, &names.map(String::from)), SOME);
            println!("{HOST}");
        }
        Some(mode) => {
            let granted = mode == SOME;
            assert_eq!(env::var_os("SPX_UNRELATED"), None);
            assert_eq!(env::var_os("SPX_MISSING"), None);
            assert_eq!(env::var_os("SPX_ALLOWED"), granted.then(|| "value".into()));
            assert_eq!(env::var_os("SPX_EMPTY"), granted.then(|| "".into()));
            #[cfg(unix)]
            assert_eq!(env::var_os("SPX_RAW"), granted.then(raw_value));
            #[cfg(windows)]
            assert!(env::var_os("SystemRoot").is_some());
            println!("{mode}");
        }
    }
}
