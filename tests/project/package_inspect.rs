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
