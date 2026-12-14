//! Backend tests share a process and inherit the same executable search path.
use std::io::ErrorKind;
use std::process::Command;
use std::sync::OnceLock;

pub(crate) fn command_available(name: &str) -> bool {
    static CLANG: OnceLock<bool> = OnceLock::new();
    static NODE: OnceLock<bool> = OnceLock::new();
    let (cache, requirement) = match name {
        "clang" => (&CLANG, "SPX_REQUIRE_CLANG"),
        "node" => (&NODE, "SPX_REQUIRE_NODE"),
        _ => return probe(name),
    };
    let available = *cache.get_or_init(|| probe(name));
    assert!(
        available || std::env::var_os(requirement).is_none(),
        "{requirement} requires {name}"
    );
    available
}

fn probe(name: &str) -> bool {
    match Command::new(name).arg("--version").output() {
        Ok(output) => {
            assert!(
                output.status.success(),
                "{name} --version failed with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            true
        }
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => panic!("cannot run {name} --version: {error}"),
    }
}
