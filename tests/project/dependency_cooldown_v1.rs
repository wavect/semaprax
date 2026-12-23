//! Dependency Cooldown v1: `[dependency-policy]` refuses a selected version
//! that is younger than the manifest allows on an explicit day.

use crate::cli_fixture::cli;
use crate::dependency_fixture::{digest_hex, report, subject};
use crate::standalone_cli::stdout;
use semaprax::package_registry::publication_index::{parse_index, Date};
use semaprax::package_registry::wire::render_registry_document;
use semaprax::package_registry::{PublicationStatus, PublishedEntry, RegistrySignature};
use semaprax::project::ProjectManifest;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Output;

const PIN: &str = "semaprax.resolution-native64.json";
const LOCAL: [&str; 6] = [
    "resolve",
    "semaprax.toml",
    "--target",
    "native64",
    "--cache",
    "cache",
];

/// A manifest that needs `examples.meaning`, with these policy lines.
fn manifest(policy: &str) -> String {
    let mut text = String::from(
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"calculator.add\"]\n\n[dependencies]\nexamples.meaning = \"^1.0.0\"\n",
    );
    if !policy.is_empty() {
        text.push_str(&format!("\n[dependency-policy]\n{policy}"));
    }
    text
}

struct Fixture {
    root: crate::temp_dir::TempDir,
}

/// `examples.meaning@1.1.0` needs `examples.calculator@2.0.0`; both are in the
/// cache and in `registry.json`.
fn fixture(label: &str, policy: &str) -> Fixture {
    let root = crate::cli_fixture::consumer(label, &manifest(policy));
    let subjects = [
        subject(
            "examples.meaning",
            "1.1.0",
            &report("examples/meaning.spx"),
            &[("examples.calculator", "^2.0.0")],
        ),
        subject(
            "examples.calculator",
            "2.0.0",
            &report("examples/calculator.spx"),
            &[],
        ),
    ];
    std::fs::create_dir(root.join("cache")).unwrap();
    let entries = subjects.map(|subject| {
        let file = format!("cache/{}.json", digest_hex(&subject));
        std::fs::write(root.join(file), &subject).unwrap();
        published(subject)
    });
    write(&root, "registry.json", &render_registry_document(&entries));
    Fixture { root }
}

/// The registry entry for one subject.
fn published(subject: String) -> PublishedEntry {
    let fields: Value = serde_json::from_str(&subject).unwrap();
    let coordinate = &fields["payload"];
    PublishedEntry {
        package: coordinate["package"].as_str().unwrap().to_owned(),
        version: coordinate["version"].as_str().unwrap().to_owned(),
        content_digest: semaprax::audit_capsule::sha256_digest(subject.as_bytes()),
        api_digest: semaprax::audit_capsule::sha256_digest(b"api"),
        license: "Apache-2.0".into(),
        provenance_digest: None,
        signature: RegistrySignature {
            algorithm: "ed25519".into(),
            identity: "signer".into(),
            signature: "unverified".into(),
        },
        status: PublicationStatus::Active,
        subject_bytes: subject,
    }
}

fn write(root: &Path, name: &str, text: &str) {
    std::fs::write(root.join(name), text).unwrap();
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

impl Fixture {
    /// Write `index.json` with these `package@version=date` rows.
    fn index(&self, rows: &[&str]) {
        let mut arguments = vec!["registry", "index", "registry.json"];
        for row in rows {
            arguments.extend(["--published", row]);
        }
        let output = cli(&self.root, &arguments);
        assert!(output.status.success(), "{}", stderr(&output));
        write(&self.root, "index.json", stdout(&output));
    }

    fn resolve(&self, extra: &[&str]) -> Output {
        cli(&self.root, &[&LOCAL, extra].concat())
    }

    fn on(&self, day: &str) -> Output {
        self.resolve(&["--index", "index.json", "--as-of", day])
    }

    fn accepted(&self, day: &str) -> Value {
        let output = self.on(day);
        assert!(output.status.success(), "{day}: {}", stderr(&output));
        serde_json::from_str(stdout(&output)).unwrap()
    }

    fn refused(&self, day: &str, fragments: &[&str]) {
        refuses(&self.on(day), fragments);
    }
}

fn refuses(output: &Output, fragments: &[&str]) {
    let text = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(output.stdout.is_empty());
    for fragment in fragments {
        assert!(text.contains(fragment), "missing `{fragment}` in {text}");
    }
}

const OLD_CALCULATOR: &str = "examples.calculator@2.0.0=2025-06-01";

#[test]
fn a_version_is_accepted_on_the_day_it_reaches_the_minimum_age() {
    let f = fixture("cooldown-boundary", "minimum-age-days = 7\n");
    // Seven days across a leap day.
    f.index(&["examples.meaning@1.1.0=2028-02-25", OLD_CALCULATOR]);
    f.refused(
        "2028-03-02",
        &[
            "SPX-J129",
            "semaprax.toml:19:1",
            "dependency `examples.meaning@1.1.0` was published on 2028-02-25 and is 6 days old on 2028-03-02, younger than `minimum-age-days = 7`",
            "wait 1 more day,",
            "`allow-young = [\"examples.meaning@1.1.0: <reason>\"]`",
        ],
    );
    let document = f.accepted("2028-03-03");
    assert_eq!(
        document["schema"],
        "semaprax.dependency-cooldown-resolution.v1"
    );
    let payload = &document["payload"];
    assert_eq!(payload["as_of"], "2028-03-03");
    assert_eq!(
        payload["policy"],
        json!({"minimum_age_days": 7, "allow_young": []})
    );
    let ages = payload["selected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["package"].as_str().unwrap(), &row["age_days"]))
        .collect::<Vec<_>>();
    assert_eq!(
        ages,
        [
            ("examples.calculator", &json!(1006)),
            ("examples.meaning", &json!(7))
        ]
    );
    assert_eq!(f.on("2028-03-03").stdout, f.on("2028-03-03").stdout);
}

#[test]
fn every_young_package_is_reported_and_a_later_publication_is_refused() {
    let f = fixture("cooldown-transitive", "minimum-age-days = 30\n");
    f.index(&[
        "examples.meaning@1.1.0=2026-01-31",
        "examples.calculator@2.0.0=2026-02-01",
    ]);
    f.refused(
        "2026-02-01",
        &[
            "`examples.meaning@1.1.0` was published on 2026-01-31 and is 1 day old",
            "`examples.calculator@2.0.0` was published on 2026-02-01 and is 0 days old",
        ],
    );
    f.refused(
        "2026-01-31",
        &["`examples.calculator@2.0.0` was published on 2026-02-01, after the as-of date 2026-01-31"],
    );
}

#[test]
fn an_exception_needs_a_reason_and_covers_one_version() {
    let young = "examples.meaning@1.1.0=2026-02-01";
    let policy = |entry: &str| format!("minimum-age-days = 7\nallow-young = [\"{entry}\"]\n");
    let f = fixture(
        "cooldown-exception",
        &policy("examples.meaning@1.1.0: fixes a crash, reviewed by us"),
    );
    f.index(&[young, OLD_CALCULATOR]);
    let document = f.accepted("2026-02-02");
    let row = &document["payload"]["selected"][1];
    assert_eq!(row["package"], "examples.meaning");
    assert_eq!(row["age_days"], 1);
    assert_eq!(row["allowed_young"], "fixes a crash, reviewed by us");
    assert_eq!(
        document["payload"]["selected"][0]["allowed_young"],
        Value::Null
    );

    write(
        &f.root,
        "semaprax.toml",
        &manifest(&policy("examples.meaning@1.0.9: fixes a crash")),
    );
    f.refused("2026-02-02", &["SPX-J129", "`examples.meaning@1.1.0`"]);

    for entry in ["examples.meaning@1.1.0", "examples.meaning@1.1.0: "] {
        write(&f.root, "semaprax.toml", &manifest(&policy(entry)));
        f.refused(
            "2026-02-02",
            &[
                "SPX-J100",
                &format!(
                    "entry `{entry}` gives no reason; write `\"<package>@<x.y.z>: <reason>\"`"
                ),
            ],
        );
    }
}

#[test]
fn a_missing_date_is_refused_even_with_an_exception() {
    let f = fixture(
        "cooldown-missing",
        "minimum-age-days = 7\nallow-young = [\"examples.meaning@1.1.0: reviewed\"]\n",
    );
    f.index(&[OLD_CALCULATOR]);
    f.refused(
        "2026-02-02",
        &[
            "SPX-J129",
            "dependency `examples.meaning@1.1.0` has no publication date in the index, and `minimum-age-days = 7` needs one",
        ],
    );
    refuses(
        &f.resolve(&["--as-of", "2026-02-02"]),
        &["SPX-J129", "needs a publication index", "registry index"],
    );
    refuses(
        &f.resolve(&["--index", "index.json"]),
        &["SPX-J129", "needs an as-of date, because no clock is read"],
    );
}

#[test]
fn a_changed_date_or_other_bytes_do_not_replay_the_index() {
    let f = fixture("cooldown-tampered", "minimum-age-days = 7\n");
    f.index(&["examples.meaning@1.1.0=2026-02-01", OLD_CALCULATOR]);
    let text = std::fs::read_to_string(f.root.join("index.json")).unwrap();
    parse_index(&text).unwrap();
    write(
        &f.root,
        "index.json",
        &text.replace("2026-02-01", "2025-02-01"),
    );
    f.refused("2026-02-02", &["SPX-PKR608", "does not match its content"]);

    // An index whose own digest is right, but which dates other bytes.
    let registry = std::fs::read_to_string(f.root.join("registry.json")).unwrap();
    let mut other: Value = serde_json::from_str(&registry).unwrap();
    let row = other["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["package"] == "examples.meaning")
        .unwrap();
    let bytes = subject(
        "examples.meaning",
        "1.1.0",
        &report("examples/meaning.spx"),
        &[],
    );
    row["content_digest"] = json!(semaprax::audit_capsule::sha256_digest(bytes.as_bytes()));
    row["subject_bytes"] = json!(bytes);
    write(&f.root, "registry.json", &other.to_string());
    f.index(&["examples.meaning@1.1.0=2025-02-01", OLD_CALCULATOR]);
    f.refused(
        "2026-02-02",
        &[
            "SPX-J129",
            "dependency `examples.meaning@1.1.0` in the cache has the content digest",
        ],
    );
}

#[test]
fn a_pin_replays_with_its_recorded_day() {
    let f = fixture("cooldown-replay", "minimum-age-days = 7\n");
    f.index(&["examples.meaning@1.1.0=2026-02-01", OLD_CALCULATOR]);
    let index = ["--index", "index.json"];
    let written = f.resolve(&[&index[..], &["--as-of", "2026-02-08", "--write"]].concat());
    assert!(written.status.success(), "{}", stderr(&written));
    let pin = std::fs::read(f.root.join(PIN)).unwrap();
    let printed = f.on("2026-02-08").stdout;
    assert_eq!(pin, printed[..printed.len() - 1]);
    let replayed = f.resolve(&[&index[..], &["--verify"]].concat());
    assert!(replayed.status.success(), "{}", stderr(&replayed));

    let other_day = f.resolve(&[&index[..], &["--as-of", "2026-02-09", "--verify"]].concat());
    refuses(
        &other_day,
        &[
            "SPX-J126",
            "is stale: the cache, policy, index and as-of date",
        ],
    );
    write(
        &f.root,
        "semaprax.toml",
        &manifest("minimum-age-days = 6\n"),
    );
    refuses(
        &f.resolve(&[&index[..], &["--verify"]].concat()),
        &["SPX-J126", "is stale"],
    );

    // A pin from before the policy records no day.
    write(&f.root, "semaprax.toml", &manifest(""));
    assert!(f.resolve(&["--write"]).status.success());
    write(
        &f.root,
        "semaprax.toml",
        &manifest("minimum-age-days = 7\n"),
    );
    refuses(
        &f.resolve(&[&index[..], &["--verify"]].concat()),
        &["SPX-J129", "the pinned resolution records none"],
    );
}

#[test]
fn without_a_policy_the_evidence_keeps_its_bytes() {
    let f = fixture("cooldown-none", "");
    f.index(&["examples.meaning@1.1.0=2026-02-01", OLD_CALCULATOR]);
    let plain = f.resolve(&[]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    refuses(
        &f.on("2026-02-08"),
        &["SPX-J129", "need a `[dependency-policy]` table"],
    );
    write(
        &f.root,
        "semaprax.toml",
        &manifest("minimum-age-days = 7\n"),
    );
    let gated = f.on("2026-02-08");
    let evidence = stdout(&plain).trim_end();
    assert!(evidence.starts_with("{\"schema\":\"semaprax.offline-package-resolution-evidence.v2\""));
    assert!(stdout(&gated).contains(&format!("\"resolution\":{evidence}}}")));
    let bad_day = f.on("2026-02-30");
    assert_eq!(bad_day.status.code(), Some(2));
    assert!(stderr(&bad_day).contains("`--as-of` requires a day written `YYYY-MM-DD`"));
}

#[test]
fn review_replays_the_baseline_day_and_reports_a_weaker_policy() {
    let f = fixture("cooldown-review", "minimum-age-days = 7\n");
    f.index(&["examples.meaning@1.1.0=2026-02-01", OLD_CALCULATOR]);
    let written = f.resolve(&["--index", "index.json", "--as-of", "2026-02-08", "--write"]);
    assert!(written.status.success(), "{}", stderr(&written));
    std::fs::create_dir(f.root.join("next")).unwrap();
    write(
        &f.root,
        "next/semaprax.toml",
        &manifest("minimum-age-days = 1\n"),
    );
    let review = |candidate: &str, day: &str| {
        cli(
            &f.root,
            &[
                "resolve",
                candidate,
                "--target",
                "native64",
                "--cache",
                "cache",
                "--index",
                "index.json",
                "--as-of",
                day,
                "--review",
                "semaprax.toml",
                "--baseline-cache",
                "cache",
                "--baseline-index",
                "index.json",
                "--strict",
            ],
        )
    };
    let same = review(".", "2026-03-01");
    assert!(same.status.success(), "{}", stderr(&same));
    let same: Value = serde_json::from_str(stdout(&same)).unwrap();
    assert_eq!(same["status"], "unchanged");
    assert_eq!(same.get("dependency_policy"), None);

    let weaker = review("next", "2026-02-02");
    assert_eq!(weaker.status.code(), Some(3), "{}", stderr(&weaker));
    let weaker: Value = serde_json::from_str(stdout(&weaker)).unwrap();
    assert_eq!(weaker["status"], "changed");
    assert_eq!(weaker["dependency_policy"]["before"]["minimum_age_days"], 7);
    assert_eq!(weaker["dependency_policy"]["after"]["minimum_age_days"], 1);
    refuses(&review("next", "2026-02-01"), &["SPX-J129", "0 days old"]);
}

#[test]
fn the_index_command_dates_only_versions_of_the_registry() {
    let f = fixture("cooldown-index", "");
    let index = |rows: &[&str]| {
        cli(
            &f.root,
            &[&["registry", "index", "registry.json"], rows].concat(),
        )
    };
    let row = "examples.meaning@1.1.0=2026-02-01";
    refuses(
        &index(&["--published", "examples.meaning@1.0.0=2026-02-01"]),
        &["SPX-PKR601", "is not in this registry"],
    );
    refuses(
        &index(&["--published", row, "--published", row]),
        &["SPX-PKR601", "more than one publication date"],
    );
    for bad in [
        "examples.meaning@1.1.0=2026-2-1",
        "examples.meaning=2026-02-01",
    ] {
        let output = index(&["--published", bad]);
        assert_eq!(output.status.code(), Some(2));
        assert!(stderr(&output).contains(bad));
    }
    assert_eq!(index(&[]).status.code(), Some(2));
}

#[test]
fn the_policy_table_is_canonical_and_closed() {
    let text = manifest("minimum-age-days = 7\nallow-young = [\"acme.a@1.2.3: one, two\", \"acme.b@1.0.0: three\"]\n");
    let parsed = ProjectManifest::parse(&text).unwrap();
    assert_eq!(parsed.to_canonical_toml(), text);
    let policy = parsed.dependency_policy().unwrap();
    assert_eq!(policy.minimum_age_days(), 7);
    assert_eq!(policy.exception("acme.a", "1.2.3"), Some("one, two"));
    assert_eq!(policy.exception("acme.a", "1.2.4"), None);
    // `semaprax add` keeps the policy.
    let added = parsed.with_dependency("zeta", "=1.0.0").unwrap();
    assert!(added.contains("zeta = \"=1.0.0\"\n\n[dependency-policy]\nminimum-age-days = 7\n"));

    let without_dependencies = manifest("minimum-age-days = 7\n")
        .replace("[dependencies]\nexamples.meaning = \"^1.0.0\"\n\n", "");
    for (text, code, fragment) in [
        (
            manifest("minimum-age-days = 0\n"),
            "SPX-J100",
            "from 1 to 3650",
        ),
        (
            manifest("minimum-age-days = 07\n"),
            "SPX-J100",
            "from 1 to 3650",
        ),
        (
            manifest("minimum-age-days = \"7\"\n"),
            "SPX-J100",
            "not canonical",
        ),
        (
            manifest("allow-young = [\"a@1.0.0: b\"]\n"),
            "SPX-J100",
            "requires `minimum-age-days`",
        ),
        (
            manifest("minimum-age-days = 7\nallow-young = [\"a: b\"]\n"),
            "SPX-J100",
            "names no version",
        ),
        (
            manifest("minimum-age-days = 7\nallow-young = [\"a@^1.0.0: b\"]\n"),
            "SPX-J100",
            "one exact version",
        ),
        (
            manifest("minimum-age-days = 7\nallow-young = [\"b@1.0.0: x\", \"a@1.0.0: x\"]\n"),
            "SPX-J100",
            "byte-sorted",
        ),
        (
            manifest("minimum-age-days = 7\nmaximum-age-days = \"9\"\n"),
            "SPX-J120",
            "does not admit key `maximum-age-days`",
        ),
        (
            without_dependencies,
            "SPX-J100",
            "requires a `[dependencies]` table",
        ),
    ] {
        let errors = ProjectManifest::parse(&text).unwrap_err();
        assert_eq!(errors[0].code, code, "{text}");
        assert!(errors[0].message.contains(fragment), "{errors:?}");
    }
}

#[test]
fn dates_follow_the_calendar() {
    let day = |text: &str| Date::parse(text).unwrap();
    assert_eq!(day("1970-01-01").day_number(), 0);
    assert_eq!(day("2000-03-01").day_number(), 11_017);
    assert_eq!(day("2024-03-01").days_since(day("2024-02-28")), 2);
    assert_eq!(day("2100-03-01").days_since(day("2100-02-28")), 1);
    assert_eq!(day("2026-01-01").days_since(day("2025-12-31")), 1);
    assert_eq!(day("9999-12-31").to_string(), "9999-12-31");
    for text in [
        "2025-02-29",
        "2100-02-29",
        "2026-04-31",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
        "1969-12-31",
        "2026-1-01",
        "+026-01-01",
        "2026/01/01",
        "2026-01-01T",
    ] {
        assert_eq!(Date::parse(text), None, "{text}");
    }
}

/// A Project that builds with `acme.math@1.0.0` from `[dependency-sources]`.
/// `targets` is the table to append, if any.
fn vendored(label: &str, targets: &str) -> crate::image_project::ProjectFixture {
    let manifest = format!("schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"consumer.answer\"]\n\n[dependencies]\nacme.math = \"^1.0.0\"\nstd.text = \"^0.1.0\"\n\n[dependency-policy]\nminimum-age-days = 7\n\n[dependency-sources]\nacme.math = \"vendor/acme-math.subject.json\"\n{targets}");
    let fixture = crate::dependency_fixture::project(
        label,
        "acme.math",
        "vendor/acme-math.subject.json",
        "module acme.math;\n@id(\"acme.math.double\")\nfn double(n: i64) -> i64 { n + n }\n@id(\"acme.math.main\")\nfn main() -> i64 { double(1) }\n",
        &manifest,
        &[
            ("src/app.spx", "module consumer.app;\nuse function @id(\"acme.math.double\") from acme.math as double;\n@id(\"consumer.answer\")\nfn answer() -> i64 { double(21) }\n@id(\"consumer.main\")\nfn main() -> i64 { answer() }\n"),
            ("src/tests.spx", "module consumer.tests;\n@id(\"consumer.tests.main\")\nfn main() -> i64 { 0 }\n"),
        ],
    );
    let root = fixture.path();
    let subject = std::fs::read_to_string(root.join("vendor/acme-math.subject.json")).unwrap();
    std::fs::create_dir(root.join("cache")).unwrap();
    write(
        root,
        &format!("cache/{}.json", digest_hex(&subject)),
        &subject,
    );
    write(
        root,
        "registry.json",
        &render_registry_document(&[published(subject)]),
    );
    let index = cli(
        root,
        &[
            "registry",
            "index",
            "registry.json",
            "--published",
            "acme.math@1.0.0=2026-02-01",
        ],
    );
    assert!(index.status.success(), "{}", stderr(&index));
    write(root, "index.json", stdout(&index));
    fixture
}

const NATIVE: &str = "\n[targets]\nmatrix = [\"native64\"]\n";

fn write_pin(root: &Path, target: &str, day: &str) {
    let output = cli(
        root,
        &[
            "resolve",
            "semaprax.toml",
            "--target",
            target,
            "--cache",
            "cache",
            "--index",
            "index.json",
            "--as-of",
            day,
            "--write",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
}

fn replace(root: &Path, name: &str, from: &str, to: &str) {
    let text = std::fs::read_to_string(root.join(name)).unwrap();
    assert!(text.contains(from), "{name} has no `{from}`");
    write(root, name, &text.replace(from, to));
}

#[test]
fn a_project_with_a_policy_needs_its_pin_on_every_route() {
    let fixture = vendored("cooldown-project", NATIVE);
    let root = fixture.path();
    let routes: [&[&str]; 5] = [
        &["check", "semaprax.toml"],
        &["run", "semaprax.toml"],
        &["test", "semaprax.toml"],
        &["build", "semaprax.toml", "--target", "native", "-o", "app"],
        &["lock", "semaprax.toml"],
    ];
    for route in routes {
        refuses(
            &cli(root, route),
            &[
                "SPX-J129",
                "semaprax.toml:20:1",
                "`minimum-age-days = 7` needs a matching `semaprax.resolution-native64.json`: it is not beside the manifest",
                "run `semaprax resolve semaprax.toml --target native64 --cache <dir> --index <index.json> --as-of <YYYY-MM-DD> --write`",
            ],
        );
    }
    write_pin(root, "native64", "2026-02-08");
    for route in routes {
        let output = cli(root, route);
        assert!(output.status.success(), "{route:?}: {}", stderr(&output));
    }
    // No build input names a day, so the answer stays the same later.
    assert!(stdout(&cli(root, &["run", "semaprax.toml"])).starts_with("42\n"));
}

#[test]
fn a_pin_for_another_policy_or_changed_bytes_does_not_count() {
    let fixture = vendored("cooldown-project-policy", NATIVE);
    let root = fixture.path();
    write_pin(root, "native64", "2026-03-10");
    let check = |fragment: &str| {
        refuses(
            &cli(root, &["check", "semaprax.toml"]),
            &["SPX-J129", fragment],
        );
    };
    replace(
        root,
        "semaprax.toml",
        "minimum-age-days = 7",
        "minimum-age-days = 30",
    );
    check("it records another `[dependency-policy]`");
    replace(
        root,
        "semaprax.toml",
        "minimum-age-days = 30",
        "minimum-age-days = 7\nallow-young = [\"acme.math@1.0.0: reviewed\"]",
    );
    check("it records another `[dependency-policy]`");
    replace(
        root,
        "semaprax.toml",
        "\nallow-young = [\"acme.math@1.0.0: reviewed\"]",
        "",
    );
    assert!(cli(root, &["check", "semaprax.toml"]).status.success());

    let pin = std::fs::read_to_string(root.join(PIN)).unwrap();
    write(root, PIN, &pin.replace("2026-03-10", "2026-03-11"));
    check("it is not an intact resolution with a dependency policy");
    // The evidence alone is a pin from before the policy.
    let document: Value = serde_json::from_str(&pin).unwrap();
    write(root, PIN, &document["payload"]["resolution"].to_string());
    check("it is not an intact resolution with a dependency policy");
}

#[test]
fn a_pin_for_other_locked_versions_does_not_count() {
    let fixture = vendored("cooldown-project-versions", NATIVE);
    let root = fixture.path();
    write_pin(root, "native64", "2026-02-08");
    let vendored = root.join("vendor/acme-math.subject.json");
    let old = std::fs::read_to_string(&vendored).unwrap();
    let new = subject(
        "acme.math",
        "1.1.0",
        &report(root.join("dependency.spx")),
        &[],
    );
    std::fs::write(&vendored, &new).unwrap();
    refuses(
        &cli(root, &["check", "semaprax.toml"]),
        &[
            "SPX-J129",
            "it does not record `acme.math@1.1.0` with the bytes in `[dependency-sources]`",
        ],
    );
    std::fs::write(&vendored, old).unwrap();
    assert!(cli(root, &["check", "semaprax.toml"]).status.success());
}

#[test]
fn every_target_needs_a_pin_of_the_same_decision() {
    let fixture = vendored("cooldown-project-targets", "");
    let root = fixture.path();
    write_pin(root, "native64", "2026-02-08");
    let check = |fragment: &str| {
        refuses(
            &cli(root, &["check", "semaprax.toml"]),
            &["SPX-J129", "semaprax.resolution-wasm32.json", fragment],
        );
    };
    check("it is not beside the manifest");
    std::fs::copy(root.join(PIN), root.join("semaprax.resolution-wasm32.json")).unwrap();
    check("it was resolved for another target");
    write_pin(root, "wasm32", "2026-02-09");
    check("it has another index or as-of date than the pin of the first target");
    write_pin(root, "wasm32", "2026-02-08");
    let output = cli(root, &["check", "semaprax.toml"]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn a_policy_does_not_apply_to_packages_in_the_compiler() {
    let fixture = vendored("cooldown-project-bundled", NATIVE);
    let root = fixture.path();
    replace(root, "semaprax.toml", "acme.math = \"^1.0.0\"\n", "");
    replace(
        root,
        "semaprax.toml",
        "\n[dependency-sources]\nacme.math = \"vendor/acme-math.subject.json\"\n",
        "",
    );
    write(
        root,
        "src/app.spx",
        "module consumer.app;\n\n@id(\"consumer.answer\")\nfn answer() -> i64\n{\n    42\n}\n\n@id(\"consumer.main\")\nfn main() -> i64\n{\n    answer()\n}\n",
    );
    let output = cli(root, &["check", "semaprax.toml"]);
    assert!(output.status.success(), "{}", stderr(&output));
}
