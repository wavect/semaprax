//! `semaprax add` and `semaprax fetch`: the explicit, network-free dependency
//! steps around `resolve`. `add` rewrites a Package Manifest v1 table manifest
//! canonically with one more `[dependencies]` row and leaves it untouched on
//! any rejection; `fetch` replays Subject-v3 envelopes and files them into the
//! content-addressed cache by digest, so `resolve` can select them.

use std::path::Path;

use crate::cli_fixture::{cli, Fixture};

use crate::dependency_fixture::{self, digest_hex};
use semaprax::project::ProjectManifest;
use serde_json::Value;

const MANIFEST: &str = "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"calculator.add\"]\n";

fn subject(package: &str, version: &str, spx: &str, dependencies: &[(&str, &str)]) -> String {
    dependency_fixture::subject(
        package,
        version,
        &dependency_fixture::report(spx),
        dependencies,
    )
}

fn fixture(label: &str, manifest: &str) -> Fixture {
    Fixture {
        root: crate::cli_fixture::consumer(label, manifest),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn manifest_text(root: &Path) -> String {
    std::fs::read_to_string(root.join("semaprax.toml")).unwrap()
}

fn cli_display_path(path: &Path) -> String {
    let rendered = path.display().to_string();
    if cfg!(windows) {
        rendered
            .strip_prefix("\\\\?\\")
            .unwrap_or(&rendered)
            .to_owned()
    } else {
        rendered
    }
}

#[test]
fn add_appends_sorted_rows_canonically_and_rejects_without_writing() {
    let fixture = fixture("add", MANIFEST);
    let root = &fixture.root;
    let first = cli(
        root,
        &["add", ".", "examples.meaning", "^1.0.0", "--external"],
    );
    assert!(first.status.success(), "{}", text(&first.stderr));
    assert_eq!(
        text(&first.stdout),
        format!(
            "added examples.meaning = \"^1.0.0\" to {}\n",
            cli_display_path(&root.join("semaprax.toml"))
        )
    );
    let after_first = manifest_text(root);
    assert_eq!(
        after_first,
        format!("{MANIFEST}\n[dependencies]\nexamples.meaning = \"^1.0.0\"\n")
    );
    ProjectManifest::parse(&after_first).unwrap();

    // A second row is byte-sorted before the first; the manifest path form works too.
    let second = cli(
        root,
        &[
            "add",
            "semaprax.toml",
            "examples.calculator",
            "=2.0.0",
            "--external",
        ],
    );
    assert!(second.status.success(), "{}", text(&second.stderr));
    let after_second = manifest_text(root);
    assert!(after_second.ends_with(
        "[dependencies]\nexamples.calculator = \"=2.0.0\"\nexamples.meaning = \"^1.0.0\"\n"
    ));
    ProjectManifest::parse(&after_second).unwrap();

    for (arguments, code) in [
        (&["add", ".", "examples.meaning", "~1.0.0"][..], "SPX-J127"),
        (&["add", ".", "examples.other", "1.0"][..], "SPX-J100"),
        (&["add", ".", "Examples.Other", "^1.0.0"][..], "SPX-J100"),
        (
            &[
                "add",
                root.join("missing").to_str().unwrap(),
                "a.b",
                "^1.0.0",
            ][..],
            "SPX-I001",
        ),
    ] {
        let rejected = cli(root, arguments);
        assert_eq!(rejected.status.code(), Some(1), "{arguments:?}");
        assert!(rejected.stdout.is_empty(), "{arguments:?}");
        assert!(
            text(&rejected.stderr).contains(code),
            "{arguments:?}: {}",
            text(&rejected.stderr)
        );
        assert_eq!(manifest_text(root), after_second, "{arguments:?}");
    }
    for arguments in [
        &["add"][..],
        &["add", "."][..],
        &["add", ".", "a.b"][..],
        &["add", ".", "a.b", "^1.0.0", "extra"][..],
        &["add", ".", "--name", "^1.0.0"][..],
    ] {
        let output = cli(root, arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty());
    }
}

/// Issue #2920: `add` must not write a row the next `check` refuses.
#[test]
fn add_refuses_what_check_could_not_resolve() {
    let fixture = fixture("add-unknown", MANIFEST);
    let root = &fixture.root;
    for (arguments, hint) in [
        (
            &["add", ".", "leftpad", "^0.1.0"][..],
            "lists the bundled packages",
        ),
        (
            &["add", ".", "std.text.ops", "^9.9.9"][..],
            "the available version is 0.1.0",
        ),
        (
            &["add", ".", "std.text.ops", "^9.9.9", "--external"][..],
            "the available version is 0.1.0",
        ),
        (
            &["add", ".", "std.txt", "^0.1.0"][..],
            "did you mean `std.text`",
        ),
        (
            &["add", ".", "std.txt", "^0.1.0", "--external"][..],
            "did you mean `std.text`",
        ),
    ] {
        let rejected = cli(root, arguments);
        assert_eq!(rejected.status.code(), Some(1), "{arguments:?}");
        assert!(rejected.stdout.is_empty(), "{arguments:?}");
        let stderr = text(&rejected.stderr);
        assert!(
            stderr.contains("SPX-J121") && stderr.contains(hint),
            "{arguments:?}: {stderr}"
        );
        assert_eq!(manifest_text(root), MANIFEST, "{arguments:?}");
    }
    let bundled = cli(root, &["add", ".", "std.text.ops", "^0.1.0"]);
    assert!(bundled.status.success(), "{}", text(&bundled.stderr));

    // An ordinary package already supplied by `[dependency-sources]` needs no flag.
    let listed = format!(
        "{}\n[dependency-sources]\nexamples.meaning = \"vendor/meaning.json\"\n",
        manifest_text(root)
    );
    std::fs::write(root.join("semaprax.toml"), listed).unwrap();
    let ordinary = cli(root, &["add", ".", "examples.meaning", "^1.0.0"]);
    assert!(ordinary.status.success(), "{}", text(&ordinary.stderr));
}

#[test]
fn add_requires_the_table_layout() {
    let calculator = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    let fixture = fixture(
        "frozen",
        &std::fs::read_to_string(calculator.join("semaprax.toml")).unwrap(),
    );
    let before = manifest_text(&fixture.root);
    let output = cli(&fixture.root, &["add", ".", "examples.meaning", "^1.0.0"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("SPX-J127") && stderr.contains("--layout tables"),
        "{stderr}"
    );
    assert_eq!(manifest_text(&fixture.root), before);
}

#[test]
fn fetch_files_replayed_subjects_by_digest_and_resolve_selects_them() {
    let fixture = fixture(
        "fetch",
        &format!("{MANIFEST}\n[dependencies]\nexamples.meaning = \"^1.0.0\"\n\n[targets]\nmatrix = [\"native64\"]\n"),
    );
    let root = &fixture.root;
    let meaning = subject("examples.meaning", "1.0.0", "examples/meaning.spx", &[]);
    let calculator = subject(
        "examples.calculator",
        "2.0.0",
        "examples/calculator.spx",
        &[],
    );
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    std::fs::write(root.join("inbox/meaning.json"), &meaning).unwrap();
    std::fs::write(root.join("inbox/calculator.json"), &calculator).unwrap();

    let fetched = cli(
        root,
        &[
            "fetch",
            "cache",
            "inbox/meaning.json",
            "inbox/calculator.json",
        ],
    );
    assert!(fetched.status.success(), "{}", text(&fetched.stderr));
    let receipt: Value = serde_json::from_str(&text(&fetched.stdout)).unwrap();
    assert_eq!(receipt["schema"], "semaprax.fetch-receipt.v1");
    assert_eq!(receipt["cache"], "cache");
    assert_eq!(receipt["subjects"][0]["package"], "examples.meaning");
    assert_eq!(receipt["subjects"][0]["version"], "1.0.0");
    assert_eq!(receipt["subjects"][0]["state"], "added");
    assert_eq!(receipt["subjects"][1]["package"], "examples.calculator");
    assert_eq!(receipt["subjects"][1]["state"], "added");
    let meaning_hex = digest_hex(&meaning);
    assert_eq!(
        receipt["subjects"][0]["digest"],
        format!("sha256:{meaning_hex}")
    );
    assert_eq!(
        std::fs::read_to_string(root.join("cache").join(format!("{meaning_hex}.json"))).unwrap(),
        meaning
    );
    let mut names: Vec<_> = std::fs::read_dir(root.join("cache"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&format!("{meaning_hex}.json")));

    // Refetching is idempotent and says so; the cache is unchanged.
    let again = cli(root, &["fetch", "cache", "inbox/meaning.json"]);
    assert!(again.status.success());
    let receipt: Value = serde_json::from_str(&text(&again.stdout)).unwrap();
    assert_eq!(receipt["subjects"][0]["state"], "present");

    // The fetched cache is exactly what resolve reads.
    let resolved = cli(
        root,
        &["resolve", ".", "--target", "native64", "--cache", "cache"],
    );
    assert!(resolved.status.success(), "{}", text(&resolved.stderr));
    let evidence: Value = serde_json::from_str(&text(&resolved.stdout)).unwrap();
    assert!(text(&resolved.stdout).contains("examples.meaning"));
    assert!(evidence["schema"]
        .as_str()
        .unwrap()
        .starts_with("semaprax."));
}

#[test]
fn fetch_rejects_tampered_subjects_and_content_address_collisions_before_writing() {
    let fixture = fixture("closed", MANIFEST);
    let root = &fixture.root;
    let meaning = subject("examples.meaning", "1.0.0", "examples/meaning.spx", &[]);
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    std::fs::write(root.join("inbox/good.json"), &meaning).unwrap();
    std::fs::write(
        root.join("inbox/tampered.json"),
        meaning.replacen("\"version\":\"1.0.0\"", "\"version\":\"1.0.1\"", 1),
    )
    .unwrap();
    std::fs::write(root.join("inbox/not.json"), "{\"schema\":\"other\"}\n").unwrap();

    // A rejected operand rejects the run: the good subject beside it is not filed.
    for bad in [
        "inbox/tampered.json",
        "inbox/not.json",
        "inbox/missing.json",
    ] {
        let output = cli(root, &["fetch", "cache", "inbox/good.json", bad]);
        assert_eq!(output.status.code(), Some(1), "{bad}");
        assert!(output.stdout.is_empty(), "{bad}");
        assert!(!text(&output.stderr).is_empty(), "{bad}");
        assert!(!root.join("cache").exists(), "{bad}");
    }

    // An existing entry with different bytes at the same address is a collision.
    let hex = digest_hex(&meaning);
    std::fs::create_dir_all(root.join("cache")).unwrap();
    std::fs::write(root.join("cache").join(format!("{hex}.json")), "{}\n").unwrap();
    let collision = cli(root, &["fetch", "cache", "inbox/good.json"]);
    assert_eq!(collision.status.code(), Some(1));
    assert!(text(&collision.stderr).contains("SPX-J128"));
    assert_eq!(
        std::fs::read_to_string(root.join("cache").join(format!("{hex}.json"))).unwrap(),
        "{}\n"
    );
    for arguments in [
        &["fetch"][..],
        &["fetch", "cache"][..],
        &["fetch", "cache", "--json"][..],
    ] {
        let output = cli(root, arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
    }
}

#[test]
#[cfg(all(
    unix,
    any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox"
    )
))]
fn lock_bound_fetch_files_only_the_exact_held_subject_set() {
    let fixture = fixture("lock-bound-fetch", MANIFEST);
    let root = &fixture.root;
    let meaning = subject("examples.meaning", "1.0.0", "examples/meaning.spx", &[]);
    let calculator = subject(
        "examples.calculator",
        "2.0.0",
        "examples/calculator.spx",
        &[],
    );
    let lock = semaprax::package_lock_v3::generate(
        std::slice::from_ref(&meaning),
        &semaprax::package_lock_v3::LockOptions::default(),
    )
    .expect("exact lock");
    std::fs::create_dir_all(root.join("inbox")).unwrap();
    std::fs::write(root.join("inbox/lock.json"), &lock).unwrap();
    std::fs::write(root.join("inbox/meaning.json"), &meaning).unwrap();
    std::fs::write(root.join("inbox/calculator.json"), &calculator).unwrap();

    let fetched = cli(
        root,
        &[
            "fetch",
            "--lock",
            "inbox/lock.json",
            "held-cache",
            "inbox/meaning.json",
        ],
    );
    assert!(fetched.status.success(), "{}", text(&fetched.stderr));
    let receipt: Value = serde_json::from_str(&text(&fetched.stdout)).unwrap();
    assert_eq!(receipt["schema"], "semaprax.fetch-receipt.v2");
    assert_eq!(receipt["lock_binding"], true);
    assert_eq!(receipt["subjects"][0]["state"], "added");
    let repeated = cli(
        root,
        &[
            "fetch",
            "--lock",
            "inbox/lock.json",
            "held-cache",
            "inbox/meaning.json",
        ],
    );
    assert!(repeated.status.success(), "{}", text(&repeated.stderr));
    let receipt: Value = serde_json::from_slice(&repeated.stdout).unwrap();
    assert_eq!(receipt["subjects"][0]["state"], "present");
    let hex = digest_hex(&meaning);
    assert_eq!(
        std::fs::read_to_string(root.join("held-cache").join(format!("{hex}.json"))).unwrap(),
        meaning
    );

    // A subject swapped for another valid subject cannot stand in for the
    // lock's held bytes. The all-or-nothing preflight leaves no new cache.
    let swapped = cli(
        root,
        &[
            "fetch",
            "--lock",
            "inbox/lock.json",
            "swapped-cache",
            "inbox/calculator.json",
        ],
    );
    assert_eq!(swapped.status.code(), Some(1));
    assert!(!root.join("swapped-cache").exists());

    // A stale lock is also exact-byte replay failure, not a cache-key
    // substitution. Reusing the old lock after changing the held input cannot
    // roll a cache backwards.
    let stale = cli(
        root,
        &[
            "fetch",
            "--lock",
            "inbox/lock.json",
            "stale-cache",
            "inbox/meaning.json",
            "inbox/calculator.json",
        ],
    );
    assert_eq!(stale.status.code(), Some(1));
    assert!(!root.join("stale-cache").exists());

    // A tampered cache address is never overwritten, even when the supplied
    // lock and subject themselves replay exactly.
    std::fs::create_dir(root.join("tampered-cache")).unwrap();
    std::fs::write(
        root.join("tampered-cache").join(format!("{hex}.json")),
        "foreign\n",
    )
    .unwrap();
    let tampered = cli(
        root,
        &[
            "fetch",
            "--lock",
            "inbox/lock.json",
            "tampered-cache",
            "inbox/meaning.json",
        ],
    );
    assert_eq!(tampered.status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(root.join("tampered-cache").join(format!("{hex}.json"))).unwrap(),
        "foreign\n"
    );
}

#[test]
#[cfg(not(all(
    unix,
    any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "redox"
    )
)))]
fn lock_bound_fetch_refuses_unsupported_host_before_cache_effects() {
    let fixture = fixture("lock-bound-unsupported", MANIFEST);
    let output = cli(
        &fixture.root,
        &[
            "fetch",
            "--lock",
            "missing-lock.json",
            "cache",
            "missing-subject.json",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("SPX-J128"));
    assert!(output.stdout.is_empty());
    assert!(!fixture.root.join("cache").exists());
}
