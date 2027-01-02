//! Scoped tasks over locked package helpers (#4144 and #4180).
use std::fs;

use semaprax::hir::{ResolvedExpr, ResolvedExprKind, ResolvedProgram};
use semaprax::project::{with_authenticated_project, ProjectExecutionOutcome, ProjectProgram};
use semaprax::{codegen, wasm};

use crate::image_project::ProjectFixture;
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::standalone_cli::{cli, stderr};

/// A task whose callee has an inadmissible signature or effect.
const TASK_SIGNATURE: &str = "SPX-T398";

const PROVIDER: &str = r#"module acme.math;
@id("acme.math.scale") fn scale(value: i64, factor: i64) -> i64 { value * factor }
@id("acme.math.main") fn main() -> i64 { scale(21, 2) }
"#;

/// `left` and `right` depend on `root`, `joined` on both, `unrelated` on none.
/// `combine` is not commutative, so swapped branches change the result.
const API: &str = r#"module consumer.api;
use function @id("acme.math.scale") from acme.math as scale;
@id("consumer.add") fn add(value: i64, delta: i64) -> i64 { value + delta }
@id("consumer.combine") fn combine(left: i64, right: i64) -> i64 { left * 100 + right }
@id("consumer.total") fn total(seed: i64) -> i64 {
    tasks {
        let root = scale(seed, 2);
        let left = add(root, 3);
        let right = scale(root, 5);
        let unrelated = scale(seed, 7);
        let joined = combine(left, right);
        join joined
    }
}
"#;

const APP: &str = r#"module consumer.app;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.main") fn main() -> i64 { total(3) }
"#;

const TESTS: &str = r#"module consumer.tests;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.tests.main") fn main() -> i64 { if total(3) == 930 { 0 } else { 1 } }
"#;

const CLOCK: &str = r#"module consumer.clock;
permit { clock.read }
@id("consumer.clock.sample") fn sample(value: i64) -> i64 uses { clock.read } { value }
"#;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/api.spx", "src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.total"]

[dependencies]
acme.math = "^1.0.0"

[dependency-sources]
acme.math = "vendor/math.json"
"#;

fn project(label: &str, manifest: &str, modules: &[(&str, &str)]) -> ProjectFixture {
    crate::dependency_fixture::project(
        label,
        "acme.math",
        "vendor/math.json",
        PROVIDER,
        manifest,
        modules,
    )
}

/// Follow ordinary setup bindings to the task block in the tail expression.
fn task_count(program: &ResolvedProgram) -> usize {
    let total = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == "consumer.total")
        .expect("linked task scope");
    let mut body: &ResolvedExpr = &total.body;
    while let ResolvedExprKind::Block { statements, tail } = &body.kind {
        if statements
            .iter()
            .any(|s| matches!(s, semaprax::hir::ResolvedStatement::Let { task: true, .. }))
        {
            assert!(statements
                .iter()
                .all(|s| matches!(s, semaprax::hir::ResolvedStatement::Let { task: true, .. })));
            return statements.len();
        }
        body = tail;
    }
    0
}

#[test]
fn locked_package_helper_runs_in_a_task_diamond_on_each_backend() {
    let fixture = project(
        "scoped-tasks-locked",
        MANIFEST,
        &[
            ("src/api.spx", API),
            ("src/app.spx", APP),
            ("src/tests.spx", TESTS),
        ],
    );
    let root = fixture.path();
    lock_tasks(&fixture);
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        snapshot.check()?;
        let entry = snapshot.entry_program();
        // All bindings, including any unrelated task, retain their markers.
        assert_eq!(task_count(entry), 5);
        assert_eq!(
            snapshot.execute_entry(&Default::default())?.outcome(),
            &ProjectExecutionOutcome::Returned(930)
        );
        assert_eq!(
            snapshot.execute_test(&Default::default())?.outcome(),
            &ProjectExecutionOutcome::Returned(0)
        );
        let native = codegen::emit_hir_c(entry).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&native, root, optimization, "930");
        }
        let core = wasm::emit_resolved_module(entry).map_err(|error| vec![error])?;
        run_internal_wasm(&core, root, 930);
        Ok(())
    })
    .unwrap();

    stale_tasks(&fixture, API, "scale(root, 5)", "scale(root, 6)");
}

fn lock_tasks(fixture: &ProjectFixture) {
    let root = fixture.path();
    // The fixture stores canonical text, so formatting must keep the scope.
    let api = fs::read_to_string(root.join("src/api.spx")).unwrap();
    assert!(api.contains("tasks {"), "{api}");
    assert!(api.contains("join joined"), "{api}");

    for mode in ["--write", "--verify"] {
        let output = cli(root, &["lock", ".", mode]);
        assert!(output.status.success(), "{mode}: {}", stderr(&output));
    }
}

fn stale_tasks(fixture: &ProjectFixture, source: &str, before: &str, after: &str) {
    let root = fixture.path();
    let changed = source.replace(before, after);
    assert_ne!(changed, source);
    fixture.write_source("src/api.spx", &changed);
    let stale = cli(root, &["lock", ".", "--verify"]);
    assert!(!stale.status.success(), "a changed task kept the lock");
    assert!(stderr(&stale).contains("SPX-J123"), "{}", stderr(&stale));
}

/// The effectful helper is a Project module: dependency resolution refuses an
/// external package with a permit here (`SPX-J123`) before any task check.
/// `clock.read` avoids the output rules, which also report `SPX-T269`.
#[test]
fn a_task_refuses_an_imported_effectful_helper() {
    let manifest = MANIFEST.replace("\"src/app.spx\", ", "\"src/app.spx\", \"src/clock.spx\", ");
    assert_ne!(manifest, MANIFEST);
    let load = |label: &str, body: &str| {
        let app = format!(
            "module consumer.app;\n\
             use function @id(\"consumer.clock.sample\") from consumer.clock as sample;\n\
             permit {{ clock.read }}\n\
             @id(\"consumer.main\") fn main() -> i64 uses {{ clock.read }} {{ {body} }}\n"
        );
        let fixture = project(
            label,
            &manifest,
            &[
                ("src/api.spx", API),
                ("src/app.spx", &app),
                ("src/clock.spx", CLOCK),
                ("src/tests.spx", TESTS),
            ],
        );
        let errors = ProjectProgram::load(&fixture.manifest()).err();
        (fixture, errors)
    };

    // The same authority admits an ordinary call, so only the scope refuses.
    let (_, ordinary) = load("scoped-tasks-ordinary-effect", "sample(3)");
    assert!(ordinary.is_none(), "{ordinary:?}");

    let (fixture, refused) = load(
        "scoped-tasks-effect",
        "tasks { let instant = sample(3); join instant }",
    );
    let errors = refused.expect("a task must not call an effectful helper");
    let error = errors
        .iter()
        .find(|error| error.code == TASK_SIGNATURE)
        .unwrap_or_else(|| panic!("{errors:?}"));
    let path = error.path.as_deref().expect("source path");
    assert!(path.ends_with("src/app.spx"), "{path}");
    let line = error.span.expect("source span").line;
    let source = fs::read_to_string(fixture.path().join("src/app.spx")).unwrap();
    let authored = source.lines().nth(line - 1).expect("authored line");
    assert!(authored.contains("sample(3)"), "{line}: {authored}");
}

const BUFFER_PROVIDER: &str = r#"module acme.math;
@id("acme.math.measure") fn measure(x: borrow Slice<u8>) -> i64 {
    i64_from_usize(byte_len(x))
}
@id("acme.math.consume") fn consume(x: own Bytes) -> i64 {
    let view = bytes_as_slice(x);
    i64_from_usize(byte_len(view))
}
@id("acme.math.main") fn main() -> i64 { 0 }
"#;

// Distinct lengths make the same noncommutative result as the diamond fixture.
const BUFFER_API: &str = r#"module consumer.api;
use function @id("acme.math.measure") from acme.math as measure;
use function @id("acme.math.consume") from acme.math as consume;
@id("consumer.combine") fn combine(left: i64, right: i64) -> i64 { left * 100 + right }
@id("consumer.total") fn total(seed: i64) -> i64 {
    let first = bytes_zeroed(9usize);
    let second = bytes_zeroed(30usize);
    let view = bytes_as_slice(first);
    tasks {
        let read = measure(view);
        let moved = consume(second);
        let joined = combine(read, moved);
        join joined
    }
}
"#;

fn buffer_project(label: &str, api: &str) -> ProjectFixture {
    crate::dependency_fixture::project(
        label,
        "acme.math",
        "vendor/math.json",
        BUFFER_PROVIDER,
        &MANIFEST.replace("web = [\"consumer.total\"]", "web = [\"consumer.main\"]"),
        &[
            ("src/api.spx", api),
            ("src/app.spx", APP),
            ("src/tests.spx", TESTS),
        ],
    )
}

#[test]
fn locked_package_tasks_read_and_transfer_distinct_buffers() {
    let fixture = buffer_project("scoped-tasks-buffers", BUFFER_API);
    lock_tasks(&fixture);
    let root = fixture.path();
    // A transfer across modules uses the authenticated joined program.
    // The narrower scalar snapshot does not admit an owned Bytes import.
    let joined = ProjectProgram::load(&fixture.manifest()).unwrap();
    let entry = semaprax::hir::resolve(joined.program()).unwrap();
    assert_eq!(task_count(&entry), 3);
    for id in ["acme.math.measure", "acme.math.consume"] {
        assert!(entry.functions.iter().any(|f| f.id.as_str() == id));
    }
    let run = cli(root, &["run", "."]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, b"930\n");
    let native = codegen::emit_hir_c(&entry).unwrap();
    compile_and_run_c(&native, root, "-O2", "930");
    // Use the generated byte runtime. The scalar test host deliberately
    // refuses all byte operations, including cleanup of moved buffers.
    let build = cli(root, &["build", ".", "--target", "web", "-o", "site"]);
    assert!(build.status.success(), "{}", stderr(&build));
    let script = r#"import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"#;
    assert_eq!(crate::program_main::node(root, script), "930\n");
    stale_tasks(
        &fixture,
        BUFFER_API,
        "combine(read, moved)",
        "combine(moved, read)",
    );
}

#[test]
fn locked_package_tasks_enforce_scope_and_post_join_ownership() {
    // The view's last lexical use precedes the move, but its task still owns
    // the read until the join.
    let conflict = BUFFER_API.replace("bytes_as_slice(first)", "bytes_as_slice(second)");
    let reuse = BUFFER_API
        .replace("    tasks {", "    let answer = tasks {")
        .replace(
            "join joined\n    }",
            "join joined\n    };\n    answer + consume(second)",
        );
    for (label, api, code) in [
        ("scoped-tasks-conflict", conflict, "SPX-T399"),
        ("scoped-tasks-reuse", reuse, "SPX-O101"),
    ] {
        let fixture = buffer_project(label, &api);
        let errors = ProjectProgram::load(&fixture.manifest())
            .err()
            .expect("invalid capture accepted");
        assert!(
            errors.iter().any(|e| e.code == code
                && e.path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("src/api.spx"))),
            "{errors:?}"
        );
        if code == "SPX-O101" {
            assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
        }
    }
}
