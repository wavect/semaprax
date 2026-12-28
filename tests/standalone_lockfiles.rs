//! Standalone lockfile freshness and the workspace Windows dependency split.
//!
//! Several manifests outside the root workspace depend on `semaprax` by path:
//! the example projects and the isolated platform-test runners. Each carries
//! its own committed `Cargo.lock`. Adding a dependency to the root crate
//! therefore invalidates every one of them, and nothing in an ordinary local
//! build notices: the root workspace resolves fine, the tests pass, and the
//! break only appears on a runner, where `cargo fetch --locked` and
//! `cargo-deny --locked` fail before anything is compiled.
//!
//! That has now happened three times — `1232e985` (a new crate), `9be496e5`
//! (ed25519-dalek) and `a643f39f` (the Sigstore verification tree) — and each
//! time it reddened most of CI for a reason unrelated to the change under
//! test. This gate moves the discovery to the working tree, in seconds.
//!
//! The check is the same one the workflows perform:
//!
//!     cargo metadata --locked --offline --manifest-path <manifest>
//!
//! If Cargo reports that a lockfile needs updating, refresh that manifest and commit its lockfile:
//!
//!     cargo fetch --manifest-path <manifest>
//!
//! This gate deliberately does not link the compiler; like `module_size`, it
//! reads the tree and shells out.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Manifests that cannot be resolved standalone, with the reason.
///
/// An entry here is a structural impossibility, never a convenience. Each is
/// asserted to still be unresolvable, so an entry that becomes resolvable
/// fails the gate rather than quietly excusing a real manifest. A stale
/// lockfile can never be hidden by adding it here: that would be weakening a
/// gate to make it pass.
const NOT_RESOLVABLE_STANDALONE: &[(&str, &str)] = &[
    (
        "examples/ri13-combined-app/linked/Cargo.toml",
        "depends on generated/regex and generated/url packages absent from a fresh checkout",
    ),
    (
        "examples/ri13-m1-regex-url/consumer/Cargo.toml",
        "depends on ../generated/regex and ../generated/url packages absent from a fresh checkout",
    ),
    (
        "examples/frame-payload-rust/Cargo.toml",
        "depends on examples/frame-payload-generated-sdk/, which the gate generates \
         and which is absent from a fresh checkout; no workflow fetches it --locked",
    ),
    (
        "crates/semaprax-native-rust-interop-builder/tests/fixtures/rich-rust-missing-vendor-fixture/Cargo.toml",
        "deliberately names the unavailable missing-vendor package",
    ),
    (
        "crates/semaprax-native-rust-interop-builder/tests/fixtures/rich-rust-shape-fixture/Cargo.toml",
        "deliberately names the unavailable shape-dual package",
    ),
    (
        "crates/semaprax-native-rust-interop-builder/tests/fixtures/rich-rust-vendored-fixture/Cargo.toml",
        "deliberately names the unavailable fixture-vendor package",
    ),
];

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// cargo-deny skips one superseded version globally. Bind that exception to
/// every direct edge in Cargo's generated lock, including Android's jni entry
/// that a Windows-only dependency tree would miss.
#[test]
fn workspace_windows_link_split_has_only_the_reviewed_parents() {
    let policy = include_str!("../deny.toml");
    assert!(policy
        .lines()
        .any(|line| line == r#"multiple-versions = "deny""#));
    let exceptions: Vec<_> = policy
        .split_once("skip = [")
        .expect("workspace bans exceptions")
        .1
        .split_once(']')
        .expect("end of bans exceptions")
        .0
        .split(['"', '\''])
        .filter(|value| {
            value.starts_with("windows-link")
                || matches!(*value, "getrandom@0.3.4" | "rand_core@0.9.5")
        })
        .collect();
    assert_eq!(exceptions, ["windows-link@0.2.1"]);

    let mut versions = Vec::new();
    let mut parents = Vec::new();
    let lock = include_str!("../Cargo.lock");
    for package in lock.split("[[package]]").skip(1) {
        // Cargo writes name and version first, then the source and dependency
        // strings. Keep the whole dependency ID so an unqualified edge or a
        // second source cannot be mistaken for an approved version.
        let mut fields = package.split('"').skip(1).step_by(2);
        let name = fields.next().expect("locked package name");
        let version = fields.next().expect("locked package version");
        if name == "windows-link" {
            versions.push(version);
        }
        for dependency in fields {
            if dependency.split_whitespace().next() == Some("windows-link") {
                parents.push((name, version, dependency));
            }
        }
    }
    versions.sort_unstable();
    parents.sort_unstable();
    assert_eq!(versions, ["0.101.0", "0.2.1"]);
    assert_eq!(
        parents,
        [
            ("jiff", "1.1.1", "windows-link 0.2.1"),
            ("jni", "0.22.4", "windows-link 0.2.1"),
            ("libloading", "0.9.1", "windows-link 0.2.1"),
            ("tokio", "1.55.0", "windows-link 0.101.0"),
            ("windows-sys", "0.61.2", "windows-link 0.2.1"),
        ]
    );
}

/// Every committed `Cargo.lock` outside the root workspace, in stable order.
fn standalone_manifests(root: &Path) -> Vec<String> {
    let listed = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--", "*Cargo.lock"])
        .output()
        .expect("git ls-files must run from the repository root");
    assert!(
        listed.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&listed.stderr)
    );

    let mut manifests: Vec<String> = String::from_utf8(listed.stdout)
        .expect("git prints UTF-8 paths here")
        .split_terminator('\0')
        // The root lock belongs to the workspace this test runs in.
        .filter_map(standalone_manifest)
        .collect();
    manifests.sort();
    manifests
}

// Evidence copies are immutable partial snapshots, not runnable projects. Named
// lock fixtures (for example `ri06-regex-1.13.1.Cargo.lock`) are consumed
// by their owning code and do not have adjacent Cargo.toml manifests.
fn standalone_manifest(lock: &str) -> Option<String> {
    if lock.starts_with("docs/evidence/") {
        return None;
    }
    lock.strip_suffix("/Cargo.lock")
        .map(|directory| format!("{directory}/Cargo.toml"))
}

#[test]
fn discovery_distinguishes_projects_from_archives_and_named_lock_fixtures() {
    assert_eq!(
        standalone_manifest("examples/owned-data-rust/Cargo.lock"),
        Some("examples/owned-data-rust/Cargo.toml".to_owned())
    );
    assert_eq!(
        standalone_manifest("crates/fixture/Cargo.lock"),
        Some("crates/fixture/Cargo.toml".to_owned())
    );
    for lock in [
        "Cargo.lock",
        "crates/semaprax-toolchain/src/fixtures/ri06-regex-1.13.1.Cargo.lock",
        "docs/evidence/snapshot/before/Cargo.lock",
    ] {
        assert_eq!(standalone_manifest(lock), None, "{lock}");
    }
}

fn resolves_locked_and_offline(root: &Path, manifest: &str) -> Result<(), String> {
    let resolved = Command::new(env!("CARGO"))
        .arg("metadata")
        .args(["--locked", "--offline", "--format-version", "1"])
        .arg("--manifest-path")
        .arg(root.join(manifest))
        .stdout(Stdio::null())
        .output()
        .expect("cargo must be invocable");
    if resolved.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&resolved.stderr).trim().to_owned())
}

#[test]
fn every_standalone_lockfile_resolves_against_its_manifest() {
    let root = repository_root();
    let manifests = standalone_manifests(&root);
    assert!(
        !manifests.is_empty(),
        "no standalone lockfiles were discovered; this gate would pass over \
         nothing. Check that `git ls-files '*Cargo.lock'` still works here."
    );

    let mut failures = Vec::new();
    let mut checked = 0usize;
    for manifest in &manifests {
        if NOT_RESOLVABLE_STANDALONE
            .iter()
            .any(|(excused, _)| excused == manifest)
        {
            continue;
        }
        checked += 1;
        if let Err(reason) = resolves_locked_and_offline(&root, manifest) {
            failures.push(format!("  {manifest}\n    {reason}"));
        }
    }

    assert!(
        checked > 0,
        "every discovered manifest was excused; this gate would pass over nothing"
    );
    assert!(
        failures.is_empty(),
        "Cargo could not resolve {} standalone manifest(s) with --locked --offline:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_excused_manifest_is_still_genuinely_unresolvable() {
    let root = repository_root();
    for (manifest, reason) in NOT_RESOLVABLE_STANDALONE {
        assert!(
            root.join(manifest).exists(),
            "{manifest} is excused from the lockfile gate but no longer exists; \
             drop the entry"
        );
        assert!(
            resolves_locked_and_offline(&root, manifest).is_err(),
            "{manifest} is excused from the lockfile gate as: {reason}\n\
             It now resolves standalone, so the excuse is obsolete. Remove the \
             entry so the manifest is checked like every other one."
        );
    }
}

#[test]
fn the_discovered_set_covers_every_manifest_the_workflows_fetch_locked() {
    let root = repository_root();
    let workflow = std::fs::read_to_string(root.join(".github/workflows/ci.yml"))
        .expect("the CI workflow must be readable");
    let discovered = standalone_manifests(&root);

    let mut unknown = Vec::new();
    for line in workflow.lines() {
        let Some(rest) = line.split("--manifest-path").nth(1) else {
            continue;
        };
        if !line.contains("--locked") {
            continue;
        }
        let manifest = rest.split_whitespace().next().unwrap_or_default();
        if manifest.is_empty() || manifest.contains("${{") {
            continue;
        }
        if !discovered.iter().any(|known| known == manifest) {
            unknown.push(manifest.to_owned());
        }
    }
    unknown.sort();
    unknown.dedup();

    assert!(
        unknown.is_empty(),
        "the CI workflow fetches these manifests with --locked, but they carry \
         no committed lockfile this gate can check:\n  {}\n\
         Commit the lockfile, or the runner resolves it from the network.",
        unknown.join("\n  ")
    );
}
