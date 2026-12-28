//! Exercise the two emitted artifacts directly. No CLI interpreter preflight.
use crate::{backend_tools, piped_command, temp_dir::TempDir};
use semaprax::hosted_interpreter::{
    execute_language_command_budgeted, BudgetFailureKind, CommandEffectLimits, EffectLimit,
    HostedCommandBudget, HostedCommandInput, HostedPublicationPolicy,
};
use semaprax::{codegen, hir, parse, verify, wasm};
use std::path::Path;
use std::process::Command;

const ENTRY: &str = "line.run";
const RELEASE: HostedPublicationPolicy = HostedPublicationPolicy {
    allow_stdout: true,
    allow_stderr: true,
    max_stdout_bytes: Some(64),
    max_stderr_bytes: Some(0),
    max_total_bytes: Some(64),
};

fn program() -> hir::ResolvedProgram {
    let source = include_str!("../fixtures/command-policy/echo.spx")
        .replace("stdout_append(view)", "helper(view)")
        .replace(
            "@id(\"line.run\")",
            r#"@id("line.helper")
fn helper(view: borrow Slice<u8>) -> usize uses { process.stdout.write } { stdout_append(view) }

@id("line.run")"#,
        );
    let ast = parse(&source, Path::new("frames.spx")).unwrap();
    let errors = verify::verify(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    hir::resolve(&ast).unwrap()
}

const PICK_USIZE: &str = "semaprax.function-instance.v1:9:line.pick:1:5:usize";

/// The echo command whose written lengths pass a generic call.
fn generic_program() -> hir::ResolvedProgram {
    let source = include_str!("../fixtures/command-policy/echo.spx")
        .replace(
            "stdout_append(view)",
            "pick<usize>(stdout_append(view), 0usize, true)",
        )
        .replace(
            "@id(\"line.run\")",
            r#"@id("line.pick")
fn pick<T>(first: T, second: T, take: bool) -> T { if take { first } else { second } }

@id("line.run")"#,
        );
    let ast = parse(&source, Path::new("generic-frames.spx")).unwrap();
    let errors = verify::verify(&ast);
    assert!(errors.is_empty(), "{errors:?}");
    hir::resolve(&ast).unwrap()
}

/// A generic function has no effects: arguments are charged to the caller, so
/// a frame of an instance sees no operation of its own.
fn instance_cases() -> Vec<(HostedCommandBudget, u8)> {
    let budget = |minimum, maximum| {
        let mut budget = HostedCommandBudget::default();
        budget.functions.insert(
            PICK_USIZE.into(),
            CommandEffectLimits {
                stdout_write: EffectLimit { minimum, maximum },
                ..CommandEffectLimits::default()
            },
        );
        budget
    };
    let mut both = budget(0, Some(0));
    both.functions.insert(
        ENTRY.into(),
        CommandEffectLimits {
            stdout_write: EffectLimit {
                minimum: 0,
                maximum: Some(1),
            },
            ..CommandEffectLimits::default()
        },
    );
    vec![(budget(0, Some(0)), 0), (budget(1, None), 7), (both, 3)]
}

#[test]
fn a_budget_names_one_generic_instance_on_the_interpreter() {
    let p = generic_program();
    let run = |budget| {
        execute_language_command_budgeted(
            &p,
            ENTRY,
            &HostedCommandInput {
                arguments: Vec::new(),
                stdin: b"ab".to_vec(),
            },
            10_000,
            budget,
        )
    };
    for (budget, code) in instance_cases() {
        let result = run(budget).unwrap();
        assert_eq!(result.completed, code == 0, "{result:?}");
        let failure = result.budget.failure.as_ref();
        match code {
            0 => assert_eq!(result.command.stdout, b"abab"),
            3 => assert_eq!(failure.unwrap().function.as_deref(), Some(ENTRY)),
            _ => {
                assert_eq!(failure.unwrap().function.as_deref(), Some(PICK_USIZE));
                assert_eq!(failure.unwrap().kind, BudgetFailureKind::Minimum);
                assert!(result.command.stdout.is_empty());
            }
        }
    }
    // The template and an instance that no call makes are no scope.
    for (id, message) in [
        ("line.pick", PICK_USIZE),
        (
            "semaprax.function-instance.v1:9:line.pick:1:4:bool",
            "not an admitted",
        ),
    ] {
        let mut budget = HostedCommandBudget::default();
        budget
            .functions
            .insert(id.into(), CommandEffectLimits::default());
        let error = run(budget.clone()).unwrap_err();
        assert!(error[0].message.contains(message), "{error:?}");
        assert!(
            codegen::emit_hir_c_with_line_command_frames(&p, ENTRY, &budget, &RELEASE).is_err()
        );
        assert!(wasm::emit_line_command_frames(&p, ENTRY, &budget, &RELEASE).is_err());
    }
    // A forged instance under the named identity never runs.
    let mut hostile = generic_program();
    hostile.function_instances[0].type_arguments = vec![hir::ResolvedType::Bool];
    let (budget, _) = instance_cases().remove(0);
    let emitted = codegen::emit_hir_c_with_line_command_frames(&hostile, ENTRY, &budget, &RELEASE);
    assert_eq!(emitted.unwrap_err().code, "SPX-H006");
    let emitted = wasm::emit_line_command_frames(&hostile, ENTRY, &budget, &RELEASE);
    assert_eq!(emitted.unwrap_err().code, "SPX-H006");
}

fn frame(parent: (u64, Option<u64>), child: (u64, Option<u64>)) -> HostedCommandBudget {
    let mut budget = HostedCommandBudget::default();
    for (name, (minimum, maximum)) in [(ENTRY, parent), ("line.helper", child)] {
        budget.functions.insert(
            name.into(),
            CommandEffectLimits {
                stdout_write: EffectLimit { minimum, maximum },
                ..CommandEffectLimits::default()
            },
        );
    }
    budget
}

// Each helper runs once per write. A child ceiling must be restored on return,
// while the enclosing charge persists across siblings. Empty writes still count.
fn cases() -> Vec<(HostedCommandBudget, u8)> {
    let mut invocation = frame((0, None), (1, Some(1)));
    invocation.invocation.stdout_write.maximum = Some(1);
    vec![
        (frame((2, None), (1, None)), 0),
        (frame((2, Some(2)), (1, Some(1))), 0),
        (frame((0, Some(1)), (0, Some(u64::MAX))), 3),
        (frame((0, None), (0, Some(0))), 3),
        (frame((0, None), (2, None)), 7),
        (frame((3, None), (0, None)), 7),
        (invocation, 3),
    ]
}

#[test]
fn command_frames_preserve_legacy_bytes_and_reject_invalid_scope() {
    let p = program();
    let mut b = HostedCommandBudget::default();
    assert_eq!(
        codegen::emit_hir_c_with_line_command_frames(&p, ENTRY, &b, &RELEASE).unwrap(),
        codegen::emit_hir_c_with_line_command_policy(&p, ENTRY, &b.invocation, &RELEASE).unwrap()
    );
    assert_eq!(
        wasm::emit_line_command_frames(&p, ENTRY, &b, &RELEASE).unwrap(),
        wasm::emit_line_command_policy(&p, ENTRY, &b.invocation, &RELEASE).unwrap()
    );
    let refused = |b: &HostedCommandBudget| {
        assert!(codegen::emit_hir_c_with_line_command_frames(&p, ENTRY, b, &RELEASE).is_err());
        assert!(wasm::emit_line_command_frames(&p, ENTRY, b, &RELEASE).is_err());
    };
    b.functions
        .insert("line.missing".into(), CommandEffectLimits::default());
    refused(&b);
    refused(&frame((0, None), (2, Some(1))));
    refused(&HostedCommandBudget {
        max_events: 1,
        ..Default::default()
    });
}

#[test]
fn command_frames_native_standalone() {
    if !backend_tools::command_available("clang") {
        return;
    }
    native_cases(&program(), cases());
    native_cases(&generic_program(), instance_cases());
}

fn native_cases(p: &hir::ResolvedProgram, cases: Vec<(HostedCommandBudget, u8)>) {
    for (b, code) in cases {
        let c = codegen::emit_hir_c_with_line_command_frames(p, ENTRY, &b, &RELEASE).unwrap();
        let scratch = TempDir::new("command-frames");
        let binary = scratch
            .path()
            .join(format!("frames{}", std::env::consts::EXE_SUFFIX));
        codegen::compile_native_executable(&c, &binary).unwrap();
        for input in [b"ab".as_slice(), b""] {
            let (out, sent) = piped_command::run(&mut Command::new(&binary), input);
            sent.unwrap();
            if code == 0 {
                assert!(out.status.success(), "{out:?} {b:?}");
                assert_eq!(out.stdout, input.repeat(2));
                assert!(out.stderr.is_empty());
            } else {
                assert_eq!(out.status.code(), Some(2), "{out:?} {b:?}");
                assert!(out.stdout.is_empty());
                // The sentence, and the budget status that ended the command.
                assert_eq!(
                    String::from_utf8(out.stderr).unwrap(),
                    format!("SEMAPRAX language command failed\n  language status semaprax.status.v1/semaprax.command-budget.v1/{code}\n")
                );
            }
        }
    }
}

#[test]
fn command_frames_wasm_standalone() {
    if !backend_tools::command_available("node") {
        return;
    }
    wasm_cases(&program(), cases());
    wasm_cases(&generic_program(), instance_cases());
}

fn wasm_cases(p: &hir::ResolvedProgram, cases: Vec<(HostedCommandBudget, u8)>) {
    // Observe the module's actual marker before the production host rejects it.
    // A trap or a host-side failure alone cannot satisfy the denial assertions.
    let runner=include_str!("../../src/cli_driver/source_execution/command_policy/policy_wasm.cjs")
        .replace("check(exports.__spx_command_budget_status_v1.value === 0);",
            "process.stderr.write(String(exports.__spx_command_budget_status_v1.value)); check(exports.__spx_command_budget_status_v1.value === 0);");
    for (b, code) in cases {
        let module = wasm::emit_line_command_frames(p, ENTRY, &b, &RELEASE).unwrap();
        for input in [b"ab".as_slice(), b""] {
            let meta = br#"["line.run",[]]"#;
            let mut frame = Vec::new();
            for len in [meta.len(), module.len()] {
                frame.extend_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
            }
            frame.extend_from_slice(meta);
            frame.extend_from_slice(&module);
            frame.extend_from_slice(input);
            let mut node = Command::new("node");
            node.env_remove("NODE_OPTIONS")
                .args(["--input-type=commonjs", "-e", &runner]);
            let (out, sent) = piped_command::run(&mut node, &frame);
            sent.unwrap();
            assert_eq!(out.stderr, code.to_string().as_bytes(), "{out:?} {b:?}");
            if code == 0 {
                assert!(out.status.success());
                let mut expected = vec![
                    1,
                    u8::try_from(input.len() * 2).unwrap(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ];
                expected.extend_from_slice(&input.repeat(2));
                assert_eq!(out.stdout, expected);
            } else {
                assert_eq!(out.status.code(), Some(2));
                assert!(out.stdout.is_empty());
            }
        }
    }
}
