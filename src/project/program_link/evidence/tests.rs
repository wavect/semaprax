//! Work and drift checks of the handoff from the scalar to the joined link.
use super::*;
use crate::package_lock_v3::{create_subject, Coordinate, SUBJECT_REPLAYS};
use crate::project::test_fixture::TempDir;
use crate::project::with_authenticated_project;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

const SUBJECT: &str = "vendor/pipeline.json";
const MATH: &str =
    "module acme.math;\n@id(\"acme.math.twice\") fn twice(value: i64) -> i64 { value + value }\n";
const SCALAR_APP: &str = "module consumer.app;\nuse function @id(\"acme.math.twice\") from acme.math as twice;\n@id(\"consumer.main\") fn main() -> i64 { twice(21) }\n";

struct Fixture {
    root: TempDir,
    package: &'static str,
}

fn pipeline(name: &str) -> String {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    fs::read_to_string(directory.join(name)).unwrap()
}

impl Fixture {
    fn new(package: &'static str, provider: &str, app: &str) -> Self {
        let root = TempDir::new_canonical("joined-handoff");
        let fixture = Self { root, package };
        for directory in ["src", "vendor"] {
            fs::create_dir(fixture.root.join(directory)).unwrap();
        }
        for (path, source) in [
            ("dependency.spx", provider),
            ("src/app.spx", app),
            ("src/tests.spx", pipeline("src/tests.spx").as_str()),
        ] {
            let parsed = crate::parse(source, path).unwrap();
            fs::write(fixture.root.join(path), crate::format::canonical(&parsed)).unwrap();
        }
        let manifest = pipeline("semaprax.toml").replace("acme.pipeline", package);
        fs::write(fixture.manifest(), manifest).unwrap();
        fs::write(fixture.root.join(SUBJECT), fixture.subject("1.0.0")).unwrap();
        fixture
    }

    /// The application needs callbacks and owned vectors, so its scalar link
    /// refuses.
    fn joined() -> Self {
        Self::new(
            "acme.pipeline",
            &pipeline("provider.spx"),
            &pipeline("src/app.spx"),
        )
    }

    fn scalar() -> Self {
        Self::new("acme.math", MATH, SCALAR_APP)
    }

    fn manifest(&self) -> PathBuf {
        self.root.join("semaprax.toml")
    }

    /// The same package name and source at `version`.
    fn subject(&self, version: &str) -> String {
        let report = crate::package_report_v2::generate(
            &self.root.join("dependency.spx"),
            &crate::package_report_v2::PackageReportV2Options::default(),
        )
        .unwrap();
        let coordinate = Coordinate {
            package: self.package.to_owned(),
            version: version.to_owned(),
        };
        create_subject(&coordinate, &report, &[], &[]).unwrap()
    }

    /// The route before the handoff: each linker acquires its own inputs.
    fn reload(&self) -> String {
        let manifest = self.manifest();
        let errors = with_authenticated_project(&manifest, |snapshot| {
            snapshot.check()?;
            Ok(())
        })
        .expect_err("the scalar linker refuses this project");
        assert!(ProjectProgram::may_follow(&errors), "{errors:?}");
        with_held_program(&manifest, |held, project| {
            Ok(Evidence::build(held, &project)?.lock)
        })
        .unwrap()
    }

    fn handoff(&self) -> String {
        with_program_lock(
            &self.manifest(),
            false,
            |_| panic!("the scalar linker refuses this project"),
            |_, _, lock, _| Ok(lock.to_owned()),
        )
        .unwrap()
    }
}

fn counted<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    SUBJECT_REPLAYS.with(|count| count.set(0));
    let value = operation();
    (value, SUBJECT_REPLAYS.with(std::cell::Cell::get))
}

fn has(errors: &[Diagnostic], code: &str) -> bool {
    errors.iter().any(|error| error.code == code)
}

#[test]
fn a_scalar_refusal_hands_its_verified_inputs_to_the_joined_link() {
    let fixture = Fixture::joined();
    let (before, reloaded) = counted(|| fixture.reload());
    let (after, reused) = counted(|| fixture.handoff());
    assert_eq!(before, after);
    assert_eq!((reloaded, reused), (2, 1));
    let options = ImageFacetOptions::new(1, 1024 * 1024).unwrap();
    let (page, replays) = counted(|| {
        joined_instances(&fixture.manifest(), "gc.map", None, None, options, |_| {
            panic!("the scalar linker refuses this project")
        })
        .unwrap()
    });
    assert_eq!(replays, 1);
    let page: Value = serde_json::from_str(&page).unwrap();
    let lock: Value = serde_json::from_str(&after).unwrap();
    assert_eq!(page["lock_digest"], lock["digest"]);
}

#[test]
fn a_refusal_of_the_scalar_operation_uses_the_same_handoff() {
    let fixture = Fixture::scalar();
    let refused = || error("SPX-G174", "refused by the operation");
    let (lock, replays) = counted(|| {
        with_program_lock(
            &fixture.manifest(),
            false,
            |_| Err(refused()),
            |_, _, lock, _| Ok(lock.to_owned()),
        )
        .unwrap()
    });
    assert_eq!(replays, 1);
    assert!(lock.contains(LOCK));
    // Another diagnostic stays final.
    let errors = with_program_lock(
        &fixture.manifest(),
        false,
        |_| Err(error("SPX-J124", "not a profile refusal")),
        |_, _, _, _| -> Result<(), Refusal> { panic!("no joined link may follow") },
    )
    .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(has(&errors, "SPX-J124"));
}

#[test]
fn another_version_under_the_same_name_is_drift_at_each_stage() {
    let scalar = Fixture::scalar();
    let original = scalar.subject("1.0.0");
    let other = scalar.subject("1.1.0");
    assert_ne!(original, other);
    let path = scalar.root.join(SUBJECT);
    for replace_file in [false, true] {
        fs::write(&path, &original).unwrap();
        let errors = with_program_lock(
            &scalar.manifest(),
            false,
            |_| {
                if replace_file {
                    let staged = scalar.root.join("vendor/staged.json");
                    fs::write(&staged, &other).unwrap();
                    fs::rename(staged, &path).unwrap();
                } else {
                    fs::write(&path, &other).unwrap();
                }
                Err(error("SPX-G174", "refused by the operation"))
            },
            |_, _, _, _| -> Result<(), Refusal> { panic!("drift must stop the joined link") },
        )
        .unwrap_err();
        assert!(has(&errors, "SPX-J102"), "{errors:?}");
    }

    let joined = Fixture::joined();
    let path = joined.root.join(SUBJECT);
    let old = joined.handoff();
    let other = joined.subject("1.1.0");
    for (write, code) in [(false, "SPX-J102"), (true, "SPX-J103")] {
        fs::write(&path, joined.subject("1.0.0")).unwrap();
        let errors = with_program_lock(
            &joined.manifest(),
            write,
            |_| panic!("the scalar linker refuses this project"),
            |_, _, _, _| {
                fs::write(&path, &other).unwrap();
                Ok(())
            },
        )
        .unwrap_err();
        assert!(has(&errors, code), "{errors:?}");
    }
    // A later command verifies the replacement and never the old coordinate.
    let (new, replays) = counted(|| joined.handoff());
    assert_eq!(replays, 1);
    assert_ne!(old, new);
    let new: Value = serde_json::from_str(&new).unwrap();
    assert_eq!(new["payload"]["subjects"][0]["version"], "1.1.0");
}

/// Prints one first and four repeated observations of each route in one process.
/// `locked.py` measures whole commands and their peak memory.
#[test]
#[ignore = "local measurement, run alone with --nocapture"]
fn measure_joined_input_reuse() {
    let fixture = Fixture::joined();
    let mut expected = None;
    for run in 0..5 {
        let reload = || fixture.reload();
        let handoff = || fixture.handoff();
        let mut routes: [(&str, &dyn Fn() -> String); 2] =
            [("reload", &reload), ("handoff", &handoff)];
        if run % 2 == 1 {
            routes.reverse();
        }
        for (name, route) in routes {
            let start = Instant::now();
            let (lock, replays) = counted(route);
            let ms = start.elapsed().as_secs_f64() * 1e3;
            println!("route={name} run={run} subject_replays={replays} ms={ms:.2}");
            assert_eq!(expected.get_or_insert_with(|| lock.clone()), &lock);
        }
    }
}
