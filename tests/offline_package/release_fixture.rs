//! Synthetic release inputs shared by manifest, provenance and dry-run tests.
use std::path::{Path, PathBuf};
use std::process::Command;

const PLATFORMS: [&str; 5] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
];

pub(super) fn archive_paths(dir: &Path, tag: &str) -> Vec<PathBuf> {
    PLATFORMS
        .iter()
        .map(|platform| {
            let extension = if platform.contains("windows") {
                "zip"
            } else {
                "tar.gz"
            };
            dir.join(format!("semaprax-{tag}-{platform}.{extension}"))
        })
        .collect()
}

pub(super) fn build_archives(dir: &Path, tag: &str, version: &str, commit: &str) {
    let script = r#"
import gzip, io, json, sys, tarfile, zipfile

version, tag, commit, *targets = sys.argv[1:]
for target in targets:
    name = f"semaprax-{tag}-{target}"
    member = f"{name}/release-manifest.json"
    data = json.dumps({
        "schema": "semaprax.release-artifact.v1", "version": version,
        "commit": commit, "target": target, "maturity": "beta",
        "binaries": ["semaprax", "semapraxd"], "nonclaims": []
    }).encode("utf-8")
    # Keep both archive formats independent of the test clock.
    if "windows" in target:
        with zipfile.ZipFile(name + ".zip", "w") as archive:
            archive.writestr(zipfile.ZipInfo(member), data)
    else:
        with gzip.GzipFile(name + ".tar.gz", "wb", mtime=0) as stream:
            with tarfile.open(fileobj=stream, mode="w") as archive:
                info = tarfile.TarInfo(name=member)
                info.size = len(data)
                archive.addfile(info, io.BytesIO(data))
"#;
    let build = Command::new("python3")
        .args(["-c", script, version, tag, commit])
        .args(PLATFORMS)
        .current_dir(dir)
        .output()
        .expect("python3 must build synthetic archives");
    assert!(
        build.status.success(),
        "synthetic archive build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
}

pub(super) fn build_manifest(
    archives_dir: &Path,
    tag: &str,
    version: &str,
    commit: &str,
) -> PathBuf {
    build_archives(archives_dir, tag, version, commit);
    let manifest_path = archives_dir.join("release-manifest.json");
    let output = Command::new("python3")
        .args([
            "scripts/release-manifest.py",
            "--version",
            version,
            "--tag",
            tag,
            "--commit",
            commit,
            "--archives-dir",
        ])
        .arg(archives_dir)
        .args(["--output"])
        .arg(&manifest_path)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("release-manifest.py must run");
    assert!(
        output.status.success(),
        "manifest stage failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    manifest_path
}
