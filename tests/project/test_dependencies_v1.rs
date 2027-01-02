//! `[test-dependencies]`: a second closure that no production artifact sees.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    render_project_lock, verify_project_lock, with_authenticated_project, ProjectExecutionOptions,
    ProjectManifest, ProjectRevision, ProjectTargetCache, MAX_IMAGE_ARTIFACT_BUILD_BYTES,
    MAX_PROJECT_WEB_BUILD_BYTES,
};
use semaprax::{package_lock_v3, package_report_v2};

use crate::temp_dir::TempDir;

const MANIFEST: &str = "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = [\"consumer.answer\"]\n\n[dependencies]\nacme.math = \"^1.0.0\"\n\n[dependency-sources]\nacme.math = \"vendor/acme-math.subject.json\"\n\n[test-dependencies]\nacme.testkit = \"^1.0.0\"\n\n[test-dependency-sources]\nacme.assert = \"vendor/acme-assert.subject.json\"\nacme.testkit = \"vendor/acme-testkit.subject.json\"\n";

const APP: &str = "module consumer.app;\nuse function @id(\"consumer.answer\") from consumer.core as answer;\n\n@id(\"consumer.main\")\nfn main() -> i64\n{\n    answer()\n}\n";
const CORE: &str = "module consumer.core;\nuse function @id(\"acme.math.double\") from acme.math as double;\n\n@id(\"consumer.answer\")\nfn answer() -> i64\n{\n    double(21)\n}\n";
const TESTS: &str = "module consumer.tests;\nuse function @id(\"acme.assert.difference\") from acme.assert as difference;\nuse function @id(\"acme.testkit.expected\") from acme.testkit as expected;\nuse function @id(\"consumer.answer\") from consumer.core as answer;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    difference(answer(), expected())\n}\n";

const MATH: &str = "module acme.math;\n\n@id(\"acme.math.double\")\nfn double(value: i64) -> i64\n{\n    value * 2\n}\n\n@id(\"acme.math.main\")\nfn main() -> i64\n{\n    double(21)\n}\n";
const ASSERT: &str = "module acme.assert;\n\n@id(\"acme.assert.difference\")\nfn difference(left: i64, right: i64) -> i64\n{\n    left - right\n}\n\n@id(\"acme.assert.main\")\nfn main() -> i64\n{\n    difference(1, 1)\n}\n";
const TESTKIT: &str = "module acme.testkit;\n\n@id(\"acme.testkit.expected\")\nfn expected() -> i64\n{\n    42\n}\n\n@id(\"acme.testkit.main\")\nfn main() -> i64\n{\n    expected()\n}\n";

const TESTKIT_REQUIRES: &[(&str, &str)] = &[("acme.assert", "^1.0.0"), ("acme.math", "^1.0.0")];

struct Fixture(TempDir);

impl Fixture {
    fn new(label: &str) -> Self {
        let fixture = Self(TempDir::new(label));
        std::fs::create_dir_all(fixture.path().join("src")).unwrap();
        std::fs::create_dir_all(fixture.path().join("vendor")).unwrap();
        fixture.write("semaprax.toml", MANIFEST);
        fixture.write("src/app.spx", APP);
        fixture.write("src/core.spx", CORE);
        fixture.write("src/tests.spx", TESTS);
        fixture.package("acme.math", "1.2.0", MATH, &[], &[]);
        fixture.package("acme.assert", "1.0.0", ASSERT, &[], &[]);
        fixture.package("acme.testkit", "1.0.0", TESTKIT, TESTKIT_REQUIRES, &[]);
        fixture
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, path: &str, text: &str) {
        std::fs::write(self.path().join(path), text).unwrap();
    }

    fn package(
        &self,
        package: &str,
        version: &str,
        source: &str,
        requires: &[(&str, &str)],
        capabilities: &[&str],
    ) {
        let provider = self.path().join("provider.spx");
        std::fs::write(&provider, source).unwrap();
        let report = package_report_v2::generate(
            &provider,
            &package_report_v2::PackageReportV2Options::default(),
        )
        .unwrap();
        let subject = package_lock_v3::create_subject(
            &package_lock_v3::Coordinate {
                package: package.to_owned(),
                version: version.to_owned(),
            },
            &report,
            &requires
                .iter()
                .map(|(package, range)| package_lock_v3::DependencyRequirement {
                    package: (*package).to_owned(),
                    range: (*range).to_owned(),
                })
                .collect::<Vec<_>>(),
            &capabilities
                .iter()
                .map(|capability| (*capability).to_owned())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        self.write(
            &format!("vendor/{}.subject.json", package.replace('.', "-")),
            &subject,
        );
    }

    fn load(&self) -> Arc<ProjectRevision> {
        with_authenticated_project(&self.path().join("semaprax.toml"), |snapshot| {
            Ok(snapshot.retain_revision())
        })
        .unwrap_or_else(|errors| panic!("{errors:?}"))
    }

    fn refusal(&self) -> Vec<Diagnostic> {
        with_authenticated_project(&self.path().join("semaprax.toml"), |_| Ok(())).unwrap_err()
    }

    fn published(&self, name: &str, npm: bool) -> BTreeMap<String, Vec<u8>> {
        let output = self.path().join(name);
        with_authenticated_project(&self.path().join("semaprax.toml"), |snapshot| {
            if npm {
                snapshot.build_npm(&output)
            } else {
                snapshot.build_web(&output)
            }
        })
        .unwrap();
        let mut files = BTreeMap::new();
        let mut pending = vec![output.clone()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let name = path.strip_prefix(&output).unwrap().display().to_string();
                    files.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
        files
    }
}

/// Everything a build of this revision can ship: the C translation unit of the
/// executable, the Web bundle, the native C package and its public interface.
fn artifacts(revision: &ProjectRevision) -> [String; 4] {
    [
        semaprax::codegen::emit_hir_c(revision.production_revision().entry_program()).unwrap(),
        revision
            .build_web_inline(MAX_PROJECT_WEB_BUILD_BYTES)
            .unwrap()
            .envelope()
            .to_owned(),
        revision
            .build_c_inline(MAX_IMAGE_ARTIFACT_BUILD_BYTES)
            .unwrap(),
        revision
            .scalar_wit_interface_v1()
            .unwrap()
            .wit_digest()
            .to_owned(),
    ]
}

fn test_evidence(revision: &ProjectRevision) -> String {
    let execution = revision
        .execute_test(&ProjectExecutionOptions::default())
        .unwrap();
    assert!(execution.command_succeeded(), "{}", execution.envelope());
    execution.envelope().to_owned()
}

fn assert_refused(errors: &[Diagnostic], code: &str, text: &str) {
    assert!(
        errors
            .iter()
            .any(|error| error.code == code && error.message.contains(text)),
        "expected {code} with `{text}`: {errors:?}"
    );
}

#[test]
fn production_ids_cannot_collide_with_the_placeholder() {
    let fixture = Fixture::new("test-dependencies-id");
    fixture.write(
        "semaprax.toml",
        &MANIFEST.replace("consumer.answer", "production.test-anchor.main"),
    );
    for (path, text) in [
        ("src/app.spx", APP),
        ("src/core.spx", CORE),
        ("src/tests.spx", TESTS),
    ] {
        fixture.write(
            path,
            &text.replace("consumer.answer", "production.test-anchor.main"),
        );
    }
    let first = fixture.load();
    let shipped = artifacts(&first);
    fixture.write(
        "src/tests.spx",
        &TESTS
            .replace("consumer.answer", "production.test-anchor.main")
            .replace("consumer.tests.main", "production.test-anchor.main.1"),
    );
    assert_eq!(artifacts(&fixture.load()), shipped);
}

#[test]
fn test_only_edits_change_test_evidence_and_no_production_artifact() {
    let fixture = Fixture::new("test-dependencies-artifacts");
    let first = fixture.load();
    let shipped = artifacts(&first);
    let web = fixture.published("web-first", false);
    let npm = fixture.published("npm-first", true);
    let evidence = test_evidence(&first);
    for artifact in &shipped {
        for absent in ["acme.testkit", "acme.assert", "consumer.tests.main"] {
            assert!(!artifact.contains(absent), "`{absent}` reached an artifact");
        }
    }
    assert_ne!(first.production_cache_key(), first.test_cache_key());

    let mut cache = ProjectTargetCache::new();
    let limit = MAX_PROJECT_WEB_BUILD_BYTES;
    assert!(!cache.build_scalar_web(&first, limit).unwrap().reused());
    assert!(!cache.build_native_c(&first, limit).unwrap().reused());

    // First the test module alone, then the source of a test package.
    fixture.write(
        "src/tests.spx",
        &TESTS.replace(
            "difference(answer(), expected())",
            "difference(expected(), answer())",
        ),
    );
    let module_edit = fixture.load();
    let helper = TESTKIT.replace("    42\n", "    40 + 2\n");
    fixture.package("acme.testkit", "1.0.1", &helper, TESTKIT_REQUIRES, &[]);
    let helper_edit = fixture.load();

    let mut previous = (evidence, first.test_cache_key());
    for (name, edited) in [("web-module", &module_edit), ("web-helper", &helper_edit)] {
        assert_eq!(artifacts(edited), shipped);
        assert_eq!(edited.production_cache_key(), first.production_cache_key());
        assert!(cache.build_scalar_web(edited, limit).unwrap().reused());
        assert!(cache.build_native_c(edited, limit).unwrap().reused());

        let current = (test_evidence(edited), edited.test_cache_key());
        assert_ne!(current.0, previous.0, "{name}");
        assert_ne!(current.1, previous.1, "{name}");
        previous = current;
    }
    assert_eq!(fixture.published("web-helper", false), web);
    assert_eq!(fixture.published("npm-helper", true), npm);

    // The separation is not a stuck key: a production edit changes both.
    fixture.write(
        "src/core.spx",
        &CORE.replace("double(21)", "double(20) + 2"),
    );
    let production_edit = fixture.load();
    assert_ne!(
        production_edit.production_cache_key(),
        first.production_cache_key()
    );
    assert_ne!(production_edit.test_cache_key(), previous.1);
    assert_ne!(artifacts(&production_edit), shipped);
    assert!(!cache
        .build_scalar_web(&production_edit, limit)
        .unwrap()
        .reused());
}

#[test]
fn production_modules_cannot_import_or_expose_test_packages() {
    let fixture = Fixture::new("test-dependencies-boundary");

    fixture.write(
        "src/core.spx",
        "module consumer.core;\nuse function @id(\"acme.testkit.expected\") from acme.testkit as expected;\n\n@id(\"consumer.answer\")\nfn answer() -> i64\n{\n    expected()\n}\n",
    );
    let errors = fixture.refusal();
    assert_refused(
        &errors,
        "SPX-J148",
        "production module `consumer.core` imports the test-only package module `acme.testkit`",
    );
    assert_eq!(errors[0].path.as_deref(), Some("src/core.spx"));

    fixture.write(
        "src/core.spx",
        "module consumer.core;\nuse type @id(\"acme.testkit.fixture\") from acme.testkit as Fixture;\n\n@id(\"consumer.answer\")\nfn answer(value: Fixture) -> i64\n{\n    42\n}\n",
    );
    assert_refused(
        &fixture.refusal(),
        "SPX-J148",
        "public function `consumer.answer` exposes the test-only type `Fixture`",
    );

    // The test module would otherwise carry its packages into production.
    fixture.write(
        "src/core.spx",
        "module consumer.core;\nuse function @id(\"consumer.tests.value\") from consumer.tests as value;\n\n@id(\"consumer.answer\")\nfn answer() -> i64\n{\n    value()\n}\n",
    );
    assert_refused(&fixture.refusal(), "SPX-J148", "imports the test module");

    // A bundled package is test-only under the same rule.
    fixture.write(
        "semaprax.toml",
        &MANIFEST.replace(
            "acme.testkit = \"^1.0.0\"\n",
            "acme.testkit = \"^1.0.0\"\nstd.num = \"=0.1.0\"\n",
        ),
    );
    fixture.write(
        "src/core.spx",
        "module consumer.core;\nuse function @id(\"std.num.any\") from std.num as any;\n\n@id(\"consumer.answer\")\nfn answer() -> i64\n{\n    any()\n}\n",
    );
    assert_refused(&fixture.refusal(), "SPX-J148", "module `std.num`");
}

#[test]
fn the_test_closure_is_authenticated_and_cannot_change_production() {
    let fixture = Fixture::new("test-dependencies-closure");

    // A test package that needs another version of a production package.
    let requires = [("acme.assert", "^1.0.0"), ("acme.math", "^2.0.0")];
    fixture.package("acme.testkit", "1.0.0", TESTKIT, &requires, &[]);
    assert_refused(
        &fixture.refusal(),
        "SPX-J123",
        "test dependency closure: SEMAPRAX dependencies do not resolve",
    );

    // A test package that asks for more authority than the project has.
    fixture.package(
        "acme.testkit",
        "1.0.0",
        TESTKIT,
        TESTKIT_REQUIRES,
        &["fs.write"],
    );
    assert_refused(
        &fixture.refusal(),
        "SPX-J123",
        "`acme.testkit` requires capability `fs.write`, which the project does not grant",
    );
    // A publisher cannot hide a source permit by leaving it out of the
    // independently authored subject capability list.
    let concealed = TESTKIT.replace(
        "module acme.testkit;\n",
        "module acme.testkit;\n\npermit { process.stdout.write }\n",
    ).replace(
        "@id(\"acme.testkit.main\")",
        "@id(\"acme.testkit.noisy\")\nfn noisy() -> i64\n    uses { process.stdout.write }\n{\n    println(\"x\");\n    0\n}\n\n@id(\"acme.testkit.main\")",
    );
    fixture.package("acme.testkit", "1.0.0", &concealed, TESTKIT_REQUIRES, &[]);
    assert_refused(&fixture.refusal(), "SPX-J123", "absent from its subject");
    fixture.package("acme.testkit", "1.0.0", TESTKIT, TESTKIT_REQUIRES, &[]);
    fixture.load();

    // A transitive test package without its row, then without its file.
    fixture.write(
        "semaprax.toml",
        &MANIFEST.replace("acme.assert = \"vendor/acme-assert.subject.json\"\n", ""),
    );
    assert_refused(&fixture.refusal(), "SPX-J123", "test dependency closure: ");
    fixture.write("semaprax.toml", MANIFEST);
    let assert_path = fixture.path().join("vendor/acme-assert.subject.json");
    let subject = std::fs::read_to_string(&assert_path).unwrap();
    std::fs::remove_file(&assert_path).unwrap();
    assert!(!fixture.refusal().is_empty());

    // A changed envelope fails replay.
    std::fs::write(&assert_path, subject.replacen("1.0.0", "1.1.0", 1)).unwrap();
    assert_refused(&fixture.refusal(), "SPX-J123", "failed exact replay");
    std::fs::write(&assert_path, subject).unwrap();
    fixture.load();
}

#[test]
fn test_tables_are_canonical_and_bound_by_the_lock() {
    let manifest = ProjectManifest::parse(MANIFEST).unwrap();
    assert_eq!(manifest.to_canonical_toml(), MANIFEST);
    assert_eq!(manifest.test_dependencies()[0].name(), "acme.testkit");
    assert_eq!(manifest.test_dependency_sources().len(), 2);
    for (from, to, text) in [
        (
            "acme.testkit = \"^1.0.0\"\n",
            "acme.math = \"^2.0.0\"\nacme.testkit = \"^1.0.0\"\n",
            "repeats `acme.math`",
        ),
        (
            "[test-dependencies]\nacme.testkit = \"^1.0.0\"\n\n",
            "",
            "requires a `[test-dependencies]` root requirement",
        ),
        (
            "[dependency-sources]",
            "[dependency-policy]\nminimum-age-days = 7\n\n[dependency-sources]",
            "cannot be combined with `[dependency-policy]`",
        ),
    ] {
        let errors = ProjectManifest::parse(&MANIFEST.replacen(from, to, 1)).unwrap_err();
        assert_refused(&errors, "SPX-J100", text);
    }

    let fixture = Fixture::new("test-dependencies-lock");
    with_authenticated_project(&fixture.path().join("semaprax.toml"), |snapshot| {
        let lock = render_project_lock(snapshot)?;
        verify_project_lock(snapshot, &lock)?;
        let lock: serde_json::Value = serde_json::from_str(&lock).unwrap();
        let tests = &lock["payload"]["test_dependencies"];
        assert_eq!(tests["requirements"][0]["name"], "acme.testkit");
        assert_eq!(
            tests["production_cache_key"],
            snapshot.production_cache_key()
        );
        assert_eq!(tests["test_cache_key"], snapshot.test_cache_key());
        assert_ne!(tests["production_root"], lock["payload"]["program_root"]);
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
#[test]
fn test_helper_upgrade_preserves_the_linked_native_executable() {
    // Use the same compiler, paths and flags for both links. Do not retain
    // either output or let the second invocation reuse the first.
    let fixture = Fixture::new("test-dependencies-native");
    let dir = TempDir::new("test-dependencies-link");
    let link = |revision: &ProjectRevision| {
        let c =
            semaprax::codegen::emit_hir_c(revision.production_revision().entry_program()).unwrap();
        let binary = dir.path().join("consumer");
        std::fs::write(dir.path().join("consumer.c"), c).unwrap();
        let mut compiler = std::process::Command::new("clang");
        compiler
            .current_dir(dir.path())
            .args(["-std=c11", "-O0", "consumer.c", "-o", "consumer"]);
        // Match native_callable_bundle's reproducible link on Apple hosts.
        // Compare both complete files, including all code and signatures.
        #[cfg(target_os = "macos")]
        compiler.arg("-Wl,-no_uuid");
        let build = compiler.output().unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let bytes = std::fs::read(&binary).unwrap();
        std::fs::remove_file(binary).unwrap();
        bytes
    };
    let before = link(&fixture.load());
    let helper = TESTKIT.replace("    42\n", "    40 + 2\n");
    fixture.package("acme.testkit", "1.0.1", &helper, TESTKIT_REQUIRES, &[]);
    let after = link(&fixture.load());
    assert!(
        before == after,
        "test-only upgrade changed the linked executable"
    );
}
