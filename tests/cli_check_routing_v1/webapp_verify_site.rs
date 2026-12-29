//! Site verification must neither execute generated code nor repair the tree.
use super::*;
use std::collections::BTreeMap;
use std::time::SystemTime;

// Include directory entries, file modifications and link targets without following links.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (fs::FileType, SystemTime, String)> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        let bytes = if meta.is_symlink() {
            fs::read_link(&path)
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        } else if meta.is_dir() {
            entries.extend(snapshot(&path));
            Vec::new()
        } else {
            fs::read(&path).unwrap()
        };
        entries.insert(
            path,
            (
                meta.file_type(),
                meta.modified().unwrap(),
                source_digest(&bytes),
            ),
        );
    }
    entries
}

fn check(root: &Path, args: &[&str], status: i32) {
    let before = snapshot(root);
    let out = webapp(root, args);
    assert_eq!(out.status.code(), Some(status), "{args:?} {out:?}");
    assert_eq!(snapshot(root), before, "{args:?}");
    if status == 0 {
        assert!(out.stderr.is_empty(), "{out:?}");
    } else {
        assert!(out.stdout.is_empty() && !out.stderr.is_empty(), "{out:?}");
        if status == 1 {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("SPX-WA104"),
                "{out:?}"
            );
        }
    }
}

const VERIFY: &[&str] = &["workboard.spx", "--verify-site", "site"];

#[test]
fn webapp_verify_site_checks_every_byte_and_exact_inventory_without_repair() {
    let root = fixture();
    let projection = workboard_projection(&root);
    let site = root.join("site");
    check(&root, VERIFY, 1);
    semaprax::webapp::write(&site, &projection).unwrap();
    check(&root, VERIFY, 0);
    fs::copy(root.join("workboard.spx"), root.join("renamed.spx")).unwrap();
    check(&root, &["renamed.spx", "--verify-site", "site"], 1);
    assert_eq!(projection.files.len(), 8);
    for (name, text) in &projection.files {
        let path = site.join(name);
        let mut bytes = text.as_bytes().to_vec();
        // Keep the length unchanged and include invalid UTF-8.
        *bytes.last_mut().unwrap() = 0xff;
        fs::write(&path, bytes).unwrap();
        check(&root, VERIFY, 1);
        fs::remove_file(&path).unwrap();
        check(&root, VERIFY, 1);
        fs::write(path, text).unwrap();
    }
    fs::write(site.join(".extra"), "").unwrap();
    check(&root, VERIFY, 1);
    fs::remove_file(site.join(".extra")).unwrap();
    let server = site.join("server.mjs");
    fs::write(
        &server,
        "import {writeFileSync} from 'node:fs'; writeFileSync('executed', '');",
    )
    .unwrap();
    check(&root, VERIFY, 1);
    fs::remove_file(&server).unwrap();
    fs::create_dir(server).unwrap();
    check(&root, VERIFY, 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_verify_site_uses_the_requested_title() {
    let root = fixture();
    workboard_projection(&root);
    let out = webapp(
        &root,
        &["workboard.spx", "-o", "site", "--title", "Our desk"],
    );
    assert!(out.status.success(), "{out:?}");
    check(&root, &[VERIFY, &["--title", "Our desk"]].concat(), 0);
    check(&root, &[VERIFY, &["--title", "Other desk"]].concat(), 1);
    check(&root, VERIFY, 1);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn webapp_verify_site_refuses_linked_root_and_byte_identical_linked_files() {
    use std::os::unix::fs::symlink;
    let root = fixture();
    let projection = workboard_projection(&root);
    let site = root.join("site");
    semaprax::webapp::write(&site, &projection).unwrap();
    symlink(&site, root.join("linked")).unwrap();
    check(&root, &["workboard.spx", "--verify-site", "linked"], 1);
    for name in ["schema.js", "style.css"] {
        let target = root.join(name);
        let path = site.join(name);
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();
        check(&root, VERIFY, 1);
        fs::remove_file(&path).unwrap();
        fs::rename(target, path).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn webapp_verify_site_rejects_mixed_modes_and_malformed_paths_without_writes() {
    let root = fixture();
    let projection = workboard_projection(&root);
    semaprax::webapp::write(&root.join("site"), &projection).unwrap();
    for extra in [
        &["--api"][..],
        &["--new", "board"],
        &["--graph"],
        &["-o", "out"],
        &["--output", "out"],
        &["--verify-site", "site"],
        &["--rust-api"],
        &["--rust-client"],
        &["--json"],
        &["--entity", "task"],
        &["--read-only"],
        &["--pin-projection"],
    ] {
        check(&root, &[VERIFY, extra].concat(), 2);
    }
    for args in [
        &["workboard.spx", "--verify-site"][..],
        &["workboard.spx", "--verify-site", "--api"],
        &["workboard.spx", "--verify-site", "--title"],
        &["workboard.spx", "--verify-site", "-o"],
        &["workboard.spx", "--verify-site", "--verify-site"],
        &["--new", "board", "--verify-site", "site"],
        &["--new", "--verify-site"],
    ] {
        check(&root, args, 2);
    }
    fs::remove_dir_all(root).unwrap();
}
