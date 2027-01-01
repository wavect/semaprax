//! Synthetic incident drill. Two publishers sign with separate test keys and
//! the consumer acts only on files, an independent root pin and a fixed time.
//! The seeds below are test material and never trust anchors.

use ed25519_dalek::{Signer, SigningKey};
use semaprax::package_lock_v3::{self, Coordinate, DependencyRequirement};
use semaprax::package_report_v2::{self, PackageReportV2Options};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ACME: u8 = 4;
const VENDOR: u8 = 5;
const MATH: &str = r#"module acme.math;
@id("acme.math.value") fn value() -> i64 { 42 }
@id("acme.math.main") fn main() -> i64 { 0 }
"#;
const APP: &str = r#"module consumer.app;
use function @id("acme.math.value") from acme.math as value;
@id("consumer.main") fn main() -> i64 { value() }
"#;
const TESTS: &str = "module consumer.tests;\n@id(\"consumer.tests.main\") fn main() -> i64 { 0 }\n";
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
acme.math = "^1.0.0"
"#;

struct Drill {
    root: PathBuf,
    pin: String,
}

impl Drop for Drill {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha(bytes: &[u8]) -> String {
    format!("sha256:{}", hex(&Sha256::digest(bytes)))
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn private(path: &Path) {
    fs::DirBuilder::new().mode(0o700).create(path).unwrap();
}

fn base(value: u8) -> String {
    format!(
        "module vendor.base;\n@id(\"vendor.base.value\") fn value() -> i64 {{ {value} }}\n\
         @id(\"vendor.base.main\") fn main() -> i64 {{ 0 }}\n"
    )
}

fn advisory(id: &str, state: &str, supersedes: Option<&str>, replacement: Option<&str>) -> Value {
    json!({"id":id,"package":"vendor.base","versions":["1.0.0"],"state":state,
        "category":if state == "reinstated" { "mistake" } else { "security" },
        "supersedes":supersedes,"replacement":replacement})
}

impl Drill {
    fn new(label: &str) -> Self {
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("semaprax-{label}-{}", std::process::id()));
        private(&root);
        private(&root.join("trust"));
        private(&root.join("publisher"));
        let publics: Vec<_> = (1..=5u8)
            .map(|s| key(s).verifying_key().to_bytes())
            .collect();
        let roles = [
            ("root", ""),
            ("timestamp", ""),
            ("snapshot", ""),
            ("acme", "acme."),
            ("vendor", "vendor."),
        ];
        let trust = json!({
            "schema":"semaprax.registry-trust-root.v1","registry":"drill","version":1,"expires":9000,
            "keys":publics.iter().map(|p| json!({"keyid":sha(p),"public":hex(p)})).collect::<Vec<_>>(),
            "roles":roles.iter().zip(&publics).map(|((name, namespace), p)|
                json!({"name":name,"namespace":namespace,"keyids":[sha(p)],"threshold":1})).collect::<Vec<_>>(),
        })
        .to_string();
        fs::write(root.join("trust/root.json"), &trust).unwrap();
        Self {
            root,
            pin: sha(trust.as_bytes()),
        }
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(args)
            .current_dir(&self.root)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> Output {
        let out = self.cli(args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
        out
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_slice(&self.ok(args).stdout).unwrap()
    }

    fn refused(&self, args: &[&str], reason: &str) {
        let out = self.cli(args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(stderr.contains(reason), "{args:?}: {stderr}");
    }

    fn subject(&self, package: &str, version: &str, source: &str, requires: &[&str], file: &str) {
        let path = self.root.join("package.spx");
        fs::write(&path, source).unwrap();
        let report =
            package_report_v2::generate(&path, &PackageReportV2Options::default()).unwrap();
        let dependencies: Vec<_> = requires
            .iter()
            .map(|name| DependencyRequirement {
                package: (*name).to_owned(),
                range: "^1.0.0".to_owned(),
            })
            .collect();
        let coordinate = Coordinate {
            package: package.to_owned(),
            version: version.to_owned(),
        };
        let raw =
            package_lock_v3::create_subject(&coordinate, &report, &dependencies, &[]).unwrap();
        fs::write(self.root.join(file), raw).unwrap();
    }

    fn catalog(&self, out: &str, subjects: &[&str]) -> String {
        let mut args = vec!["package", "catalog", "--out", out];
        args.extend(["--issued", "1000", "--expires", "2000"]);
        args.extend(subjects);
        self.json(&args)["pin"].as_str().unwrap().to_owned()
    }

    fn consumer(&self) {
        private(&self.root.join("consumer"));
        private(&self.root.join("consumer/src"));
        fs::write(self.root.join("consumer/semaprax.toml"), MANIFEST).unwrap();
        fs::write(self.root.join("consumer/src/app.spx"), APP).unwrap();
        fs::write(self.root.join("consumer/src/tests.spx"), TESTS).unwrap();
        self.ok(&["fmt", "consumer/src/app.spx"]);
        self.ok(&["fmt", "consumer/src/tests.spx"]);
    }

    fn script(&self, args: &[&str]) {
        let out = Command::new("python3")
            .arg("-IB")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/package-advisory.py"))
            .args(args)
            .current_dir(self.root.join("publisher"))
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
    }

    /// The publisher's side: prepare, sign with its own key, assemble.
    fn sign(&self, role: &str, window: [&str; 3], coverage: &[&str], rows: &[Value]) -> String {
        let desk = self.root.join("publisher");
        for name in ["body", "message", "sig", "feed"] {
            let _ = fs::remove_file(desk.join(name));
        }
        let body = json!({"coverage":coverage,"advisories":rows}).to_string();
        fs::write(desk.join("body"), body).unwrap();
        let [version, issued, expires] = window;
        self.script(&[
            "prepare",
            "--root",
            "../trust/root.json",
            "--role",
            role,
            "--version",
            version,
            "--issued",
            issued,
            "--expires",
            expires,
            "--body",
            "body",
            "--out",
            "message",
        ]);
        let signer = key(if role == "acme" { ACME } else { VENDOR });
        let signature = signer.sign(&fs::read(desk.join("message")).unwrap());
        fs::write(desk.join("sig"), signature.to_bytes()).unwrap();
        let public = hex(&signer.verifying_key().to_bytes());
        self.script(&[
            "assemble",
            "--root",
            "../trust/root.json",
            "--message",
            "message",
            "--signature",
            &public,
            "sig",
            "--out",
            "feed",
        ]);
        fs::read_to_string(desk.join("feed")).unwrap()
    }

    fn vendor(&self, version: &str, rows: &[Value]) -> String {
        let covered = ["vendor.base@1.0.0", "vendor.base@1.1.0"];
        self.sign("vendor", [version, "1000", "1800"], &covered, rows)
    }

    fn deliver(&self, role: &str, feed: &str) {
        fs::write(
            self.root.join(format!("trust/advisories-{role}.json")),
            feed,
        )
        .unwrap();
    }

    fn audit_args<'a>(&'a self, project: &'a str, at: &'a str) -> Vec<&'a str> {
        let mut args = vec!["package", "audit", project, "--advisories", "trust"];
        args.extend(["--root-pin", &self.pin, "--at", at]);
        if !self.root.join("trust/checkpoint.json").exists() {
            args.push("--first-use");
        }
        args
    }

    fn audit(&self, project: &str, at: &str, code: i32) -> Value {
        let out = self.cli(&self.audit_args(project, at));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{project}: {stderr}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// The consumer keeps the returned checkpoint only after reading the report.
    fn accept(&self, report: &Value) {
        let bytes = report["checkpoint"].as_str().unwrap();
        fs::write(self.root.join("trust/checkpoint.json"), bytes).unwrap();
    }

    fn lock(&self, project: &str) -> Vec<u8> {
        fs::read(self.root.join(project).join("semaprax.lock")).unwrap()
    }
}

fn package<'a>(report: &'a Value, name: &str) -> &'a Value {
    let rows = report["packages"].as_array().unwrap();
    rows.iter().find(|row| row["name"] == name).unwrap()
}

#[test]
fn package_advisory_incident_drill() {
    let drill = Drill::new("package-advisory");
    drill.subject("vendor.base", "1.0.0", &base(1), &[], "base-1.0.0.json");
    drill.subject("vendor.base", "1.1.0", &base(2), &[], "base-1.1.0.json");
    drill.subject("acme.math", "1.0.0", MATH, &["vendor.base"], "math.json");
    let before = drill.catalog("before", &["base-1.0.0.json", "math.json"]);
    let after = drill.catalog("after", &["base-1.0.0.json", "base-1.1.0.json"]);
    drill.consumer();
    let source = |directory, pin| ["--directory", directory, "--pin", pin, "--at", "1500"];
    let gate = ["--advisories", "trust", "--root-pin", drill.pin.as_str()];
    let install = |out, gate: &[&'static str]| -> Vec<String> {
        let mut args = vec![
            "package",
            "install",
            "consumer",
            "acme.math@1.0.0",
            "--out",
            out,
        ];
        args.extend(source("before", before.as_str()));
        args.extend(gate);
        args.into_iter().map(str::to_owned).collect()
    };
    let gated = |out| -> Vec<String> {
        let mut args = install(out, &[]);
        args.extend(gate.map(str::to_owned));
        args
    };
    fn refs(args: &[String]) -> Vec<&str> {
        args.iter().map(String::as_str).collect()
    }
    let receipt = drill.json(&refs(&install("one", &[])));
    assert!(
        receipt["advisories"].is_null(),
        "an ungated install says so"
    );
    let prior = drill.lock("one");

    // Absent metadata is unknown, and an unreviewed version stays unknown.
    let absent = drill.audit("one", "1500", 4);
    assert_eq!(absent["status"], "unknown");
    assert_eq!(package(&absent, "acme.math")["metadata"], "absent");
    drill.deliver(
        "acme",
        &drill.sign("acme", ["1", "1000", "1800"], &["acme.math@1.0.0"], &[]),
    );
    drill.deliver(
        "vendor",
        &drill.sign("vendor", ["1", "1000", "1800"], &["vendor.base@1.1.0"], &[]),
    );
    let partial = drill.audit("one", "1500", 4);
    assert_eq!(package(&partial, "acme.math")["status"], "clear");
    assert_eq!(package(&partial, "vendor.base")["metadata"], "absent");

    // Gates never treat a missing checkpoint as a first use.
    drill.refused(&refs(&gated("blocked")), "checkpoint is missing");

    let clean = drill.vendor("2", &[]);
    drill.deliver("vendor", &clean);
    let clear = drill.audit("one", "1500", 0);
    assert_eq!(clear["lock"], sha(&prior));
    assert_eq!(package(&clear, "acme.math")["direct"], true);
    drill.accept(&clear);

    // The transitive provider withdraws one version and names a successor.
    let withdrawal = advisory("vendor-1", "withdrawn", None, Some("1.1.0"));
    let withdrawn = drill.vendor("3", std::slice::from_ref(&withdrawal));
    drill.deliver("vendor", &withdrawn);
    let affected = drill.audit("one", "1500", 3);
    let row = package(&affected, "vendor.base");
    assert_eq!(row["status"], "withdrawn");
    assert_eq!(row["direct"], false);
    assert_eq!(row["advisories"], json!(["vendor-1"]));
    assert_eq!(row["replacement"], "1.1.0");
    assert_eq!(package(&affected, "acme.math")["status"], "clear");
    drill.accept(&affected);

    // Forged bytes and a replayed older feed give no report.
    drill.deliver("vendor", &withdrawn.replace("vendor-1", "vendor-2"));
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR622");
    drill.deliver("vendor", &clean);
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR623");
    drill.deliver("vendor", &withdrawn);

    // Expiry keeps the warning and removes the all-clear.
    let stale = drill.audit("one", "1800", 3);
    assert_eq!(package(&stale, "vendor.base")["metadata"], "stale");
    assert_eq!(package(&stale, "acme.math")["status"], "unknown");

    // A new resolution is refused and never silently chooses another version.
    let reason = "advisory policy refuses vendor.base@1.0.0: withdrawn";
    drill.refused(&refs(&gated("blocked")), reason);
    assert!(!drill.root.join("blocked").exists());

    // A failed remediation keeps the prior lock. A reviewed one is separate.
    let mut update = vec![
        "package",
        "update",
        "one",
        "vendor.base@1.1.0",
        "--out",
        "fixed",
    ];
    update.extend(source("after", after.as_str()));
    update.extend(gate);
    let plan = drill.json(&update);
    assert_eq!(plan["published"], false);
    assert!(plan["advisories"]["checkpoint"].as_str().is_some());
    assert_eq!(
        package(&plan["advisories"], "vendor.base")["status"],
        "clear"
    );
    let wrong = format!("sha256:{}", "0".repeat(64));
    let mut denied = update.clone();
    denied.extend(["--approve", &wrong]);
    drill.refused(&denied, "update review differs");
    assert!(!drill.root.join("fixed").exists());
    assert_eq!(drill.lock("one"), prior);
    let mut approved = update.clone();
    approved.extend(["--approve", plan["review"].as_str().unwrap()]);
    assert_eq!(drill.json(&approved)["published"], true);
    drill.ok(&["lock", "fixed", "--verify"]);
    let fixed = drill.audit("fixed", "1500", 0);
    assert_eq!(package(&fixed, "vendor.base")["version"], "1.1.0");
    assert_eq!(drill.lock("one"), prior);
    assert_eq!(drill.audit("fixed", "1800", 4)["status"], "unknown");

    // An explicit update cannot bring the withdrawn version back.
    let mut back = vec![
        "package",
        "update",
        "fixed",
        "vendor.base@1.0.0",
        "--out",
        "blocked",
    ];
    back.extend(source("after", after.as_str()));
    back.extend(gate);
    drill.refused(&back, reason);

    // The withdrawal was a mistake. History stays, the verdict recovers, and
    // the same inputs resolve to the same lock again.
    let reinstated = advisory("vendor-2", "reinstated", Some("vendor-1"), None);
    drill.deliver("vendor", &drill.vendor("4", &[withdrawal, reinstated]));
    let recovered = drill.audit("one", "1500", 0);
    assert_eq!(package(&recovered, "vendor.base")["status"], "clear");
    drill.accept(&recovered);
    drill.ok(&refs(&gated("again")));
    assert_eq!(drill.lock("again"), prior);
}

#[test]
fn package_advisory_refuses_invalid_feeds_and_pins() {
    let drill = Drill::new("package-advisory-invalid");
    drill.subject("acme.math", "1.0.0", MATH, &[], "math.json");
    let pin = drill.catalog("catalog", &["math.json"]);
    drill.consumer();
    let mut install = vec![
        "package",
        "install",
        "consumer",
        "acme.math@1.0.0",
        "--out",
        "one",
    ];
    install.extend(["--directory", "catalog", "--pin", &pin, "--at", "1500"]);
    drill.ok(&install);

    for rows in [
        vec![advisory("a", "reinstated", None, None)],
        vec![advisory("a", "affected", Some("missing"), None)],
        vec![advisory("a", "affected", None, Some("1.0.0"))],
        vec![advisory("a", "affected", None, Some("1.2.0"))],
        vec![
            advisory("a", "affected", None, None),
            advisory("a", "affected", None, None),
        ],
        vec![advisory("a", "private", None, None)],
    ] {
        drill.deliver("vendor", &drill.vendor("1", &rows));
        drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR621");
    }
    // Superseding only part of a prior withdrawal must not silently clear it.
    let mut first = advisory("a", "withdrawn", None, None);
    first["versions"] = json!(["1.0.0", "1.1.0"]);
    let partial = advisory("b", "affected", Some("a"), None);
    drill.deliver("vendor", &drill.vendor("1", &[first, partial]));
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR621");
    // A validity window over 30 days, a future issue time, a foreign namespace.
    let covered = ["vendor.base@1.0.0"];
    drill.deliver(
        "vendor",
        &drill.sign("vendor", ["1", "1000", "2593001"], &covered, &[]),
    );
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR621");
    drill.deliver(
        "vendor",
        &drill.sign("vendor", ["1", "1600", "1800"], &covered, &[]),
    );
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR623");
    let foreign = ["acme.math@1.0.0"];
    drill.deliver(
        "vendor",
        &drill.sign("vendor", ["1", "1000", "1800"], &foreign, &[]),
    );
    drill.refused(&drill.audit_args("one", "1500"), "SPX-PKR622");

    let wrong = format!("sha256:{}", "0".repeat(64));
    let mut args = vec!["package", "audit", "one", "--advisories", "trust"];
    args.extend(["--root-pin", &wrong, "--at", "1500", "--first-use"]);
    drill.refused(&args, "differs from its independent pin");
}
