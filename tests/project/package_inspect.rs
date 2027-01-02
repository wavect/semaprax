//! Offline inspection of an authenticated diamond package closure.
use semaprax::package_lock_v3::{self, Coordinate, DependencyRequirement};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "package-inspect-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join("vendor")).unwrap();
        Self(root)
    }
    fn command(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Output {
        let out = self.command(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn staged(&self, args: &[&str], unavailable: &str) -> Option<Output> {
        if cfg!(any(target_os = "linux", target_vendor = "apple")) {
            return Some(self.ok(args));
        }
        type Inventory = Vec<(PathBuf, Option<Vec<u8>>)>;
        fn inventory(directory: &std::path::Path, files: &mut Inventory) {
            for entry in fs::read_dir(directory).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    files.push((path.clone(), None));
                    inventory(&path, files);
                } else {
                    assert!(kind.is_file(), "{path:?}");
                    files.push((path.clone(), Some(fs::read(path).unwrap())));
                }
            }
        }
        let snapshot = || {
            let mut files = Vec::new();
            inventory(&self.0, &mut files);
            files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            files
        };
        let before = snapshot();
        let out = self.command(args);
        assert!(out.stdout.is_empty() && !out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).trim_end(),
            format!("SPX-J126: {unavailable}. See semaprax help package")
        );
        assert_eq!(snapshot(), before);
        None
    }
    fn subject(&self, package: &str, source: &str, dependencies: &[&str]) {
        self.version(package, source, dependencies, "1.0.0");
    }
    fn version(&self, package: &str, source: &str, dependencies: &[&str], version: &str) {
        let file = self.0.join(format!("{package}.spx"));
        fs::write(&file, source).unwrap();
        let report =
            package_report_v2::generate(&file, &PackageReportV2Options::default()).unwrap();
        let deps: Vec<_> = dependencies
            .iter()
            .map(|name| DependencyRequirement {
                package: (*name).to_owned(),
                range: "^1.0.0".to_owned(),
            })
            .collect();
        let raw = package_lock_v3::create_subject(
            &Coordinate {
                package: package.to_owned(),
                version: version.to_owned(),
            },
            &report,
            &deps,
            &[],
        )
        .unwrap();
        fs::write(self.0.join("vendor").join(format!("{package}.json")), raw).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const BASE: &str = r#"module vendor.base;
@id("vendor.base.identity") fn identity<T>(value: T) -> T { value }
@id("vendor.base.main") fn main() -> i64 { 0 }
"#;
const LEFT: &str = r#"module vendor.left;
@id("vendor.left.step") fn step(x: i64) -> i64
    requires x >= 0
    ensures result == x
{ x }
@id("vendor.left.main") fn main() -> i64 { 0 }
"#;
const RIGHT: &str = r#"module vendor.right;
@id("vendor.right.value") fn value() -> i64 ensures result == 1 { 1 }
@id("vendor.right.main") fn main() -> i64 { 0 }
"#;
const APP: &str = r#"module consumer.app;
use function @id("vendor.base.identity") from vendor.base as identity;
use function @id("vendor.left.step") from vendor.left as approved_step;
use function @id("vendor.right.value") from vendor.right as value;
@id("consumer.main") fn main() -> i64 {
    let x = identity<i64>(41);
    approved_step(x) + value()
}
"#;
const TESTS: &str = "module consumer.tests; @id(\"consumer.tests.main\") fn main() -> i64 { 0 }\n";
const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
vendor.left = "^1.0.0"
vendor.right = "^1.0.0"

[dependency-sources]
vendor.base = "vendor/vendor.base.json"
vendor.left = "vendor/vendor.left.json"
vendor.right = "vendor/vendor.right.json"
"#;

fn text(value: &Value) -> String {
    value.to_string()
}
fn row<'a>(rows: &'a [Value], name: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("missing {name}: {rows:?}"))
}

#[test]
fn inspect_locked_diamond_and_provider_contracts() {
    let fixture = Fixture::new();
    fixture.subject("vendor.base", BASE, &[]);
    fixture.subject("vendor.left", LEFT, &["vendor.base"]);
    fixture.subject("vendor.right", RIGHT, &["vendor.base"]);
    fs::write(fixture.0.join("src/app.spx"), APP).unwrap();
    fs::write(fixture.0.join("src/tests.spx"), TESTS).unwrap();
    fs::write(fixture.0.join("semaprax.toml"), MANIFEST).unwrap();
    fixture.ok(&["fmt", "."]);
    fixture.ok(&["lock", ".", "--write"]);
    fixture.ok(&["lock", ".", "--verify"]);
    let lock = fs::read(fixture.0.join("semaprax.lock")).unwrap();

    let output = fixture.ok(&["package", "inspect", ".", "--json"]).stdout;
    let all: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(all["schema"], "semaprax.package-inspect.v1");
    assert!(all["provider"].is_null());
    let packages = all["packages"].as_array().unwrap();
    assert_eq!(packages.len(), 3);
    for (name, direct, deps) in [
        ("vendor.base", false, vec![]),
        ("vendor.left", true, vec!["vendor.base"]),
        ("vendor.right", true, vec!["vendor.base"]),
    ] {
        let package = row(packages, name);
        assert_eq!(package["version"], "1.0.0");
        assert_eq!(package["direct"], direct);
        assert_eq!(package["requires"], serde_json::json!(deps));
        assert!(package["targets"].is_array());
        assert!(package["capabilities"].is_array());
        assert!(package["aliases"].is_array());
    }
    assert!(text(&row(packages, "vendor.left")["aliases"]).contains("approved_step"));
    let selected: Value = serde_json::from_slice(
        &fixture
            .ok(&[
                "package",
                "inspect",
                ".",
                "--provider",
                "vendor.left",
                "--json",
            ])
            .stdout,
    )
    .unwrap();
    assert_eq!(selected["provider"], "vendor.left");
    let exports = selected["exports"].as_array().unwrap();
    let step = exports
        .iter()
        .find(|row| row["id"] == "vendor.left.step")
        .unwrap();
    assert!(text(&step["signature"]).contains("i64"));
    assert!(text(&step["requires"]).contains("x >= 0"));
    assert!(text(&step["ensures"]).contains("result == x"));
    assert_eq!(step["effects"], serde_json::json!([]));
    let generic: Value = serde_json::from_slice(
        &fixture
            .ok(&[
                "package",
                "inspect",
                ".",
                "--provider",
                "vendor.base",
                "--json",
            ])
            .stdout,
    )
    .unwrap();
    let identity = generic["exports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "vendor.base.identity")
        .unwrap();
    assert!(text(&identity["signature"]).contains("T"));
    let human = fixture.ok(&["package", "inspect", ".", "--provider", "vendor.left"]);
    assert!(String::from_utf8_lossy(&human.stdout).contains("vendor.left.step"));
    for args in [
        &["package", "inspect", ".", "--provider", "missing", "--json"][..],
        &["package", "inspect", ".", "--max-bytes", "8", "--json"][..],
    ] {
        let denied = fixture.command(args);
        assert!(!denied.status.success());
        assert!(denied.stdout.is_empty());
    }
    let exact = output.len().to_string();
    assert_eq!(
        fixture
            .ok(&["package", "inspect", ".", "--json", "--max-bytes", &exact])
            .stdout,
        output
    );
    let short = fixture.command(&[
        "package",
        "inspect",
        ".",
        "--json",
        "--max-bytes",
        &(output.len() - 1).to_string(),
    ]);
    assert!(!short.status.success() && short.stdout.is_empty());
    assert!(String::from_utf8_lossy(&short.stderr).contains("SPX-J126"));
    let path = fixture.0.join("semaprax.lock");
    let base = fixture.0.join("vendor/vendor.base.json");
    let original = fs::read(&base).unwrap();
    // Independently valid, still in range, but not the subject that was locked.
    fixture.version("vendor.base", BASE, &[], "1.0.1");
    let drift = fixture.command(&[
        "package",
        "inspect",
        ".",
        "--provider",
        "vendor.base",
        "--json",
    ]);
    assert!(!drift.status.success() && drift.stdout.is_empty());
    assert_eq!(fs::read(&path).unwrap(), lock);
    fs::write(&base, original).unwrap();
    fs::write(&path, [lock.as_slice(), b" "].concat()).unwrap();
    let stale = fixture.command(&["package", "inspect", ".", "--json"]);
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    assert_ne!(fs::read(&path).unwrap(), lock);
}

#[test]
fn update_locked_diamond_requires_review_and_refuses_conflicts() {
    fn subject(
        f: &Fixture,
        output: &str,
        package: &str,
        version: &str,
        source: &str,
        deps: &[(&str, &str)],
    ) {
        let source_path = f.0.join(format!("{output}.spx"));
        fs::write(&source_path, source).unwrap();
        let report =
            package_report_v2::generate(&source_path, &PackageReportV2Options::default()).unwrap();
        let requirements: Vec<_> = deps
            .iter()
            .map(|(name, range)| DependencyRequirement {
                package: (*name).to_owned(),
                range: (*range).to_owned(),
            })
            .collect();
        let envelope = package_lock_v3::create_subject(
            &Coordinate {
                package: package.to_owned(),
                version: version.to_owned(),
            },
            &report,
            &requirements,
            &[],
        )
        .unwrap();
        fs::write(f.0.join(output), envelope).unwrap();
    }

    let f = Fixture::new();
    f.subject("vendor.base", BASE, &[]);
    f.subject("vendor.left", LEFT, &["vendor.base"]);
    f.subject("vendor.right", RIGHT, &["vendor.base"]);
    fs::write(f.0.join("src/app.spx"), APP).unwrap();
    fs::write(f.0.join("src/tests.spx"), TESTS).unwrap();
    fs::write(f.0.join("semaprax.toml"), MANIFEST).unwrap();
    f.ok(&["fmt", "."]);
    f.ok(&["lock", ".", "--write"]);
    let project = f.0.join("project");
    fs::create_dir(&project).unwrap();
    fs::create_dir(project.join("src")).unwrap();
    fs::create_dir(project.join("vendor")).unwrap();
    let files = [
        "semaprax.toml",
        "semaprax.lock",
        "src/app.spx",
        "src/tests.spx",
        "vendor/vendor.base.json",
        "vendor/vendor.left.json",
        "vendor/vendor.right.json",
    ];
    for path in files {
        fs::copy(f.0.join(path), project.join(path)).unwrap();
    }
    let original: Vec<_> = files
        .iter()
        .map(|path| fs::read(project.join(path)).unwrap())
        .collect();
    subject(
        &f,
        "left11.json",
        "vendor.left",
        "1.1.0",
        LEFT,
        &[("vendor.base", "^1.0.0")],
    );
    subject(
        &f,
        "left12.json",
        "vendor.left",
        "1.2.0",
        LEFT,
        &[("vendor.base", "^2.0.0")],
    );
    subject(&f, "base2.json", "vendor.base", "2.0.0", BASE, &[]);
    let Some(catalog) = f.staged(
        &[
            "package",
            "catalog",
            "--out",
            "catalog",
            "--issued",
            "1000",
            "--expires",
            "2000",
            "vendor/vendor.base.json",
            "vendor/vendor.left.json",
            "vendor/vendor.right.json",
            "left11.json",
            "left12.json",
            "base2.json",
        ],
        "safe staging is unavailable",
    ) else {
        return;
    };
    let catalog: Value = serde_json::from_slice(&catalog.stdout).unwrap();
    let pin = catalog["pin"].as_str().unwrap();
    let args = [
        "package",
        "update",
        "project",
        "vendor.left@1.1.0",
        "--out",
        "candidate",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1500",
    ];
    let plan: Value = serde_json::from_slice(&f.ok(&args).stdout).unwrap();
    let review = plan["review"].as_str().unwrap();
    assert!(review.starts_with("sha256:"));
    assert_eq!(plan["published"], false);
    assert_eq!(plan["before"][1]["version"], "1.0.0");
    assert_eq!(plan["after"][1]["version"], "1.1.0");
    for i in [0, 2] {
        assert_eq!(plan["before"][i], plan["after"][i]);
    }
    assert!(!f.0.join("candidate").exists());
    let stale = f.command(&[
        "package",
        "update",
        "project",
        "vendor.left@1.1.0",
        "--out",
        "candidate",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1500",
        "--approve",
        "sha256:0000000000000000000000000000000000000000000000000000000000000000",
    ]);
    assert!(!stale.status.success());
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("update review differs"));
    assert!(!f.0.join("candidate").exists());
    let conflict = f.command(&[
        "package",
        "update",
        "project",
        "vendor.left@1.2.0",
        "--out",
        "conflict",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1500",
    ]);
    assert!(!conflict.status.success());
    assert!(conflict.stdout.is_empty());
    assert!(!f.0.join("conflict").exists());
    f.ok(&[
        "package",
        "update",
        "project",
        "vendor.left@1.1.0",
        "--out",
        "candidate",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1500",
        "--approve",
        review,
    ]);
    for (path, old) in files.iter().zip(&original) {
        assert_eq!(
            &fs::read(project.join(path)).unwrap(),
            old,
            "original changed: {path}"
        );
    }
    for index in [2, 3, 4, 6] {
        assert_eq!(
            fs::read(f.0.join("candidate").join(files[index])).unwrap(),
            original[index],
            "unrelated input changed: {}",
            files[index]
        );
    }
    fs::remove_dir_all(f.0.join("catalog")).unwrap();
    f.ok(&["lock", "candidate", "--verify"]);
    assert_eq!(f.ok(&["run", "candidate"]).stdout, b"42\n");
}

#[test]
fn update_respects_publication_cooldown_and_writes_target_pins() {
    use semaprax::package_registry::wire::render_registry_document;
    use semaprax::package_registry::{PublicationStatus, PublishedEntry, RegistrySignature};

    let f = Fixture::new();
    f.subject("vendor.right", RIGHT, &[]);
    let subject = fs::read_to_string(f.0.join("vendor/vendor.right.json")).unwrap();
    let entry = PublishedEntry {
        package: "vendor.right".into(),
        version: "1.0.0".into(),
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
    };
    fs::write(
        f.0.join("registry.json"),
        render_registry_document(&[entry]),
    )
    .unwrap();
    let index = f.ok(&[
        "registry",
        "index",
        "registry.json",
        "--published",
        "vendor.right@1.0.0=2026-01-01",
    ]);
    fs::write(f.0.join("index.json"), index.stdout).unwrap();
    let Some(catalog) = f.staged(
        &[
            "package",
            "catalog",
            "--out",
            "catalog",
            "--issued",
            "1767312000",
            "--expires",
            "1767916800",
            "vendor/vendor.right.json",
        ],
        "safe staging is unavailable",
    ) else {
        return;
    };
    let catalog: Value = serde_json::from_slice(&catalog.stdout).unwrap();
    let pin = catalog["pin"].as_str().unwrap();
    let project = f.0.join("policy-project");
    fs::create_dir(&project).unwrap();
    fs::create_dir(project.join("src")).unwrap();
    let manifest = format!(
        "{}\n[dependencies]\nstd.list = \"^0.1.0\"\n\n[dependency-policy]\nminimum-age-days = 7\n",
        MANIFEST.split("\n[dependencies]").next().unwrap()
    );
    fs::write(project.join("semaprax.toml"), manifest).unwrap();
    fs::write(
        project.join("src/app.spx"),
        "module consumer.app; @id(\"consumer.main\") fn main() -> i64 { 0 }\n",
    )
    .unwrap();
    fs::write(project.join("src/tests.spx"), TESTS).unwrap();
    f.ok(&["fmt", "policy-project"]);
    f.ok(&["lock", "policy-project", "--write"]);
    let original_lock = fs::read(project.join("semaprax.lock")).unwrap();
    let young = f.command(&[
        "package",
        "update",
        "policy-project",
        "vendor.right@1.0.0",
        "--out",
        "young",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1767744000",
        "--index",
        "index.json",
    ]);
    assert!(!young.status.success());
    assert!(
        String::from_utf8_lossy(&young.stderr).contains("SPX-J129"),
        "{}",
        String::from_utf8_lossy(&young.stderr)
    );
    assert!(young.stdout.is_empty());
    assert!(!f.0.join("young").exists());
    assert_eq!(
        fs::read(project.join("semaprax.lock")).unwrap(),
        original_lock
    );
    let args = [
        "package",
        "update",
        "policy-project",
        "vendor.right@1.0.0",
        "--out",
        "mature",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1767830400",
        "--index",
        "index.json",
    ];
    let plan: Value = serde_json::from_slice(&f.ok(&args).stdout).unwrap();
    let approval = plan["review"].as_str().unwrap();
    assert!(!f.0.join("mature").exists());
    f.ok(&[
        "package",
        "update",
        "policy-project",
        "vendor.right@1.0.0",
        "--out",
        "mature",
        "--directory",
        "catalog",
        "--pin",
        pin,
        "--at",
        "1767830400",
        "--index",
        "index.json",
        "--approve",
        approval,
    ]);
    for target in ["native64", "wasm32"] {
        let resolution =
            f.0.join("mature")
                .join(format!("semaprax.resolution-{target}.json"));
        assert!(resolution.is_file(), "missing {}", resolution.display());
        let value: Value = serde_json::from_slice(&fs::read(resolution).unwrap()).unwrap();
        assert_eq!(
            value["schema"],
            "semaprax.dependency-cooldown-resolution.v1"
        );
    }
    f.ok(&["lock", "mature", "--verify"]);
    f.ok(&["check", "mature"]);
    assert_eq!(
        fs::read(project.join("semaprax.lock")).unwrap(),
        original_lock
    );
}

#[test]
fn impact_rechecks_transitive_consumers_without_mutation() {
    let f = Fixture::new();
    f.subject("vendor.base", BASE, &[]);
    f.subject("vendor.left", LEFT, &["vendor.base"]);
    f.subject("vendor.right", RIGHT, &["vendor.base"]);
    let app = APP
        .replace(
            "from vendor.base as identity",
            "from vendor.base as copy_value",
        )
        .replace("identity<i64>(41)", "copy_value<i64>(41)");
    fs::write(f.0.join("src/app.spx"), app).unwrap();
    fs::write(f.0.join("src/tests.spx"), TESTS).unwrap();
    fs::write(f.0.join("semaprax.toml"), MANIFEST).unwrap();
    f.ok(&["fmt", "."]);
    f.ok(&["lock", ".", "--write"]);
    let original_base = fs::read(f.0.join("vendor/vendor.base.json")).unwrap();
    fs::write(f.0.join("base.json"), &original_base).unwrap();
    f.version("vendor.base", BASE, &[], "1.0.1");
    fs::copy(
        f.0.join("vendor/vendor.base.json"),
        f.0.join("candidate.json"),
    )
    .unwrap();
    let removed = BASE.replace(
        "@id(\"vendor.base.identity\") fn identity<T>(value: T) -> T { value }\n",
        "",
    );
    f.version("vendor.base", &removed, &[], "1.0.1");
    fs::copy(
        f.0.join("vendor/vendor.base.json"),
        f.0.join("removed.json"),
    )
    .unwrap();
    fs::write(f.0.join("vendor/vendor.base.json"), &original_base).unwrap();

    let other = f.0.join("unaffected");
    fs::create_dir(&other).unwrap();
    fs::create_dir(other.join("src")).unwrap();
    let manifest = MANIFEST.split("\n[dependencies]").next().unwrap();
    fs::write(other.join("semaprax.toml"), manifest).unwrap();
    fs::write(
        other.join("src/app.spx"),
        "module consumer.app; @id(\"consumer.main\") fn main() -> i64 { 0 }\n",
    )
    .unwrap();
    fs::write(other.join("src/tests.spx"), TESTS).unwrap();
    f.ok(&["fmt", "unaffected"]);
    f.ok(&["lock", "unaffected", "--write"]);
    fs::create_dir(f.0.join("scratch")).unwrap();
    let held = [
        "semaprax.toml",
        "semaprax.lock",
        "src/app.spx",
        "src/tests.spx",
        "vendor/vendor.base.json",
        "vendor/vendor.left.json",
        "vendor/vendor.right.json",
        "base.json",
        "candidate.json",
        "removed.json",
        "unaffected/semaprax.toml",
        "unaffected/semaprax.lock",
        "unaffected/src/app.spx",
        "unaffected/src/tests.spx",
    ];
    let saved: Vec<_> = held
        .iter()
        .map(|p| fs::read(f.0.join(p)).unwrap())
        .collect();
    let invoke = |candidate: &str| {
        f.command(&[
            "package",
            "impact",
            "base.json",
            candidate,
            "--scratch",
            "scratch",
            ".",
            "unaffected",
        ])
    };
    let Some(exact) = f.staged(
        &[
            "package",
            "impact",
            "base.json",
            "candidate.json",
            "--scratch",
            "scratch",
            ".",
            "unaffected",
        ],
        "safe input reading is unavailable",
    ) else {
        return;
    };
    let report: Value = serde_json::from_slice(&exact.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.package-impact.v1");
    assert_eq!(report["provider"], "vendor.base");
    assert!(report.get("interface").is_some());
    let consumers = report["consumers"].as_array().unwrap();
    assert_eq!(consumers.len(), 2);
    assert_eq!(consumers[0]["status"], "accepted");
    assert_eq!(consumers[0]["direct"], false);
    assert!(consumers[0]["lock_digest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    let sites = consumers[0]["sites"].as_array().unwrap();
    assert!(sites.iter().any(|site| site["id"] == "vendor.base.identity"
        && site["alias"] == "copy_value"
        && site["path"] == "src/app.spx"
        && site["kind"] == "call"
        && site["line"].as_u64().unwrap() > 0
        && site["type_arguments"] == serde_json::json!(["i64"])));
    assert_eq!(consumers[1]["status"], "unaffected");
    let template = &consumers[0]["instances"][0];
    assert_eq!(template["template_id"], "vendor.base.identity");
    assert_eq!(
        template["instances"][0]["type_arguments"],
        serde_json::json!(["i64"])
    );
    assert_ne!(
        consumers[0]["lock_digest"],
        consumers[0]["candidate_lock_digest"]
    );
    assert_eq!(exact.stdout, invoke("candidate.json").stdout);
    let changed = invoke("removed.json");
    assert!(
        changed.status.success(),
        "{}",
        String::from_utf8_lossy(&changed.stderr)
    );
    let report: Value = serde_json::from_slice(&changed.stdout).unwrap();
    assert_eq!(report["interface"]["status"], "breaking");
    assert_eq!(
        report["interface"]["changes"][0]["reasons"][0],
        "identity_removed"
    );
    let consumers = report["consumers"].as_array().unwrap();
    assert_eq!(consumers[0]["status"], "refused");
    assert!(!consumers[0]["diagnostics"].as_array().unwrap().is_empty());
    assert_eq!(consumers[1]["status"], "unaffected");
    assert_eq!(fs::read_dir(f.0.join("scratch")).unwrap().count(), 0);
    let renamed = LEFT
        .replace("fn step(", "fn renamed(")
        .replace("x >= 0", "x >= 1");
    let left = f.0.join("vendor/vendor.left.json");
    let before = fs::read(&left).unwrap();
    f.version("vendor.left", &renamed, &["vendor.base"], "1.0.1");
    fs::copy(&left, f.0.join("renamed.json")).unwrap();
    fs::write(&left, &before).unwrap();
    let direct = f.ok(&[
        "package",
        "impact",
        "vendor/vendor.left.json",
        "renamed.json",
        "--scratch",
        "scratch",
        ".",
    ]);
    let changed: Value = serde_json::from_slice(&direct.stdout).unwrap();
    assert_eq!(changed["consumers"][0]["direct"], true);
    assert_eq!(changed["consumers"][0]["status"], "accepted");
    let reasons = changed["interface"]["changes"][0]["reasons"]
        .as_array()
        .unwrap();
    assert!(reasons.iter().any(|reason| reason == "spelling_changed"));
    assert!(reasons
        .iter()
        .any(|reason| reason == "requirements_changed_unknown"));
    let effect = LEFT.replace("-> i64\n", "-> i64 uses { process.stdout.write }\n");
    f.version("vendor.left", &effect, &["vendor.base"], "1.0.1");
    fs::copy(&left, f.0.join("effect.json")).unwrap();
    fs::write(&left, &before).unwrap();
    let result = f.ok(&[
        "package",
        "impact",
        "vendor/vendor.left.json",
        "effect.json",
        "--scratch",
        "scratch",
        ".",
    ]);
    let effect: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(effect["interface"]["changes"][0]["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "effect_added"));
    assert_eq!(effect["consumers"][0]["status"], "refused");
    let wrong = f.command(&[
        "package",
        "impact",
        "candidate.json",
        "removed.json",
        "--scratch",
        "scratch",
        ".",
    ]);
    assert!(!wrong.status.success() && wrong.stdout.is_empty());
    for (path, original) in held.iter().zip(&saved) {
        assert_eq!(
            &fs::read(f.0.join(path)).unwrap(),
            original,
            "changed input {path}"
        );
    }
    for path in ["semaprax.lock", "src/app.spx", "vendor/vendor.base.json"] {
        let file = f.0.join(path);
        let original = fs::read(&file).unwrap();
        fs::write(&file, [&original[..], b" "].concat()).unwrap();
        let stale = invoke("candidate.json");
        assert!(!stale.status.success(), "accepted stale {path}");
        assert!(stale.stdout.is_empty());
        fs::write(file, original).unwrap();
        assert_eq!(fs::read_dir(f.0.join("scratch")).unwrap().count(), 0);
    }
}
