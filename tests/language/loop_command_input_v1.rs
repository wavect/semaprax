//! Immutable argument and borrowed-text input in bounded loop bodies.

use std::path::Path;
use std::process::Command;

use semaprax::{format, graph, hir, parse, verify};

use super::owned_string_loops_v1::support::Fixture;

const SOURCE: &str = r#"
module test.loop_command_input;
permit { fs.read, process.args.read }

@id("loop.read_text")
fn read_text(path: borrow str) -> string
    uses { fs.read }
{
    file_read_text(path)
}

@id("loop.argument")
fn argument(index: usize) -> i64
    uses { process.args.read }
{
    let argument = arg_utf8(index);
    if str_is_empty(argument) { 0 } else { 1 }
}

@id("loop.read_all")
fn read_all() -> i64
    uses { fs.read, process.args.read }
{
    let mut index = 0usize;
    let mut total = 0usize;
    let mut arguments = 0;
    while index < args_len() {
        let kept = "iteration";
        let path = arg_utf8(index);
        let text = read_text(path);
        let view = string_as_str(text);
        let bytes = str_as_bytes(view);
        total = total + byte_len(bytes);
        arguments = arguments + argument(index);
        index = index + 1usize;
        0
    }
    if total == 8usize && arguments == 2 { 0 } else { 2 }
}

@id("loop.argument_failure")
fn argument_failure() -> i64
    uses { process.args.read }
{
    let mut index = 0usize;
    while index <= args_len() {
        let kept = "live-before-lookup";
        let argument = arg_utf8(index);
        let count = str_len_bytes(argument);
        index = index + 1usize;
        0
    }
    0
}

@id("app.main")
fn main() -> i64
    uses { fs.read, process.args.read }
{
    read_all()
}
"#;

#[test]
fn loop_input_round_trips_and_replays_named_views() {
    let program = parse(SOURCE, Path::new("loop-command-input.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let canonical = format::canonical(&program);
    let reparsed = parse(&canonical, Path::new("loop-command-input-canonical.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&reparsed).unwrap()
    );
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
}

#[test]
fn loop_input_executes_with_explicit_arguments_and_files() {
    let mut fixture = Fixture::new(SOURCE);
    fixture.write("one.txt", "abc");
    fixture.write("two.txt", "12345");
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&fixture.root)
        .args(["run", "source.spx", "--", "one.txt", "two.txt"])
        .output()
        .unwrap();
    if cfg!(windows) {
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("file access denied"));
        fixture.cleanup();
        return;
    }
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    fixture.cleanup();
}

#[test]
fn core_wasm_refuses_loop_file_helpers_with_its_stable_profile_diagnostic() {
    let program = parse(SOURCE, Path::new("loop-command-input-wasm.spx")).unwrap();
    let error = semaprax::wasm::internal_strings::emit_module(
        &program,
        &["loop.read_all".to_owned()],
        semaprax::wasm::internal_strings::InternalStringOptions::default(),
    )
    .unwrap_err();
    assert_eq!(error.code, "SPX-W111");
    assert_eq!(
        error.message,
        "function `read_text` uses `fs.read`, which this String profile does not take"
    );
}

#[test]
fn native_loop_input_settles_on_success_and_late_read_failure() {
    if cfg!(windows) || Command::new("clang").arg("--version").output().is_err() {
        return;
    }
    let program = parse(SOURCE, Path::new("loop-command-input-native.spx")).unwrap();
    let generated = semaprax::codegen::emit_c_with_source_command(&program).unwrap();
    let mut probe = format!(
        "#define _DARWIN_C_SOURCE 1\n#define _POSIX_C_SOURCE 200809L\n{}\n{}\n{generated}\n#undef malloc\n#undef free\nint main(void) {{\n(void)spx_source_command_usage_v1; (void)spx_source_command_published_v1;\nREQUIRE(fixture_binary_stdout());\nstruct spx_language_command_input_v1 input={{0}};\ninput.argument_count=2;\ninput.arguments[0]=(spx_str_v1){{.data=(const uint8_t*)\"one.txt\",.len=7}};\ninput.arguments[1]=(spx_str_v1){{.data=(const uint8_t*)\"two.txt\",.len=7}};\nREQUIRE(spx_language_command_input_is_valid_v1(&input));\nstruct spx_source_command_state_v1 state={{0}};\nstate.command.input=&input;\nstate.file_root=open(\".\",O_RDONLY|O_DIRECTORY|O_CLOEXEC);\nREQUIRE(state.file_root>=0);\nstruct spx_status_entry entries[32];\nstruct spx_context context={{0}};\nREQUIRE(spx_context_init(&context,19,entries,32,NULL,NULL,&state));\n",
        include_str!("../support/native_fixture_stdio.c"),
        include_str!("../native_owned_utf8_settlement_v1/allocations.c")
    );
    for (id, domain, code) in [
        ("loop.read_all", "", 0),
        ("loop.argument_failure", "semaprax.command-input.v1", 1),
        ("loop.read_all", "semaprax.filesystem.v1", 2),
    ] {
        let symbol = crate::native_names::declaration(id);
        if domain == "semaprax.filesystem.v1" {
            probe.push_str(
                "input.arguments[1]=(spx_str_v1){.data=(const uint8_t*)\"missing.txt\",.len=11};\n",
            );
        }
        probe.push_str(&format!(
            r#"
{{
    int64_t value=INT64_MIN;
    spx_status_token token={symbol}(&context,&value);
    if({code}==0) {{ REQUIRE(token==0 && value==0); }}
    else {{
        REQUIRE(token!=0 && value==INT64_MIN);
        const struct spx_normalized_status *status=spx_status_resolve(&context,token);
        REQUIRE(status!=NULL && strcmp(status->domain_id,"{domain}")==0 && status->code=={code});
    }}
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
}}
"#
        ));
    }
    probe.push_str("REQUIRE(close(state.file_root)==0); return 0; }\n");
    let mut fixture = Fixture::new(SOURCE);
    fixture.write("one.txt", "abc");
    fixture.write("two.txt", "12345");
    for optimization in ["-O0", "-O2"] {
        assert_eq!(fixture.native(&probe, optimization), "");
    }
    fixture.cleanup();
}

#[test]
fn loop_input_preserves_effect_ownership_and_single_read_refusals() {
    for (source, expected) in [
        (
            SOURCE.replace(
                "uses { fs.read, process.args.read }",
                "uses { process.args.read }",
            ),
            "SPX-E102",
        ),
        (
            SOURCE.replace(
                "let view = string_as_str(text);",
                "let view = string_as_str(\"temporary\");",
            ),
            "SPX-T266",
        ),
        (
            SOURCE.replace(
                "let path = arg_utf8(index);",
                "let path = arg_utf8(index); let data = stdin_read();",
            ),
            "SPX-T270",
        ),
        (
            SOURCE.replace(
                "let view = string_as_str(text);",
                "let view = string_as_str(text); let stolen = text;",
            ),
            "SPX-T265",
        ),
    ] {
        let program = parse(&source, Path::new("loop-command-input-refused.spx")).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == expected),
            "expected {expected}: {diagnostics:?}"
        );
    }
    let effectful = r#"module test.loop_write;
permit { process.stdin.read }
@id("write.helper") fn helper(value: i64) -> i64 uses { process.stdin.read } { value }
@id("app.main") fn main() -> i64 uses { process.stdin.read } {
    let mut index = 0;
    while index < 2 { index = helper(index + 1); 0 }
    index
}
"#;
    let program = parse(effectful, Path::new("loop-write-refused.spx")).unwrap();
    assert!(verify::verify(&program).iter().any(|diagnostic| {
        diagnostic.code == "SPX-T252"
            && diagnostic
                .message
                .contains("only read arguments, files or the environment")
    }));
}

#[test]
fn hostile_loop_views_cannot_forge_operation_projection_or_ownership() {
    let program = parse(SOURCE, Path::new("loop-command-input-hostile.spx")).unwrap();
    let baseline = hir::resolve(&program).unwrap();
    for mutation in 0..3 {
        let mut hostile = baseline.clone();
        let function = hostile
            .functions
            .iter_mut()
            .find(|function| function.id.as_str() == "loop.read_all")
            .unwrap();
        let hir::ResolvedExprKind::Block { statements, .. } = &mut function.body.kind else {
            unreachable!()
        };
        let hir::ResolvedStatement::While { body, .. } = statements
            .iter_mut()
            .find(|statement| matches!(statement, hir::ResolvedStatement::While { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        let hir::ResolvedExprKind::Block { statements, .. } = &mut body.kind else {
            unreachable!()
        };
        let hir::ResolvedStatement::Let { value, .. } = &mut statements[3] else {
            unreachable!()
        };
        let hir::ResolvedExprKind::BorrowPlace { operation, place } = &mut value.kind else {
            unreachable!()
        };
        match mutation {
            0 => *operation = hir::DeclarationId::new("forged.string.view"),
            1 => place
                .projections
                .push(hir::PlaceProjection::Field(hir::DeclarationId::new(
                    "forged.field",
                ))),
            2 => value.ownership = hir::OwnershipMode::Own,
            _ => unreachable!(),
        }
        assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
    }
}

/// `args_len` cannot fail, so the cleanup plan has no failure exit for it. The
/// native backend asked for one as soon as a loop could leave early (#2973).
const EXITS: &str = r#"module test.loop_exits;
permit { process.args.read, process.stdout.write }

@id("exits.skip")
fn skip() -> i64
    uses { process.args.read }
{
    let mut n = 0;
    for i in 0usize..args_len() {
        if i == 1usize { continue; }
        let v = arg_utf8(i);
        n += str_len_bytes(v);
        if args_len() > i { n += 100; }
    }
    n
}

@id("exits.stop")
fn stop() -> i64
    uses { process.args.read }
{
    let mut n = 0;
    let mut kept = "";
    for i in 0usize..args_len() {
        if i == 2usize { break; }
        kept += arg_utf8(i);
        if args_len() == 3usize { n += 10; }
    }
    if args_len() == 3usize { n += string_len(kept); }
    n
}

@id("exits.leave")
fn leave(at: usize) -> i64
    uses { process.args.read }
{
    let mut i = 0usize;
    while i < args_len() {
        let text = string_from_str(arg_utf8(i));
        if i == at { return string_len(text) * 1000; }
        i = i + 1usize;
    }
    let count = args_len();
    i64_from_usize(count)
}

@id("app.main")
fn main() -> i64
    uses { process.args.read, process.stdout.write }
{
    println(string_from_i64(skip()));
    println(string_from_i64(stop()));
    println(string_from_i64(leave(1usize)));
    println(string_from_i64(leave(9usize)));
    FAILURE
}
"#;

fn run_exits(failure: &str, native: bool) -> (Option<i32>, String, String) {
    let mut fixture = Fixture::new(&EXITS.replace("FAILURE", failure));
    fixture.write("unused.txt", "");
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.current_dir(&fixture.root).arg("run");
    if native {
        command.arg("--native");
    }
    let output = command
        .args(["source.spx", "--", "ab", "c", "def"])
        .output()
        .unwrap();
    fixture.cleanup();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn argument_input_after_an_early_loop_exit_agrees_on_both_engines() {
    let engines: &[bool] = if crate::backend_tools::command_available("clang") {
        &[false, true]
    } else {
        &[false]
    };
    for &native in engines {
        let (code, stdout, stderr) = run_exits("0", native);
        assert_eq!(code, Some(0), "native={native}: {stderr}");
        let lines = "205\n23\n1000\n3\n";
        assert_eq!(stdout, lines, "native={native}");
        // The failing read after the exits keeps the lines before it (#3039).
        let (code, stdout, stderr) = run_exits("leave(9usize) / (skip() - 205)", native);
        assert_eq!((code, stdout.as_str()), (Some(1), lines), "native={native}");
        assert!(!stderr.contains("SPX-B103"), "{stderr}");
        let late = "    for i in 0usize..9usize {\n        if i < 3usize { continue; }\n        let v = arg_utf8(i);\n        println(v);\n    }\n    0";
        let (code, stdout, stderr) = run_exits(late, native);
        assert_eq!((code, stdout.as_str()), (Some(1), lines), "native={native}");
        assert!(
            stderr.contains("semaprax.command-input.v1"),
            "native={native}: {stderr}"
        );
    }
}

/// The same shape as a line command, the profile that has arguments on Core
/// Wasm.
#[test]
fn argument_count_after_continue_agrees_on_core_wasm() {
    let source = r#"module test.loop_wasm;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

// The profile requires a range and an append; nine arguments never arrive.
@id("exits.echo")
fn echo() -> bool
    uses { process.stdin.read, process.stdout.write }
{
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, byte_len(input));
    stdout_append(view) == 0usize
}

@id("exits.run")
fn run() -> bool
    uses { process.args.read, process.stdin.read, process.stdout.write }
{
    let mut n = 0;
    for i in 0usize..args_len() {
        if i == 1usize { continue; }
        let v = arg_utf8(i);
        n += 1 + str_len_bytes(v);
        if args_len() == 3usize { n += 10; }
    }
    if args_len() == 9usize { echo() } else { n == 22 }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let program = hir::resolve(&parse(source, Path::new("loop-wasm.spx")).unwrap()).unwrap();
    let input = semaprax::hosted_interpreter::HostedCommandInput {
        arguments: vec![String::new(); 3],
        stdin: Vec::new(),
    };
    let interpreted = semaprax::hosted_interpreter::execute_language_command(
        &program,
        "exits.run",
        &input,
        50_000,
    )
    .unwrap();
    assert_eq!(
        interpreted.evaluation.outcome,
        semaprax::interpreter::CommandEvaluationOutcome::ReturnedBool(true)
    );
    semaprax::codegen::emit_hir_c_with_line_command_io(&program, "exits.run").unwrap();
    let wasm = semaprax::wasm::emit_line_command_budget(&program, "exits.run", &Default::default())
        .unwrap();
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let directory = crate::temp_dir::TempDir::new("loop-command-wasm");
    std::fs::write(directory.join("app.wasm"), wasm).unwrap();
    let script = r#"import fs from 'node:fs';
const refuse=()=>{throw Error('unexpected operation')};
let memory;
const env={spx_add:(a,b)=>a+b,spx_sub:(a,b)=>a-b,spx_mul:(a,b)=>a*b,spx_div:refuse,spx_rem:refuse,spx_neg:refuse,spx_contract_fail:refuse,spx_bytes_copy:refuse,spx_bytes_get:refuse,spx_bytes_drop:refuse,spx_bytes_as_slice:c=>c,spx_command_args_len_v1:()=>3n,spx_command_arg_utf8_v1:(i,p)=>{if(i===1n||i>2n)return 1;new DataView(memory.buffer).setBigInt64(p,0n,true);return 0},spx_command_stdin_read_v1:refuse,spx_command_owned_bytes_validate_v1:refuse};
const {instance}=await WebAssembly.instantiate(fs.readFileSync('app.wasm'),{env});
memory=instance.exports.memory;
const run=instance.exports['spx_data_'+Buffer.from('exits.run').toString('hex')];
console.log([run(),run()].join(' '),instance.exports.__spx_data_status_v1.value);
"#;
    std::fs::write(directory.join("run.mjs"), script).unwrap();
    let output = Command::new("node")
        .current_dir(&*directory)
        .arg("run.mjs")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1 1 0\n",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
