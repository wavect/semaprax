//! No safe program ends its process at a limit of the runtime. Each program
//! here reached an abort, a lost interpreter or an "impossible" state before.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::long_writes::COUNTER;
use crate::temp_dir::TempDir;
use semaprax::{codegen, hir};
use std::process::{Command, Output};

/// 256 KiB of text, and views of it.
const LONG_TEXT: &str = "    let mut text = \"x\";\n    for i in 0..18 {\n        let twin = string_from_str(string_as_str(text));\n        text += twin;\n    }\n    let view = string_as_str(text);\n    let raw = str_as_bytes(view);\n";

pub(crate) fn interpret(source: &str) -> Output {
    let dir = TempDir::new("runtime-limits");
    std::fs::write(dir.join("app.spx"), source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(&dir)
        .args(["run", "app.spx", "--max-steps", "10000000"])
        .output()
        .unwrap()
}

pub(crate) fn resolve(source: &str) -> hir::ResolvedProgram {
    let program =
        semaprax::check(source, "limits.spx").unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    hir::resolve(&program).unwrap()
}

/// Both engines end `source` with `status`, and native code frees everything.
pub(crate) fn refuse(label: &str, source: &str, status: &str) {
    let out = interpret(source);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{label}: {out:?}");
    assert!(stderr.contains(status), "{label}: {stderr}");
    if command_available("clang") {
        let c = codegen::emit_hir_c(&resolve(source)).unwrap();
        let binary = Binary::program(label, &format!("{COUNTER}{c}"), Some("-O0"));
        let out = binary.command().output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(73), "{label}: {out:?}");
        assert!(stderr.contains(status), "{label}: {stderr}");
        assert!(
            crate::long_writes::without_live_report(&stderr).is_some(),
            "{label}: {stderr}"
        );
    }
}

/// A copy of a text view over 128 KiB has the status of a buffer over its bound.
#[test]
fn a_copy_of_a_long_text_view_ends_with_the_buffer_capacity_status() {
    for (label, exit) in [
        ("copy", ""),
        (
            "copy_exact",
            "    for i in 0..3 { if i == 1 { continue; } else { } }\n",
        ),
    ] {
        let source = format!("module app.main;\n@id(\"app.size\")\nfn size(bytes: borrow Slice<u8>) -> usize {{\n    if byte_len(bytes) > 1usize {{\n        let kept = bytes_copy(byte_range(bytes, 0usize, 2usize));\n        let all = bytes_copy(bytes);\n        byte_len(bytes_as_slice(all)) + byte_len(bytes_as_slice(kept))\n    }} else {{ 0usize }}\n}}\n@id(\"main\")\nfn main() -> i64 {{\n{LONG_TEXT}{exit}    i64_from_usize(size(raw))\n}}\n");
        refuse(label, &source, "semaprax.byte-buffer.v1/2");
        let short = source.replace("0..18", "0..17");
        let out = interpret(&short);
        assert_eq!(out.stdout, b"131074\n", "{out:?}");
    }
}

/// A refused copy also releases a call argument or a record field that waits
/// for it. The plan names no exit there, because `bytes_copy` cannot fail.
#[test]
fn a_refused_copy_releases_the_operand_that_waits_for_it() {
    for (label, body) in [
        ("copy_argument", "    keep(\"name\", bytes_copy(raw))\n"),
        ("copy_field", "    let held = Held { name: \"name\", data: bytes_copy(raw) };\n    string_len(held.name)\n"),
    ] {
        for exit in ["", "    for i in 0..3 { if i == 1 { continue; } else { } }\n"] {
            let source = format!("module app.main;\n@id(\"app.held\")\nrecord Held {{\n    @id(\"app.held.name\") name: string,\n    @id(\"app.held.data\") data: Bytes,\n}}\n@id(\"app.keep\")\nfn keep(name: string, data: own Bytes) -> i64 {{\n    string_len(name) + i64_from_usize(byte_len(bytes_as_slice(data)))\n}}\n@id(\"main\")\nfn main() -> i64 {{\n{LONG_TEXT}{exit}{body}}}\n");
            refuse(label, &source, "semaprax.byte-buffer.v1/2");
        }
    }
}

/// A view of a text up to 1 MiB passes through a `Slice` parameter in the
/// resource profiles, and a copy of it is refused there too.
#[cfg(unix)]
#[test]
fn a_long_text_view_passes_through_a_slice_parameter_in_a_resource_command() {
    if !command_available("clang") {
        return;
    }
    for (label, call, code) in [
        ("slice_len", "part(raw)", 0),
        ("slice_append", "send(raw)", 0),
        ("slice_copy", "copy(raw)", 1),
    ] {
        let source = format!("module app.main;\npermit {{ fs.read, process.args.read, process.stdout.write }}\n@id(\"app.part\")\nfn part(v: borrow Slice<u8>) -> usize {{\n    let tail = byte_range(v, 200000usize, 200100usize);\n    let seen = match byte_get(v, 200000usize) {{ Option::Some {{ value }} => 1usize, Option::None {{}} => 0usize, }};\n    byte_len(v) + byte_len(tail) - 100usize + seen - 1usize\n}}\n@id(\"app.send\")\nfn send(v: borrow Slice<u8>) -> usize\n    uses {{ process.stdout.write }}\n{{\n    stdout_append(v)\n}}\n@id(\"app.copy\")\nfn copy(v: borrow Slice<u8>) -> usize {{\n    let all = bytes_copy(v);\n    byte_len(bytes_as_slice(all))\n}}\n@id(\"main\")\nfn main() -> i64\n    uses {{ fs.read, process.args.read, process.stdout.write }}\n{{\n    if args_len() == 1usize {{\n        let read = file_read_text(arg_utf8(0usize));\n        2\n    }} else {{\n    {LONG_TEXT}        let size = {call};\n        let sent = send(raw);\n        if size == 262144usize {{ 0 }} else {{ 3 }}\n    }}\n}}\n");
        let c = codegen::emit_hir_c_with_selected_file_resource_command(&resolve(&source)).unwrap();
        let binary = Binary::program(label, &format!("{COUNTER}{c}"), Some("-O0"));
        let out = binary.command().output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code() == Some(0), code == 0, "{label}: {stderr}");
        assert!(out.status.code().is_some(), "{label}: {stderr}");
        assert_eq!(out.stdout.is_empty(), code != 0, "{label}");
        assert!(
            crate::long_writes::without_live_report(&stderr).is_some(),
            "{label}: {stderr}"
        );
    }
}

/// The rendered arguments of a failed contract are cut, not the process.
#[test]
fn a_contract_failure_with_many_arguments_keeps_its_status() {
    let params = (0..40).map(|at| format!("a{at}: i64")).collect::<Vec<_>>();
    let values = vec!["-9223372036854775807"; 40].join(", ");
    let source = format!(
        "module app.main;\n@id(\"app.f\")\nfn f({}) -> i64 requires a0 > 0 {{ a0 }}\n@id(\"main\")\nfn main() -> i64 {{ f({values}) }}\n",
        params.join(", ")
    );
    let out = interpret(&source);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    if command_available("clang") {
        let c = codegen::emit_hir_c(&resolve(&source)).unwrap();
        let binary = Binary::program("many_arguments", &c, Some("-O0"));
        let out = binary.command().output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(70), "{stderr}");
        assert!(stderr.contains("a0 = -9223372036854775807, a1"), "{stderr}");
        assert!(stderr.lines().any(|line| line.ends_with("...")), "{stderr}");
    }
}

#[test]
fn a_list_over_its_length_limit_has_one_status_on_both_engines() {
    let chain = |calls: usize| {
        (0..calls)
            .map(|at| format!("    let l{} = grow(204, l{at});\n", at + 1))
            .collect::<String>()
    };
    let source = |calls| {
        format!("module app.main;\n@id(\"app.grow\")\nfn grow(n: i64, l: List<i64>) -> List<i64> {{ if n == 0 {{ l }} else {{ grow(n - 1, list_cons(n, l)) }} }}\n@id(\"main\")\nfn main() -> i64 {{\n    let l0 = list_nil();\n{}    0\n}}\n", chain(calls))
    };
    let out = interpret(&source(40));
    assert_eq!(out.stdout, b"0\n", "{out:?}");
    refuse("list_limit", &source(41), "semaprax.runtime.v1/2");
}

/// 250 calls, each inside an expression of 100 levels. Levels with larger host
/// frames may end at the frame limit earlier, but never end the process.
#[test]
fn the_interpreter_reaches_the_frame_limit_inside_deep_expressions() {
    let source = |calls: usize| {
        format!(
            "module app.main;\n@id(\"app.f\")\nfn f(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ {}f(n - 1){} }} }}\n@id(\"main\")\nfn main() -> i64 {{ f({calls}) }}\n",
            "(".repeat(100),
            " + 1)".repeat(100)
        )
    };
    let out = interpret(&source(250));
    assert_eq!(out.stdout, b"25000\n", "{out:?}");
    let out = interpret(&source(300));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("256-frame call-depth limit"),
        "{out:?}"
    );
    let nested = format!(
        "module app.main;\n@id(\"app.f\")\nfn f(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ {}f(n - 1){} }} }}\n@id(\"main\")\nfn main() -> i64 {{ f(254) }}\n",
        "match n { 0 => 1, _ => 1 + ".repeat(58),
        ", }".repeat(58)
    );
    // A program with effects is evaluated on the command's own thread.
    let printed = nested
        .replace(
            "app.main;\n",
            "app.main;\npermit { process.stdout.write }\n",
        )
        .replace(
            "i64 { f(254)",
            "i64 uses { process.stdout.write } { println(\"x\"); f(254) % 2",
        );
    for source in [nested, printed] {
        let out = interpret(&source);
        let stderr = String::from_utf8_lossy(&out.stderr);
        // An unoptimized build ends here; it names the depth and not the limit.
        assert!(
            out.status.success()
                || out.status.code() == Some(1)
                    && stderr
                        .contains("execution ran out of evaluation stack space at call depth ")
                    && !stderr.contains("exceeded the 256-frame"),
            "{out:?}"
        );
    }
}
