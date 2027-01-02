//! Checked multidimensional views and broadcasting (#3865): package
//! conformance, refusals on every engine, loans and allocation counts.
use semaprax::{codegen, hir, parse, verify, wasm};
use std::process::Command;

const LIBRARY: &str = include_str!("../../../std/array-view/src/view.spx");

fn source(main: &str) -> String {
    format!(
        "{}\n{main}\n",
        LIBRARY.replacen("module std.array.view;", "module app;", 1)
    )
}

const FIXTURE: super::CheckedMain = super::CheckedMain::new("std-array-view", source);

fn main_with(body: &str) -> String {
    format!("@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

#[test]
fn array_view_executes_on_all_three_backends() {
    super::run_examples_and_conformance(
        super::packages()
            .into_iter()
            .filter(|package| package.module == "std.array.view")
            .collect(),
    );
}

#[test]
fn array_view_refuses_invalid_access_on_every_engine() {
    let root = crate::temp_dir::TempDir::new("array-view-refusals");
    for (index, (label, body)) in [
        (
            "index outside the shape",
            "read_i64(data, dense(6usize, 1usize, 2usize, 3usize), 0usize, 2usize, 0usize)",
        ),
        (
            "shape larger than the data",
            "let view = dense(6usize, 1usize, 2usize, 4usize); i64_from_usize(view.rows)",
        ),
        (
            "forged stride that would wrap",
            "let view = View { offset: 1usize, depth: 1usize, rows: 1usize, columns: 2usize, depth_stride: 0usize, row_stride: 0usize, column_stride: 18446744073709551615usize }; read_i64(data, view, 0usize, 0usize, 1usize)",
        ),
        (
            "view of longer data",
            "let view = dense(7usize, 1usize, 1usize, 7usize); read_i64(data, view, 0usize, 0usize, 0usize)",
        ),
        (
            "authored repetition",
            "let view = from_layout(6usize, View { offset: 0usize, depth: 1usize, rows: 2usize, columns: 3usize, depth_stride: 0usize, row_stride: 0usize, column_stride: 1usize }); i64_from_usize(view.rows)",
        ),
        (
            "incompatible shapes",
            "let view = dense(6usize, 1usize, 2usize, 3usize); sum_products(data, view, data, transpose(view))",
        ),
        (
            "broadcast of a longer axis",
            "let view = broadcast(dense(6usize, 1usize, 2usize, 3usize), 1usize, 4usize, 3usize); i64_from_usize(view.rows)",
        ),
        (
            "axis named twice",
            "let view = permute(dense(6usize, 1usize, 2usize, 3usize), 0usize, 1usize, 1usize); i64_from_usize(view.rows)",
        ),
        (
            "partial final word",
            "let short = byte_range(data, 0usize, 47usize); i64_from_usize(elements(short))",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        println!("array view refusal: {label}");
        let main = main_with(&format!(
            "    let raw = [0u8; 48];\n    let data = array_as_slice(raw);\n    {body}"
        ));
        FIXTURE.fails_contract(&main);

        let program = parse(&FIXTURE.canonical(&main), "array-view-refusal.spx").unwrap();
        let binary = root.join(format!("refusal-{index}{}", std::env::consts::EXE_SUFFIX));
        super::compile_c(&codegen::emit_c(&program).unwrap(), &binary, "-O2");
        let output = Command::new(&binary).output().unwrap();
        assert!(
            !output.status.success() && output.stdout.is_empty(),
            "{label}: {output:?}"
        );

        // Accept only the compiler's contract import as the Wasm failure.
        let wasm_name = format!("refusal-{index}.wasm");
        std::fs::write(root.join(&wasm_name), wasm::emit_module(&program).unwrap()).unwrap();
        let mut script = super::wasm_host::wasm_conformance_js(&wasm_name, 0, 0, None);
        for (from, to) in [
            (
                "const bytes = await readFile",
                "const selected = new Error('contract');\nconst bytes = await readFile",
            ),
            (
                "spx_contract_fail:()=>{throw new Error();}",
                "spx_contract_fail:()=>{throw selected;}",
            ),
            (
                "assert.equal(linked.instance.exports.semaprax_main(), 0n);",
                "assert.throws(()=>linked.instance.exports.semaprax_main(),error=>error===selected);",
            ),
        ] {
            assert!(script.contains(from), "Wasm host lacks `{from}`");
            script = script.replace(from, to);
        }
        let script_name = format!("refusal-{index}.mjs");
        std::fs::write(root.join(&script_name), script).unwrap();
        let output = Command::new("node")
            .arg(&script_name)
            .current_dir(&*root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{label}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn array_view_positions_index_an_f64_vector() {
    let main = main_with(
        r#"    let values = vec_of<f64>(1.5, 2.5, 3.5, 4.5, 5.5, 6.5);
    let view = transpose(dense(vec_len<f64>(values), 1usize, 2usize, 3usize));
    let item = vec_get<f64>(values, position(vec_len<f64>(values), view, 0usize, 2usize, 1usize));
    i64_from_f64(item * 2.0)"#,
    );
    FIXTURE.returns(&main, "13");
    let program = parse(&FIXTURE.canonical(&main), "array-view-f64.spx").unwrap();
    let root = crate::temp_dir::TempDir::new("array-view-f64");
    let binary = root.join(format!("f64{}", std::env::consts::EXE_SUFFIX));
    super::compile_c(&codegen::emit_c(&program).unwrap(), &binary, "-O2");
    assert_eq!(super::run_and_capture_i64(&binary), 13);
}

#[test]
fn array_view_data_cannot_be_replaced_or_moved_while_it_is_read() {
    const TAKE: &str = "@id(\"app.take\")\nfn take(value: own Bytes) -> i64\n{\n    1\n}\n";
    const READ: &str =
        "read_i64(data, dense(1usize, 1usize, 1usize, 1usize), 0usize, 0usize, 0usize)";
    let codes = |statements: &str| {
        let main = main_with(&format!(
            "    let mut owner = bytes_zeroed(8usize);\n{statements}"
        ));
        let program = parse(&source(&format!("{TAKE}\n{main}")), "array-view-loan.spx").unwrap();
        let mut found = verify::verify(&program);
        if let Err(errors) = hir::resolve(&program) {
            found.extend(errors);
        }
        found
            .into_iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code.to_string())
            .collect::<Vec<_>>()
    };
    let settled = codes(&format!(
        "    owner = bytes_set(owner, 0usize, 1u8);\n    let data = bytes_as_slice(owner);\n    {READ}"
    ));
    assert!(settled.is_empty(), "{settled:?}");
    for change in [
        "owner = bytes_set(owner, 0usize, 1u8);",
        "let moved = take(owner);",
    ] {
        let refused = codes(&format!(
            "    let data = bytes_as_slice(owner);\n    {change}\n    {READ}"
        ));
        assert!(
            refused.iter().any(|code| code == "SPX-T265"),
            "{change}: {refused:?}"
        );
    }
}

/// Run generated C with its allocator calls counted. Returns the printed value,
/// the number of allocations, the requested bytes and the live count at exit.
fn counted(c: &str, binary: &std::path::Path, optimization: &str) -> [u64; 4] {
    const PROBE: &str = r#"#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static unsigned long long probe_count=0,probe_bytes=0,probe_live=0;
static __attribute__((unused)) void *probe_malloc(size_t n){void*p=malloc(n);if(p){++probe_live;++probe_count;probe_bytes+=n;}return p;}
static __attribute__((unused)) void *probe_calloc(size_t n,size_t s){void*p=calloc(n,s);if(p){++probe_live;++probe_count;probe_bytes+=n*s;}return p;}
static __attribute__((unused)) void *probe_realloc(void*p,size_t n){int fresh=p==NULL;void*r=realloc(p,n);if(r){if(fresh)++probe_live;++probe_count;probe_bytes+=n;}return r;}
static __attribute__((unused)) void probe_free(void*p){if(p){if(!probe_live)abort();--probe_live;free(p);}}
static void probe_report(void){fprintf(stderr,"%llu %llu %llu",probe_count,probe_bytes,probe_live);}
"#;
    const ENTRY: &str = "int main(void) {";
    assert_eq!(c.matches(ENTRY).count(), 1);
    let c = c
        .replace("malloc(", "probe_malloc(")
        .replace("calloc(", "probe_calloc(")
        .replace("realloc(", "probe_realloc(")
        .replace("free(", "probe_free(")
        .replace(
            ENTRY,
            "int main(void) {\n    if (atexit(probe_report) != 0) return 99;",
        );
    super::compile_c(&format!("{PROBE}\n{c}"), binary, optimization);
    let output = Command::new(binary).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = format!(
        "{} {}",
        String::from_utf8(output.stdout).unwrap().trim(),
        String::from_utf8(output.stderr).unwrap().trim()
    );
    let fields = text
        .split_whitespace()
        .map(|field| field.parse().unwrap())
        .collect::<Vec<u64>>();
    fields.try_into().unwrap()
}

#[test]
fn array_view_broadcast_allocates_nothing_unlike_an_explicit_copy() {
    let literal = |values: &[i64]| {
        let bytes = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .map(|byte| format!("{byte}u8"))
            .collect::<Vec<_>>();
        format!("[{}]", bytes.join(", "))
    };
    let row = (1..=32).collect::<Vec<i64>>();
    let expected = 16 * 2 * row.iter().sum::<i64>();
    let inputs = format!(
        "    let raw = {};\n    let two = {};\n    let row = array_as_slice(raw);\n    let scale = array_as_slice(two);\n    let single = dense(1usize, 1usize, 1usize, 1usize);\n",
        literal(&row),
        literal(&[2])
    );
    let view = main_with(&format!(
        "{inputs}    sum_products(row, broadcast(dense(32usize, 1usize, 1usize, 32usize), 1usize, 16usize, 32usize), scale, single)"
    ));
    let copy = format!(
        r#"@id("app.expand")
fn expand(row: borrow Slice<u8>) -> Bytes
{{
    let mut copied = bytes_zeroed(4096usize);
    let mut index = 0usize;
    while index < 4096usize {{
        let byte = match byte_get(row, index % 256usize) {{ Option::Some {{ value }} => value, Option::None {{}} => 0u8, }};
        copied = bytes_set(copied, index, byte);
        index = index + 1usize;
        index < 4096usize
    }}
    copied
}}

{}"#,
        main_with(&format!(
            "{inputs}    let copied = expand(row);\n    let data = bytes_as_slice(copied);\n    sum_products(data, dense(512usize, 1usize, 16usize, 32usize), scale, single)"
        ))
    );
    let root = crate::temp_dir::TempDir::new("array-view-allocations");
    for (label, main) in [("view", &view), ("copy", &copy)] {
        FIXTURE.returns(main, &expected.to_string());
        let program = parse(&FIXTURE.canonical(main), "array-view-allocations.spx").unwrap();
        let c = codegen::emit_c(&program).unwrap();
        for optimization in ["-O0", "-O2"] {
            let binary = root.join(format!(
                "{label}{optimization}{}",
                std::env::consts::EXE_SUFFIX
            ));
            let [value, allocations, bytes, live] = counted(&c, &binary, optimization);
            println!("OPT3865 {label} {optimization} allocations={allocations} bytes={bytes}");
            assert_eq!(value, u64::try_from(expected).unwrap(), "{label}");
            assert_eq!(live, 0, "{label}");
            if label == "view" {
                assert_eq!((allocations, bytes), (0, 0));
            } else {
                assert!(allocations >= 1 && bytes >= 4096, "{allocations} {bytes}");
            }
        }
    }
}
