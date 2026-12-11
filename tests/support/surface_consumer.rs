//! Compile fixed public API probes as separate crates against the production dependency.
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

pub(super) fn check(
    directory: &Path,
    name: &str,
    sources: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
) -> Command {
    let compiler = serde_json::to_string(env!("CARGO_MANIFEST_DIR")).unwrap();
    let manifest = |version: &str| {
        format!(
            "[package]\nname = \"{name}\"\nedition = \"2021\"\nversion = \"{version}\"\n\n\
             [workspace]\n\n[dependencies]\nsemaprax = {{ path = {compiler}, default-features = false }}\n"
        )
    };
    // Cargo may reuse a successful root artifact across temporary workspaces with
    // the same package and binary names. Bind the package to every authored input.
    let mut digest = Sha256::new();
    let mut field = |bytes: &[u8]| {
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    };
    field(manifest("0.0.0").as_bytes());
    for (relative, source) in sources {
        let (relative, source) = (relative.as_ref(), source.as_ref());
        field(relative.as_bytes());
        field(source.as_bytes());
        let path = directory.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
    let version = format!(
        "0.0.0+{:x}",
        semaprax::digest_hex::LowerHex(digest.finalize())
    );
    std::fs::write(directory.join("Cargo.toml"), manifest(&version)).unwrap();

    let mut command = super::cargo_consumer::check(directory);
    // Cargo supplies the selected target's tmp path to integration tests at compile
    // time, including --target-dir and config-file selections. Direct rustc
    // harnesses can still select a target explicitly or use their own fixture.
    let tmp = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("CARGO_TARGET_DIR").map(|target| PathBuf::from(target).join("tmp"))
        });
    let target = tmp.map_or_else(
        || directory.join("target"),
        |tmp| tmp.join("semaprax-surface-checks"),
    );
    command.env("CARGO_TARGET_DIR", target);
    command
}
