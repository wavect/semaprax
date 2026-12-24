//! Project Dependency Resolution v1: `semaprax resolve` selects a manifest's
//! `[dependencies]` against a local content-addressed cache of Subject-v3
//! envelopes, deterministically and with no registry or build. The cache
//! fixtures are built from real example sources through the same library API
//! the envelope resolver uses.

use crate::cli_fixture::cli;
use crate::standalone_cli::stdout;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::dependency_fixture::{digest_hex, report, subject};
use serde_json::Value;

/// Write a subject into the cache content-addressed: file `<hex>.json` where
/// the envelope digest is `sha256:<hex>`.
fn cache_subject(cache: &Path, subject: &str) -> String {
    let hex = digest_hex(subject);
    std::fs::write(cache.join(format!("{hex}.json")), subject).unwrap();
    hex
}

fn manifest(dependencies: &str, targets: Option<&str>) -> String {
    let mut text = String::from(
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"calculator.add\"]\n",
    );
    if !dependencies.is_empty() {
        text.push_str(&format!("\n[dependencies]\n{dependencies}"));
    }
    if let Some(matrix) = targets {
        text.push_str(&format!("\n[targets]\nmatrix = {matrix}\n"));
    }
    text
}

struct Fixture {
    root: crate::temp_dir::TempDir,
    cache: PathBuf,
}

fn fixture(label: &str, manifest_text: &str) -> Fixture {
    let root = crate::cli_fixture::consumer(label, manifest_text);
    let cache = root.join("cache");
    std::fs::create_dir(&cache).unwrap();
    Fixture { root, cache }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn resolve_selects_the_transitive_closure_from_the_cache_deterministically() {
    let meaning = report("examples/meaning.spx");
    let calculator = report("examples/calculator.spx");
    let fixture = fixture(
        "closure",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    // Two versions of the root dependency and one transitive dependency.
    cache_subject(
        &fixture.cache,
        &subject("examples.meaning", "1.0.0", &meaning, &[]),
    );
    cache_subject(
        &fixture.cache,
        &subject(
            "examples.meaning",
            "1.1.0",
            &meaning,
            &[("examples.calculator", "^2.0.0")],
        ),
    );
    cache_subject(
        &fixture.cache,
        &subject("examples.calculator", "2.0.0", &calculator, &[]),
    );

    let output = cli(
        &fixture.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let evidence: Value = serde_json::from_str(stdout(&output)).unwrap();
    assert_eq!(
        evidence["schema"],
        "semaprax.offline-package-resolution-evidence.v2"
    );
    let selected = evidence["payload"]["selected"].as_array().unwrap();
    let mut coordinates = selected
        .iter()
        .map(|row| {
            (
                row["package"].as_str().unwrap().to_owned(),
                row["version"].as_str().unwrap().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    coordinates.sort();
    assert_eq!(
        coordinates,
        [
            ("examples.calculator".to_owned(), "2.0.0".to_owned()),
            ("examples.meaning".to_owned(), "1.1.0".to_owned()),
        ],
        "the caret range picks 1.1.0, which pulls in the transitive calculator"
    );

    // Deterministic: a second run is byte-identical regardless of cache order.
    let again = cli(
        &fixture.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert_eq!(output.stdout, again.stdout);
}

#[test]
fn resolve_fails_closed_on_missing_deps_bad_content_address_and_target() {
    let meaning = report("examples/meaning.spx");

    // A manifest with no [dependencies] has nothing to resolve.
    let empty = fixture("empty", &manifest("", None));
    let output = cli(
        &empty.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("SPX-J126"), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("declares none"),
        "{}",
        stderr(&output)
    );

    let bad_empty_target = cli(
        &empty.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "bogus",
            "--cache",
            "cache",
        ],
    );
    assert_eq!(bad_empty_target.status.code(), Some(2));
    assert!(
        stderr(&bad_empty_target).contains("admits only"),
        "{}",
        stderr(&bad_empty_target)
    );

    // A subject filed under the wrong content address is an integrity failure.
    let tampered = fixture(
        "tampered",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    std::fs::write(
        tampered.cache.join("deadbeef.json"),
        subject("examples.meaning", "1.0.0", &meaning, &[]),
    )
    .unwrap();
    let output = cli(
        &tampered.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("is not content-addressed"),
        "{}",
        stderr(&output)
    );

    // A target outside the declared matrix is rejected before resolution.
    let bounded = fixture(
        "matrix",
        &manifest("examples.meaning = \"^1.0.0\"\n", Some("[\"wasm32\"]")),
    );
    cache_subject(
        &bounded.cache,
        &subject("examples.meaning", "1.0.0", &meaning, &[]),
    );
    let output = cli(
        &bounded.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("outside the manifest `[targets] matrix`"),
        "{}",
        stderr(&output)
    );
    // The declared target resolves.
    let output = cli(
        &bounded.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "wasm32",
            "--cache",
            "cache",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));

    // A missing cache directory and a bad target value are reported.
    let missing = fixture(
        "missing",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    std::fs::remove_dir_all(&missing.cache).unwrap();
    let output = cli(
        &missing.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "native64",
            "--cache",
            "cache",
        ],
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("SPX-J126"), "{}", stderr(&output));

    let bad_target = cli(
        &missing.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "x86",
            "--cache",
            "cache",
        ],
    );
    assert_eq!(bad_target.status.code(), Some(2));
    assert!(
        stderr(&bad_target).contains("admits only"),
        "{}",
        stderr(&bad_target)
    );
}

#[test]
fn resolve_usage_and_help_are_exact() {
    let fixture = fixture("usage", &manifest("examples.meaning = \"^1.0.0\"\n", None));
    for (arguments, fragment) in [
        (
            &["resolve", "semaprax.toml", "extra.toml"][..],
            "at most one manifest path",
        ),
        (
            &["resolve", "semaprax.toml", "--cache", "cache"],
            "requires `--target",
        ),
        (
            &["resolve", "semaprax.toml", "--target", "native64"],
            "requires `--cache",
        ),
        (
            &[
                "resolve",
                "semaprax.toml",
                "--target",
                "native64",
                "--cache",
                "cache",
                "--nope",
            ],
            "unknown resolve option `--nope`",
        ),
    ] {
        let output = cli(&fixture.root, arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty());
        assert!(
            stderr(&output).contains(fragment),
            "{arguments:?}: {}",
            stderr(&output)
        );
    }
    let help = cli(&fixture.root, &["resolve", "--help"]);
    assert!(help.status.success());
    assert_eq!(
        String::from_utf8(help.stdout).unwrap(),
        "Usage:\n  semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> [--write|--verify] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--max-bytes N]\n  semaprax resolve [<dir>|semaprax.toml] --target <native64|wasm32> --cache <dir> --review <baseline-manifest> --baseline-cache <dir> [--baseline-index <index.json>] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--strict] [--max-bytes N]\n"
    );
}

#[test]
fn write_pins_the_resolution_and_verify_fails_closed_on_cache_drift() {
    let meaning = report("examples/meaning.spx");
    let primary = fixture("pin", &manifest("examples.meaning = \"^1.0.0\"\n", None));
    cache_subject(
        &primary.cache,
        &subject("examples.meaning", "1.0.0", &meaning, &[]),
    );
    let base = [
        "resolve",
        "semaprax.toml",
        "--target",
        "native64",
        "--cache",
        "cache",
    ];

    // Verifying before a pin exists reports the missing file.
    let missing = cli(&primary.root, &[base.as_slice(), &["--verify"]].concat());
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("SPX-J126"),
        "{}",
        stderr(&missing)
    );
    assert!(
        stderr(&missing).contains("is not present"),
        "{}",
        stderr(&missing)
    );

    // --write pins the exact resolver evidence beside the manifest.
    let written = cli(&primary.root, &[base.as_slice(), &["--write"]].concat());
    assert!(written.status.success(), "{}", stderr(&written));
    assert_eq!(
        stdout(&written),
        "wrote semaprax.resolution-native64.json for consumer (native64)\n"
    );
    let pinned = primary.root.join("semaprax.resolution-native64.json");
    let stored = std::fs::read_to_string(&pinned).unwrap();
    let printed = String::from_utf8(cli(&primary.root, &base).stdout).unwrap();
    assert_eq!(
        stored,
        printed.strip_suffix('\n').unwrap(),
        "the pin is exactly the printed evidence without the trailing newline"
    );
    assert!(std::fs::read_dir(primary.root.path())
        .unwrap()
        .all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("staging")));

    // --verify against the unchanged cache passes.
    let verified = cli(&primary.root, &[base.as_slice(), &["--verify"]].concat());
    assert!(verified.status.success(), "{}", stderr(&verified));
    assert_eq!(
        stdout(&verified),
        "verified semaprax.resolution-native64.json for consumer (native64)\n"
    );

    // Adding a higher version to the cache changes the selection, so the pin is
    // now stale and --verify fails closed without rewriting it.
    cache_subject(
        &primary.cache,
        &subject("examples.meaning", "1.1.0", &meaning, &[]),
    );
    let stale = cli(&primary.root, &[base.as_slice(), &["--verify"]].concat());
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("is stale"), "{}", stderr(&stale));
    assert_eq!(
        std::fs::read_to_string(&pinned).unwrap(),
        stored,
        "--verify never rewrites"
    );

    // Re-pinning records the new selection, and --verify passes again.
    assert!(
        cli(&primary.root, &[base.as_slice(), &["--write"]].concat())
            .status
            .success()
    );
    assert_ne!(std::fs::read_to_string(&pinned).unwrap(), stored);
    assert!(
        cli(&primary.root, &[base.as_slice(), &["--verify"]].concat())
            .status
            .success()
    );

    // The pin is per target: a wasm32 pin is a distinct file.
    let bounded = fixture(
        "pin-wasm",
        &manifest("examples.meaning = \"^1.0.0\"\n", Some("[\"wasm32\"]")),
    );
    cache_subject(
        &bounded.cache,
        &subject("examples.meaning", "1.0.0", &meaning, &[]),
    );
    assert!(cli(
        &bounded.root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            "wasm32",
            "--cache",
            "cache",
            "--write"
        ]
    )
    .status
    .success());
    assert!(bounded
        .root
        .join("semaprax.resolution-wasm32.json")
        .is_file());
    assert!(!bounded
        .root
        .join("semaprax.resolution-native64.json")
        .exists());
}

const MEANING: &str = "examples.meaning";
const CALC: &str = "examples.calculator";
const PIN: &str = "semaprax.resolution-native64.json";

fn pin(f: &Fixture) -> Vec<u8> {
    let output = cli(
        &f.root,
        &[
            "resolve", ".", "--target", "native64", "--cache", "cache", "--write",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    std::fs::read(f.root.join(PIN)).unwrap()
}

fn review(f: &Fixture, candidate: &str, cache: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "resolve",
        candidate,
        "--target",
        "native64",
        "--cache",
        cache,
        "--review",
        "semaprax.toml",
        "--baseline-cache",
        "cache",
    ];
    args.extend_from_slice(extra);
    cli(&f.root, &args)
}

fn review_json(out: &Output, code: i32) -> Value {
    assert_eq!(out.status.code(), Some(code), "{}", stderr(out));
    assert!(out.stderr.is_empty(), "{}", stderr(out));
    assert!(out.stdout.ends_with(b"\n"));
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["schema"], "semaprax.resolution-review.v1");
    assert_eq!(data["authority"], "none");
    assert_eq!(data["target"], "native64");
    data
}

#[test]
fn review_replays_baseline_and_distinguishes_catalog_only_changes_without_repinning() {
    let f = fixture(
        "catalog-review",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    let report = report("examples/meaning.spx");
    let selected = subject(MEANING, "1.1.0", &report, &[]);
    cache_subject(&f.cache, &selected);
    let bytes = pin(&f);
    let same = review_json(&review(&f, ".", "cache", &["--strict"]), 0);
    assert_eq!(same["status"], "unchanged");
    assert_eq!(same["before"], same["after"]);
    let old: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(same["before"]["resolution"], old["digest"]);
    assert_eq!(same["before"]["lock"], old["payload"]["lock_digest"]);
    let next = f.root.join("next");
    std::fs::create_dir(&next).unwrap();
    let unused = subject(MEANING, "1.0.0", &report, &[]);
    cache_subject(&next, &unused);
    cache_subject(&next, &selected);
    let first = review(&f, ".", "next", &["--strict"]);
    let data = review_json(&first, 0);
    assert_eq!(data["status"], "catalog_only");
    assert_eq!(data["before"], same["before"]);
    assert_ne!(data["before"]["catalog"], data["after"]["catalog"]);
    assert_ne!(data["before"]["resolution"], data["after"]["resolution"]);
    assert_eq!(data["before"]["lock"], data["after"]["lock"]);
    for key in ["roots", "edges", "selections"] {
        assert_eq!(data[key], serde_json::json!([]));
    }
    assert!(first.stdout.len() < bytes.len());
    let reverse = f.root.join("reverse");
    std::fs::create_dir(&reverse).unwrap();
    cache_subject(&reverse, &selected);
    cache_subject(&reverse, &unused);
    let again = review(&f, ".", "reverse", &[]);
    review_json(&again, 0);
    assert_eq!(first.stdout, again.stdout);
    let stale = cli(
        &f.root,
        &[
            "resolve", ".", "--target", "native64", "--cache", "next", "--verify",
        ],
    );
    assert_eq!(stale.status.code(), Some(1));
    assert!(stderr(&stale).contains("is stale"));
    assert_eq!(std::fs::read(f.root.join(PIN)).unwrap(), bytes);
}

#[test]
fn review_numeric_upgrade_tracks_each_root_and_edge_in_both_graphs() {
    let f = fixture(
        "upgrade-review",
        &manifest(
            "examples.calculator = \"^2.0.0\"\nexamples.meaning = \"^1.0.0\"\n",
            None,
        ),
    );
    let root = subject(
        MEANING,
        "1.0.0",
        &report("examples/meaning.spx"),
        &[(CALC, "^2.0.0")],
    );
    let calc = report("examples/calculator.spx");
    let lower = subject(CALC, "2.9.0", &calc, &[]);
    let higher = subject(CALC, "2.10.0", &calc, &[]);
    cache_subject(&f.cache, &root);
    cache_subject(&f.cache, &lower);
    let bytes = pin(&f);
    let next = f.root.join("next");
    std::fs::create_dir(&next).unwrap();
    cache_subject(&next, &root);
    cache_subject(&next, &lower);
    cache_subject(&next, &higher);
    let output = review(&f, ".", "next", &["--strict"]);
    let data = review_json(&output, 3);
    assert_eq!(data["status"], "changed");
    let normal = review(&f, ".", "next", &[]);
    review_json(&normal, 0);
    assert_eq!(output.stdout, normal.stdout);
    assert_eq!(data["selections"].as_array().unwrap().len(), 1);
    let change = &data["selections"][0];
    assert_eq!(change["package"], CALC);
    assert_eq!(change["change"], "upgrade");
    for (side, version) in [("before", "2.9.0"), ("after", "2.10.0")] {
        assert_eq!(
            change[side]["paths"],
            serde_json::json!([[CALC], [MEANING, CALC]])
        );
        assert_eq!(change[side]["version"], version);
        assert_eq!(data["edges"][0][side]["selected_version"], version);
        assert_eq!(data["edges"][0][side]["range"], "^2.0.0");
    }
    assert_eq!(data["edges"][0]["dependent"], MEANING);
    assert_eq!(data["edges"][0]["dependency"], CALC);
    assert_eq!(std::fs::read(f.root.join(PIN)).unwrap(), bytes);
    cache_subject(&f.cache, &higher);
    pin(&f);
    std::fs::remove_file(next.join(format!("{}.json", digest_hex(&higher)))).unwrap();
    let reversed = review_json(&review(&f, ".", "next", &["--strict"]), 3);
    assert_eq!(reversed["selections"][0]["change"], "downgrade");
    assert_eq!(reversed["before"], data["after"]);
    assert_eq!(reversed["after"], data["before"]);
}

#[test]
fn review_replacement_addition_and_removal_preserve_each_side_of_the_graph() {
    let f = fixture(
        "replace-review",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    let meaning = report("examples/meaning.spx");
    let single = subject(MEANING, "1.0.0", &meaning, &[]);
    let linked = subject(MEANING, "1.0.0", &meaning, &[(CALC, "^2.0.0")]);
    let dependency = subject(CALC, "2.1.0", &report("examples/calculator.spx"), &[]);
    cache_subject(&f.cache, &single);
    pin(&f);
    let next = f.root.join("next");
    std::fs::create_dir(&next).unwrap();
    cache_subject(&next, &linked);
    cache_subject(&next, &dependency);
    let data = review_json(&review(&f, ".", "next", &["--strict"]), 3);
    assert_eq!(data["selections"][0]["change"], "added");
    assert!(data["selections"][0]["before"].is_null());
    assert_eq!(
        data["selections"][0]["after"]["paths"],
        serde_json::json!([[MEANING, CALC]])
    );
    assert_eq!(data["selections"][1]["change"], "replaced");
    assert_eq!(
        data["selections"][1]["before"]["subject"],
        format!("sha256:{}", digest_hex(&single))
    );
    assert_eq!(
        data["selections"][1]["after"]["subject"],
        format!("sha256:{}", digest_hex(&linked))
    );
    assert!(data["edges"][0]["before"].is_null());
    assert_eq!(data["edges"][0]["after"]["dependent_version"], "1.0.0");
    std::fs::rename(&f.cache, f.root.join("old")).unwrap();
    std::fs::rename(next, &f.cache).unwrap();
    pin(&f);
    let reverse = review_json(&review(&f, ".", "old", &["--strict"]), 3);
    assert_eq!(reverse["selections"][0]["change"], "removed");
    assert_eq!(
        reverse["selections"][0]["before"],
        data["selections"][0]["after"]
    );
    assert!(reverse["selections"][0]["after"].is_null());
    assert!(reverse["edges"][0]["after"].is_null());
}

#[test]
fn review_root_range_and_policy_changes_are_substantive_even_with_an_identical_lock() {
    let source = manifest("examples.meaning = \"^1.0.0\"\n", None);
    let f = fixture("range-review", &source);
    cache_subject(
        &f.cache,
        &subject(MEANING, "1.0.0", &report("examples/meaning.spx"), &[]),
    );
    pin(&f);
    let change = f.root.join("candidate.toml");
    std::fs::write(&change, source.replace("^1.0.0", "~1.0.0")).unwrap();
    let data = review_json(&review(&f, "candidate.toml", "cache", &["--strict"]), 3);
    assert_eq!(data["before"]["lock"], data["after"]["lock"]);
    assert_eq!(
        data["roots"],
        serde_json::json!([{"package":MEANING,"before":"^1.0.0","after":"~1.0.0"}])
    );
    assert_eq!(data["selections"], serde_json::json!([]));
    let command = source.replace(
        "version = \"0.1.0\"",
        "version = \"0.1.0\"\nprofile = \"useful-data-command.v1\"",
    );
    std::fs::write(change, command.replace("[dependencies]", "[command]\nfunction = \"calculator.add\"\n\n[capabilities]\nrequired = [\"process.stdout.write\"]\n\n[dependencies]")).unwrap();
    let policy = review_json(&review(&f, "candidate.toml", "cache", &["--strict"]), 3);
    assert_eq!(
        policy["allowed_capabilities"],
        serde_json::json!({"before":[],"after":["process.stdout.write"]})
    );
    assert_eq!(policy["before"]["lock"], policy["after"]["lock"]);
    assert_eq!(policy["roots"], serde_json::json!([]));
}

#[test]
fn review_rejects_missing_malformed_or_stale_pins_before_opening_candidate_inputs() {
    let f = fixture(
        "stale-review",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    let meaning = report("examples/meaning.spx");
    cache_subject(&f.cache, &subject(MEANING, "1.0.0", &meaning, &[]));
    let reject = |fragment: &str| {
        let out = review(&f, "missing.toml", "missing-cache", &[]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(stderr(&out).contains("SPX-J126"), "{}", stderr(&out));
        assert!(stderr(&out).contains(fragment), "{}", stderr(&out));
    };
    reject("is not present");
    let bytes = pin(&f);
    let path = f.root.join(PIN);
    for invalid in [b"{}".to_vec(), [bytes.as_slice(), b"\n"].concat()] {
        std::fs::write(&path, &invalid).unwrap();
        reject("stale or malformed");
        assert_eq!(std::fs::read(&path).unwrap(), invalid);
    }
    std::fs::write(&path, &bytes).unwrap();
    cache_subject(&f.cache, &subject(MEANING, "1.1.0", &meaning, &[]));
    reject("stale or malformed");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn review_refuses_ambiguous_options_and_invalid_candidate_without_writes() {
    let f = fixture(
        "flags-review",
        &manifest("examples.meaning = \"^1.0.0\"\n", None),
    );
    cache_subject(
        &f.cache,
        &subject(MEANING, "1.0.0", &report("examples/meaning.spx"), &[]),
    );
    for args in [
        &["--write"][..],
        &["--verify"],
        &["--strict", "--strict"],
        &["--target", "wasm32"],
        &["--review", "."],
        &["--baseline-cache", "other"],
        &["--max-bytes", "9999", "--max-bytes", "9000"],
    ] {
        let out = review(&f, ".", "cache", args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
    }
    for args in [
        &["resolve", "--strict"][..],
        &["resolve", "--review", "."],
        &["resolve", "--baseline-cache", "cache"],
        &[
            "resolve",
            "--review",
            "--write",
            "--baseline-cache",
            "cache",
        ],
    ] {
        let out = cli(&f.root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
    }
    assert!(!f.root.join(PIN).exists());
    let bytes = pin(&f);
    let out = review(&f, ".", "missing-cache", &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("SPX-J126"));
    assert_eq!(std::fs::read(f.root.join(PIN)).unwrap(), bytes);
}
