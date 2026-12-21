//! Exercise the two emitted artifacts directly. No CLI interpreter preflight.
use crate::{backend_tools, piped_command, temp_dir::TempDir};
use semaprax::hosted_interpreter::{
    CommandEffectLimits, EffectLimit, HostedCommandBudget, HostedPublicationPolicy,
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
    let p = program();
    for (b, code) in cases() {
        let c = codegen::emit_hir_c_with_line_command_frames(&p, ENTRY, &b, &RELEASE).unwrap();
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
                assert_eq!(out.stderr, b"SEMAPRAX language command failed\n");
            }
        }
    }
}

#[test]
fn command_frames_wasm_standalone() {
    if !backend_tools::command_available("node") {
        return;
    }
    let p = program();
    // Observe the module's actual marker before the production host rejects it.
    // A trap or a host-side failure alone cannot satisfy the denial assertions.
    let runner=include_str!("../../src/cli_driver/source_execution/command_policy/policy_wasm.cjs")
        .replace("check(exports.__spx_command_budget_status_v1.value === 0);",
            "process.stderr.write(String(exports.__spx_command_budget_status_v1.value)); check(exports.__spx_command_budget_status_v1.value === 0);");
    for (b, code) in cases() {
        let module = wasm::emit_line_command_frames(&p, ENTRY, &b, &RELEASE).unwrap();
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
