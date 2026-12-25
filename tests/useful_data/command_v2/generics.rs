//! Generic functions of a command Project on three engines.

use super::*;

const APP: &str = include_str!("generics/app.spx");
/// Calls the generic function of another module, which also calls it itself.
const ACROSS: &str = include_str!("generics/across.spx");
const PICK: &str = include_str!("generics/pick.spx");
const TESTS: &str = include_str!("generics/tests.spx");

/// A command Project of three modules, two of which declare a generic function
/// and call it. The module order differs from the order of the identities.
fn generic_project(fixture: &Path, app: &str) -> crate::temp_dir::TempDir {
    let root = crate::temp_dir::TempDir::new_canonical("command-generics");
    let manifest = std::fs::read_to_string(fixture.join("semaprax.toml")).unwrap();
    let sources = manifest.replace(
        "\"src/app.spx\", \"src/tests.spx\"",
        "\"src/app.spx\", \"src/pick.spx\", \"src/tests.spx\"",
    );
    assert_ne!(sources, manifest);
    std::fs::write(root.join("semaprax.toml"), sources).unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    for (name, text) in [("app", app), ("pick", PICK), ("tests", TESTS)] {
        std::fs::write(root.join(format!("src/{name}.spx")), text).unwrap();
    }
    root
}

fn instances(program: &semaprax::hir::ResolvedProgram) -> Vec<&str> {
    program
        .function_instances
        .iter()
        .map(|instance| instance.id.as_str())
        .collect()
}

#[test]
fn a_command_project_links_each_generic_instance_once_and_interprets_it() {
    let length = "semaprax.function-instance.v1:6:a.pick:1:5:usize";
    let flag = "semaprax.function-instance.v1:14:spxgrep.choose:1:4:bool";
    let zero = "semaprax.function-instance.v1:14:spxgrep.choose:1:3:i64";
    let first = "semaprax.function-instance.v1:19:spxgrep.tests.first:1:5:usize";
    for fixture in [fixture_v4(), fixture_v5()] {
        let root = generic_project(&fixture, APP);
        project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            assert_eq!(instances(revision.entry_program()), [length, flag, zero]);
            assert_eq!(
                instances(revision.public_api_program()),
                [length, flag, zero]
            );
            assert_eq!(instances(revision.test_program()), [length, first]);
            let options = project::ProjectExecutionOptions::default();
            for execution in [
                snapshot.execute_entry(&options)?,
                snapshot.execute_test(&options)?,
            ] {
                assert_eq!(
                    *execution.outcome(),
                    project::ProjectExecutionOutcome::Returned(0)
                );
            }
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn an_instance_of_an_imported_generic_function_belongs_to_its_module_once() {
    let length = "semaprax.function-instance.v1:6:a.pick:1:5:usize";
    let flag = "semaprax.function-instance.v1:6:a.pick:1:4:bool";
    let zero = "semaprax.function-instance.v1:6:a.pick:1:3:i64";
    for fixture in [fixture_v4(), fixture_v5()] {
        let root = generic_project(&fixture, ACROSS);
        project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            for program in [revision.entry_program(), revision.public_api_program()] {
                assert_eq!(instances(program), [length, flag, zero]);
                assert_eq!(program.function_templates.len(), 1);
                // The name of the declaration, not that of the import.
                let mut names = program.function_instances.iter();
                assert!(names.all(|instance| instance.function.name == "pick"));
            }
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn a_generic_command_answers_alike_as_wasm_and_natively() {
    answers_alike_as_wasm_and_natively(APP);
}

#[test]
fn a_command_with_an_imported_generic_function_answers_alike_as_wasm_and_natively() {
    answers_alike_as_wasm_and_natively(ACROSS);
}

// A concurrent fork can briefly inherit a writer for a newly linked
// executable. Retry only a refused spawn, never a started program.
fn spawn_native(command: &mut Command) -> std::process::Child {
    let mut retries = 0;
    loop {
        match command.spawn() {
            Ok(child) => return child,
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy && retries < 20 =>
            {
                retries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) => panic!("launch {command:?}: {error}"),
        }
    }
}

fn answers_alike_as_wasm_and_natively(app: &str) {
    let input = b"hello\0world\xff";
    if crate::backend_tools::command_available("node") {
        for fixture in [fixture_v4(), fixture_v5()] {
            let project = generic_project(&fixture, app);
            let build = build(project.path());
            build.verify().unwrap();
            let output = crate::temp_dir::TempDir::new_canonical("command-generics-npm");
            let package = output.join("package");
            write_package(&package, &build);
            let matched = run_node(&package, &["semaprax.command.js", ""], input);
            assert_eq!(matched.status.code(), Some(0), "{matched:?}");
            assert_eq!(matched.stdout, input);
            let absent = run_node(&package, &["semaprax.command.js", "x"], input);
            assert_eq!(absent.status.code(), Some(1), "{absent:?}");
            assert!(absent.stdout.is_empty());
        }
    }
    for (fixture, command) in [(fixture_v4(), false), (fixture_v5(), true)] {
        let project = generic_project(&fixture, app);
        let output = crate::temp_dir::TempDir::new_canonical("command-generics-native");
        let program = output.join(format!("program{}", std::env::consts::EXE_SUFFIX));
        project::with_authenticated_project(&project.join("semaprax.toml"), |snapshot| {
            snapshot.build_native(&program)
        })
        .unwrap();
        // The v4 executable runs `main`; only v5 has the native adapter.
        let cases: &[(&str, i32, &[u8])] = if command {
            &[("", 0, input), ("x", 1, b"")]
        } else {
            &[("", 0, b"")]
        };
        for (needle, code, stdout) in cases {
            let mut child = spawn_native(
                Command::new(&program)
                    .args(command.then_some(needle))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped()),
            );
            // The v4 executable reads no input and may already have exited.
            let written = child.stdin.take().unwrap().write_all(input);
            assert!(written.is_ok() || !command);
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.code(), Some(*code), "{output:?}");
            if command {
                assert_eq!(output.stdout, *stdout);
            }
        }
    }
}

/// Outside: a contract on a generic function, and a type that the command
/// profile does not have.
#[test]
fn a_command_project_refuses_generic_shapes_outside_its_profile() {
    let contract = APP.replacen(
        "take: bool) -> T\n",
        "take: bool) -> T\n    ensures !take || take\n",
        1,
    );
    let float = APP.replace(
        "    choose<i64>(0, 1, true)\n",
        "    if choose<f64>(0.0, 1.0, true) == 0.0 { 0 } else { 1 }\n",
    );
    for app in [contract, float] {
        assert_ne!(app, APP);
        for fixture in [fixture_v4(), fixture_v5()] {
            let root = generic_project(&fixture, &app);
            let errors =
                project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
                    snapshot.check()
                })
                .unwrap_err();
            assert_eq!(errors[0].code, "SPX-G172", "{errors:?}");
        }
    }
}

const SCALAR_MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"spxgrep\"\nentry = \"spxgrep.app\"\nsources = [\"src/app.spx\", \"src/pick.spx\", \"src/tests.spx\"]\nweb_exports = [\"spxgrep.main\"]\ntests = [\"spxgrep.tests\"]\n";

fn scalar_project(app: &str, pick: &str, tests: &str) -> crate::temp_dir::TempDir {
    let root = crate::temp_dir::TempDir::new_canonical("scalar-generics");
    std::fs::create_dir(root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", SCALAR_MANIFEST),
        ("src/app.spx", app),
        ("src/pick.spx", pick),
        ("src/tests.spx", tests),
    ] {
        std::fs::write(root.join(path), text).unwrap();
    }
    root
}

/// Two modules import one generic function under different names, with a
/// contract, a loop and an operation of the language in its body.
#[test]
fn a_scalar_project_shares_a_generic_function_between_modules() {
    let pick = "module spxgrep.pick;\n\n@id(\"a.pick\")\nfn pick<T>(first: T, second: T, steps: i64) -> T\n    requires steps >= 0\n{\n    let mut chosen = first;\n    let mut step = 0;\n    while step < steps {\n        step = step + 1;\n        chosen = second;\n        0\n    }\n    chosen\n}\n";
    let app = "module spxgrep.app;\nuse function @id(\"a.pick\") from spxgrep.pick as choose;\n\n@id(\"spxgrep.main\")\nfn main() -> i64\n{\n    if choose<bool>(true, false, 1) { 1 } else { choose<i64>(0, 1, 0) }\n}\n";
    let tests = "module spxgrep.tests;\nuse function @id(\"a.pick\") from spxgrep.pick as pick;\n\n@id(\"spxgrep.tests.main\")\nfn main() -> i64\n{\n    pick<i64>(1, 0, 2)\n}\n";
    let root = scalar_project(app, pick, tests);
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let options = project::ProjectExecutionOptions::default();
        for execution in [
            snapshot.execute_entry(&options)?,
            snapshot.execute_test(&options)?,
        ] {
            assert_eq!(
                *execution.outcome(),
                project::ProjectExecutionOutcome::Returned(0)
            );
        }
        let revision = snapshot.retain_revision();
        let number = "semaprax.function-instance.v1:6:a.pick:1:3:i64";
        let flag = "semaprax.function-instance.v1:6:a.pick:1:4:bool";
        assert_eq!(instances(revision.entry_program()), [flag, number]);
        assert_eq!(instances(revision.test_program()), [number]);
        let program = root.join(format!("program{}", std::env::consts::EXE_SUFFIX));
        snapshot.build_native(&program)?;
        assert_eq!(
            spawn_native(&mut Command::new(&program))
                .wait()
                .unwrap()
                .code(),
            Some(0)
        );
        Ok(())
    })
    .unwrap();
}

/// The body is copied into the caller, so it must not name a declaration of its
/// own module.
#[test]
fn an_imported_generic_function_that_calls_its_module_is_refused() {
    let pick = "module spxgrep.pick;\n\n@id(\"a.keep\")\nfn keep<T>(value: T) -> T\n{\n    value\n}\n\n@id(\"a.pick\")\nfn pick<T>(value: T) -> T\n{\n    keep<T>(value)\n}\n";
    let app = "module spxgrep.app;\nuse function @id(\"a.pick\") from spxgrep.pick as pick;\n\n@id(\"spxgrep.main\")\nfn main() -> i64\n{\n    pick<i64>(0)\n}\n";
    let tests =
        "module spxgrep.tests;\n\n@id(\"spxgrep.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let root = scalar_project(app, pick, tests);
    let errors = project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        snapshot.check()
    })
    .unwrap_err();
    assert_eq!(errors[0].code, "SPX-G172", "{errors:?}");
    let help = errors[0].help.as_deref().unwrap();
    assert!(help.contains("names no function of a module"), "{help}");
}

/// The scalar profile shares the order of the instances: that of the function
/// identities, not that of the modules.
#[test]
fn a_scalar_project_links_generics_of_modules_in_another_order_than_their_identities() {
    let app = "module spxgrep.app;\nuse function @id(\"a.pick.length\") from spxgrep.pick as length;\n\n@id(\"spxgrep.choose\")\nfn choose<T>(first: T, second: T, take: bool) -> T\n{\n    if take { first } else { second }\n}\n\n@id(\"spxgrep.main\")\nfn main() -> i64\n{\n    choose<i64>(length(0, true), 1, true)\n}\n";
    let pick = PICK
        .replace("usize>", "i64>")
        .replace("1usize", "1")
        .replace("usize", "i64");
    let tests =
        "module spxgrep.tests;\n\n@id(\"spxgrep.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let root = scalar_project(app, &pick, tests);
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        let execution = snapshot.execute_entry(&project::ProjectExecutionOptions::default())?;
        assert_eq!(
            *execution.outcome(),
            project::ProjectExecutionOutcome::Returned(0)
        );
        Ok(())
    })
    .unwrap();
}
