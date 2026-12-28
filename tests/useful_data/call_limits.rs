//! One call-depth rule bounds stack and live vectors on every engine.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::long_writes::COUNTER;
use crate::runtime_limits::{interpret, refuse, resolve};
use crate::temp_dir::TempDir;
use semaprax::{codegen, wasm};
use std::path::Path;
use std::process::Command;

/// A record anywhere selects the aggregate Core Wasm emitter.
const RECORD: &str =
    "@id(\"app.Pair\")\nrecord Pair {\n    @id(\"app.Pair.left\") left: i64,\n}\n\n";

fn program(before: &str, body: &str, calls: usize) -> String {
    format!("module app.main;\n\n{before}@id(\"app.f\")\nfn f(n: i64) -> i64\n{{\n{body}}}\n\n@id(\"main\")\nfn main() -> i64\n{{\n    f({calls})\n}}\n")
}

/// `locals` values that stay live over the call.
fn wide(locals: usize) -> String {
    let lets = (0..locals)
        .map(|at| format!("    let a{at} = n + {at};\n"))
        .collect::<String>();
    let sums = (0..locals / 50)
        .map(|row| {
            let terms = (row * 50..row * 50 + 50).map(|at| format!("a{at}"));
            format!(
                "    let s{row} = {};\n",
                terms.collect::<Vec<_>>().join(" + ")
            )
        })
        .collect::<String>();
    format!("{lets}    let rest = if n == 0 {{ 0 }} else {{ f(n - 1) }};\n{sums}    rest + s0 % 2 + 1\n")
}

fn web(source: &str, expected: &str) {
    if !command_available("node") {
        return;
    }
    let dir = TempDir::new("call-limits-web");
    let checked = semaprax::check(source, "limits.spx").unwrap();
    wasm::build_web(&checked, &dir.join("web")).unwrap();
    // Give the host the documented 8 MiB stack so the program reaches
    // its semantic call-depth boundary even under baseline Wasm compilation.
    let out = Command::new("node")
        .args([
            "-e",
            r#"
          const { Worker } = require("node:worker_threads");
          const worker = new Worker(process.argv[1], {
            argv: process.argv.slice(2), resourceLimits: { stackSizeMb: 8 }
          });
          worker.on("exit", code => { process.exitCode = code; });
        "#,
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs"))
        .arg(dir.join("web"))
        .arg(expected)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{expected}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Every engine returns the same value, and native code frees everything.
fn returns(label: &str, source: &str) -> i64 {
    let out = interpret(source);
    assert!(out.status.success(), "{label}: {out:?}");
    let value = String::from_utf8(out.stdout).unwrap();
    web(source, value.trim());
    let result = value.trim().parse().unwrap();
    if !command_available("clang") {
        return result;
    }
    let c = codegen::emit_hir_c(&resolve(source)).unwrap();
    for optimization in ["-O0", "-O1"] {
        let binary = Binary::program(label, &format!("{COUNTER}{c}"), Some(optimization));
        let out = binary.command().output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{label}: {out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), value, "{stderr}");
        assert!(
            crate::long_writes::without_live_report(&stderr).is_some(),
            "{label}: {stderr}"
        );
    }
    result
}

/// A function of 1000 values takes two frames, one of 2000 takes four. `main`
/// takes one. The last call that fits runs on the host stack; the next ends
/// with the call-depth status, where native code overflowed the stack before.
#[test]
fn a_function_with_a_large_frame_counts_as_several_frames_on_every_engine() {
    for (locals, last) in [(100, 254), (1000, 126), (2000, 62)] {
        for before in ["", RECORD] {
            let source = |calls| program(before, &wide(locals), calls);
            let label = format!("frame_{locals}");
            returns(&label, &source(last));
            refuse(&label, &source(last + 1), "256");
            web(&source(last + 1), "error:call-depth");
        }
    }
}

/// Native code kept at most 64 live vectors. Now the call depth is the limit,
/// as in the interpreter and Core Wasm.
#[test]
fn live_vectors_end_only_at_the_call_depth_limit_on_every_engine() {
    for vectors in [1_i64, 5] {
        let lets = (0..vectors)
            .map(|at| format!("    let v{at} = vec_of<i64>(n, {at});\n"))
            .collect::<String>();
        let sum = (0..vectors)
            .map(|at| format!(" + v{at}[0usize]"))
            .collect::<String>();
        let body =
            format!("{lets}    let rest = if n == 0 {{ 0 }} else {{ f(n - 1) }};\n    rest{sum}\n");
        let label = format!("live_vectors_{vectors}");
        // Each live vector contributes its frame's n, from 254 down to 0.
        assert_eq!(
            returns(&label, &program("", &body, 254)),
            vectors * (254 * 255 / 2)
        );
        let beyond = program("", &body, 255);
        refuse(&label, &beyond, "256");
        web(&beyond, "error:call-depth");
    }
}

/// Hold one vector in each activation, including the base case. The former
/// native table stopped a legal recursion at 65 owners.
#[test]
fn the_sixty_fifth_live_vector_succeeds_on_every_engine() {
    let body = "    let v = vec_of<i64>(n, 1);\n    let rest = if n == 0 { 0 } else { f(n - 1) };\n    rest + v[1usize]\n";
    for count in [64, 65] {
        let source = program("", body, count - 1);
        assert_eq!(returns("live_vectors_boundary", &source), count as i64);
    }
}

/// A text view can exceed the owned byte buffer limit. Only the copy is
/// constrained. Count native allocations on both sides of the boundary.
#[test]
fn copying_a_text_view_at_the_buffer_limit_and_one_byte_over() {
    let source = r#"module app.main;
@id("main") fn main() -> i64 {
    let mut text = "x";
    for i in 0..17 {
        let twin = string_from_str(string_as_str(text));
        text += twin;
    }
    let raw = str_as_bytes(string_as_str(text));
    let kept = bytes_copy(raw);
    i64_from_usize(byte_len(bytes_as_slice(kept)))
}
"#;
    assert_eq!(returns("copy_at_limit", source), 131_072);
    let beyond = source.replace("    let raw =", "    text += \"x\";\n    let raw =");
    refuse("copy_over_limit", &beyond, "semaprax.byte-buffer.v1/2");
    web(&beyond, "error:owned byte buffer capacity exceeded");
}

/// The table of live vectors keeps its size for a program that needs no more.
#[test]
fn a_program_without_recursion_keeps_the_table_of_64_live_vectors() {
    let source = "module app.main;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let v = vec_of<i64>(1, 2);\n    v[0usize]\n}\n";
    let c = codegen::emit_hir_c(&resolve(source)).unwrap();
    assert!(c.contains("#define SPX_VEC_AUTHORITY_CAPACITY UINT32_C(64)\n"));
    assert!(c.contains("if (spx_ctx->call_depth >= SPX_MAX_CALL_DEPTH) {"));
    assert!(!c.contains("spx_ctx->call_depth += "));
}

/// Eight records of eight numbers in a frame, and `before` in front of the call.
fn eight_records(before: &str, value: &str, calls: usize) -> String {
    let fields = (0..8)
        .map(|at| format!("f{at}: i64"))
        .collect::<Vec<_>>()
        .join(", ");
    let lets = (0..8)
        .map(|row| {
            let values = (0..8)
                .map(|at| format!("f{at}: n + {}", row + at))
                .collect::<Vec<_>>()
                .join(", ");
            format!("        let r{row} = Row {{ {values} }};\n")
        })
        .collect::<String>();
    let sum = (0..8)
        .map(|row| format!(" + r{row}.f{row}"))
        .collect::<String>();
    let second = if before.is_empty() { "" } else { SECOND };
    program(
        &format!("@id(\"app.Row\")\nrecord Row {{ {fields} }}\n\n{second}"),
        &format!("    if n == 0 {{ 0 }} else {{\n{lets}{before}        let rest: i64 = f(n - 1);\n        rest{sum}{value}\n    }}\n"),
        calls,
    )
}

const SECOND: &str = "@id(\"app.second\")\nfn second(input: borrow Slice<u8>) -> i64 {\n    let part = byte_range(input, 1usize, 3usize);\n    match byte_get(part, 1usize) { Some(b) => i64_from_u8(b), None => 0, }\n}\n\n";

/// The frames of a Web module had 64 KiB, which holds 63 of these, and ended with a
/// bare trap. Texts, byte ranges and maps take addresses in those frames.
#[test]
fn records_in_250_nested_calls_have_room_on_every_engine() {
    returns("eight_records", &eight_records("", "", 250));
    let texts = "        let label: string = string_concat(\"label \", string_from_i64(n));\n        let at: i64 = string_find(label, \" \", 0);\n        let part: i64 = second(str_as_bytes(string_as_str(label)));\n";
    returns(
        "eight_records_texts",
        &eight_records(texts, " + at + part", 250),
    );
    let maps = "        let mut counts: Map<string, i64> = map_new<string, i64>(8usize);\n        counts = map_add(counts, \"a\", n);\n        let got: i64 = map_get_or(counts, \"a\", 0);\n";
    returns("eight_records_maps", &eight_records(maps, " + got", 250));
}
