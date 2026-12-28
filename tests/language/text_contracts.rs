//! Contracts that read text release their copies on every engine (#2950).

use super::owned_string_loops_v1::support::Fixture;
use crate::backend_tools::command_available;
use semaprax::{parse, wasm};
use std::path::Path;
use std::process::Command;

const CONTRACTS: &str = r#"module test.text_contracts;

@id("c.head")
fn head(s: string) -> i64
    requires !string_is_empty(s)
    requires string_contains(s, "n")
{
    string_len(s)
}

@id("c.name")
fn name(n: i64) -> string
    ensures !string_is_empty(result)
    ensures string_contains(result, "n")
{
    "n" + string_from_i64(n)
}

@id("c.early")
fn early(s: string, stop: bool) -> i64
    requires !string_is_empty(s)
    ensures string_contains("n", "n")
{
    if stop { return 7; }
    string_len(s)
}

@id("c.wrong")
fn wrong() -> string
    ensures !string_is_empty(result)
    ensures string_contains(result, "x")
{
    "n"
}

@id("c.passes")
fn passes() -> i64
{
    let mut sum = 0;
    for round in 0..3 {
        sum += head(name(round));
    }
    sum + early("ab", true) + early("abc", false)
}

@id("c.first")
fn first() -> i64
{
    head("")
}

@id("c.second")
fn second() -> i64
{
    head("abc")
}

@id("c.result")
fn result_text() -> i64
{
    string_len(wrong())
}
"#;

/// Run each `(id, function, expected)` on the interpreter, native C and Core
/// Wasm. One Wasm instance serves every call several times, so text that a call
/// kept would refuse the next one.
pub(super) fn assert_outcomes(source: &str, cases: &[(&str, &str, &str)]) {
    assert_host_outcomes(source, cases);
    assert_toolkit_outcomes(source, cases);
}

pub(super) fn assert_host_outcomes(source: &str, cases: &[(&str, &str, &str)]) {
    for (_, function, expected) in cases {
        let main =
            format!("{source}\n@id(\"c.main\")\nfn main() -> i64\n{{\n    {function}()\n}}\n");
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(&main, "text-contracts", native);
            let found = if output.status.success() {
                &output.stdout
            } else {
                &output.stderr
            };
            let found = String::from_utf8_lossy(found);
            let part = match *expected {
                "semaprax.contract.v1 1" => "contract: requires ",
                "semaprax.contract.v1 2" => "contract: ensures ",
                "semaprax.vec.v1 2" => "vector index out of bounds",
                value => value,
            };
            assert_eq!(output.status.success(), part == *expected, "{found}");
            assert!(found.contains(part), "{function} native={native}: {found}");
        }
    }
}

fn assert_toolkit_outcomes(source: &str, cases: &[(&str, &str, &str)]) {
    if !command_available("node") {
        return;
    }
    let source = &format!("{source}\n@id(\"c.main\")\nfn main() -> i64\n{{\n    0\n}}\n");
    let program = parse(source, Path::new("text-contracts.spx")).unwrap();
    let ids: Vec<String> = cases.iter().map(|(id, ..)| (*id).to_owned()).collect();
    let artifact =
        wasm::internal_strings::emit_text_toolkit_module(&program, &ids, Default::default())
            .unwrap();
    let mut fixture = Fixture::new(source);
    fixture.write("app.wasm", artifact.wasm_bytes());
    fixture.write("runtime.mjs", artifact.runtime_source());
    let script = format!(
        "import {{readFileSync}} from 'node:fs';\nimport {{instantiate}} from './runtime.mjs';\nconst api=await instantiate(new Uint8Array(readFileSync('app.wasm')));\nlet last;\nfor(let round=0;round<4;round++){{last=[];for(const id of {ids:?}){{const r=api.call(id);last.push(r.kind==='success'?`${{r.value}}`:`${{r.domain}} ${{r.code}}`);}}}}\nprocess.stdout.write(last.join('\\n'));\n"
    );
    let script = fixture.write("probe.mjs", script);
    let output = Command::new("node")
        .current_dir(&fixture.root)
        .arg(script)
        .output()
        .unwrap();
    let expected: Vec<&str> = cases.iter().map(|(_, _, expected)| *expected).collect();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        expected.join("\n"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fixture.cleanup();
}

#[test]
fn text_contracts_agree_and_release_their_copies_on_every_engine() {
    assert_outcomes(
        CONTRACTS,
        &[
            ("c.passes", "passes", "16"),
            ("c.first", "first", "semaprax.contract.v1 1"),
            ("c.second", "second", "semaprax.contract.v1 1"),
            ("c.result", "result_text", "semaprax.contract.v1 2"),
        ],
    );
}
