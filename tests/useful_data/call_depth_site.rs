//! The declaration refused at the call-depth limit, on every engine.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::native_names::{declaration, named};
use crate::runtime_limits::resolve;
use crate::temp_dir::TempDir;
use semaprax::depth_site::{self, DepthSites};
use semaprax::interpreter::{call_depth_refusal, interpret, InterpreterOptions};
use semaprax::{codegen, wasm};
use std::process::Command;

/// A record anywhere selects the aggregate Core Wasm emitter.
const RECORD: &str = "@id(\"trace.Pair\")\nrecord Pair { @id(\"trace.Pair.left\") left: i64, }\n";

fn program(before: &str) -> String {
    format!(
        r#"module trace;
{before}@id("trace.first")
fn left(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ 1 + left(n - 1) }} }}
@id("trace.second")
fn right(n: i64) -> i64 {{ if n == 0 {{ 0 }} else {{ 1 + right(n - 1) }} }}
@id("trace.choose")
fn choose(first: bool) -> i64 {{ if first {{ left(300) }} else {{ right(300) }} }}
@id("trace.nested")
fn nested(first: bool) -> i64 {{ 1 + choose(first) }}
@id("trace.ratio")
fn ratio(n: i64) -> i64 {{ 10 / n }}
@id("app.main")
fn main() -> i64 {{ nested(false) }}
"#
    )
}

/// The line that the interpreter adds for the refused declaration.
fn interpreted(source: &str, id: &str, arguments: &[&str]) -> String {
    let dir = TempDir::new("call-depth-site");
    let path = dir.join("trace.spx");
    std::fs::write(&path, source).unwrap();
    let arguments = arguments
        .iter()
        .map(|at| at.to_string())
        .collect::<Vec<_>>();
    let report = interpret(&path, id, &arguments, &InterpreterOptions::default()).unwrap();
    assert!(
        report
            .envelope
            .contains(r#""outcome":{"kind":"call_depth_exceeded"}"#),
        "{}",
        report.envelope
    );
    call_depth_refusal("run").lines().last().unwrap().to_owned()
}

/// `[left, right]` as the interpreter names them, through both wrappers.
fn expected(source: &str) -> [String; 2] {
    let lines = ["true", "false"].map(|first| {
        let line = interpreted(source, "trace.choose", &[first]);
        assert_eq!(line, interpreted(source, "trace.nested", &[first]));
        line
    });
    assert!(lines[0].contains("fn left @id(\"trace.first\") at "));
    assert!(lines[1].contains("fn right @id(\"trace.second\") at "));
    lines
}

/// Calls of one instance, in order: export, argument, outcome, refused branch.
const CALLS: [(&str, &str, &str, Option<usize>); 10] = [
    ("trace.choose", "1", "18", Some(0)),
    ("trace.choose", "0", "18", Some(1)),
    ("trace.nested", "1", "18", Some(0)),
    ("trace.nested", "1", "18", Some(0)),
    // A return, a fault, and an argument refused at the boundary each expire it.
    ("trace.first", "5n", "returned 5", None),
    ("trace.nested", "0", "18", Some(1)),
    ("trace.ratio", "0n", "arithmetic", None),
    ("trace.choose", "1", "18", Some(0)),
    ("trace.choose", "2", "trap", None),
    ("trace.second", "9n", "returned 9", None),
];

/// One line per call: the outcome, a tab, and the exported ordinal.
fn run_web(bytes: &[u8]) -> Vec<(String, String)> {
    let dir = TempDir::new("call-depth-site-web");
    std::fs::write(dir.join("trace.wasm"), bytes).unwrap();
    let calls = CALLS
        .iter()
        .map(|(id, argument, ..)| format!("[\"{}\", {argument}]", named("spx_scalar_", id)))
        .collect::<Vec<_>>()
        .join(", ");
    let script = format!(
        r#"import {{ readFileSync }} from "node:fs";
class Ended extends Error {{}}
const checked = value => {{
  if (BigInt.asIntN(64, value) !== value) throw new Ended("arithmetic");
  return value;
}};
const nonzero = value => {{ if (value === 0n) throw new Ended("arithmetic"); return value; }};
const env = {{
  spx_add: (a, b) => checked(a + b), spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b), spx_div: (a, b) => checked(a / nonzero(b)),
  spx_rem: (a, b) => a % nonzero(b), spx_neg: a => checked(-a),
  spx_contract_fail: code => {{ throw new Ended(String(code)); }},
}};
const module = new WebAssembly.Module(readFileSync(process.argv[2]));
const {{ exports }} = new WebAssembly.Instance(module, {{ env }});
for (const [name, argument] of [{calls}]) {{
  let outcome;
  try {{ outcome = `returned ${{exports[name](argument)}}`; }}
  catch (error) {{
    if (error instanceof Ended) outcome = error.message;
    else if (error instanceof WebAssembly.RuntimeError) outcome = "trap";
    else throw error;
  }}
  console.log(`${{outcome}}\t${{exports.{site}?.value ?? "absent"}}`);
}}
"#,
        site = depth_site::WASM_EXPORT,
    );
    std::fs::write(dir.join("trace.mjs"), script).unwrap();
    let out = Command::new("node")
        .arg(dir.join("trace.mjs"))
        .arg(dir.join("trace.wasm"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let (outcome, site) = line.split_once('\t').unwrap();
            (outcome.to_owned(), site.to_owned())
        })
        .collect()
}

fn named_site(sites: &DepthSites, ordinal: &str) -> Option<String> {
    sites.get(ordinal.parse().unwrap()).map(ToString::to_string)
}

#[test]
fn both_wasm_emitters_name_the_interpreters_refused_call_and_reset_it() {
    let mut ids = CALLS.map(|(id, ..)| id.to_owned()).to_vec();
    ids.sort();
    ids.dedup();
    for before in ["", RECORD] {
        let source = program(before);
        let resolved = resolve(&source);
        let lines = expected(&source);
        let plain = wasm::emit_resolved_module_with_scalar_exports(&resolved, &ids).unwrap();
        let (bytes, sites) =
            depth_site::emit_resolved_module_with_scalar_exports(&resolved, &ids).unwrap();
        // Recording ends with its own artifact, and is deterministic.
        assert_eq!(
            plain,
            wasm::emit_resolved_module_with_scalar_exports(&resolved, &ids).unwrap()
        );
        assert_eq!(
            (bytes.clone(), sites.clone()),
            depth_site::emit_resolved_module_with_scalar_exports(&resolved, &ids).unwrap()
        );
        assert_ne!(plain, bytes);
        assert_eq!(sites.get(0), None);
        assert_eq!(sites.get(u32::MAX), None);
        assert_eq!(sites.iter().filter(|at| at.id == "trace.first").count(), 1);
        if !command_available("node") {
            continue;
        }
        let recorded = run_web(&bytes);
        let disabled = run_web(&plain);
        assert_eq!(recorded.len(), CALLS.len());
        assert_eq!(disabled.len(), CALLS.len());
        for (at, (id, argument, outcome, branch)) in CALLS.iter().enumerate() {
            let label = format!("{at} {id}({argument}) {before:?}");
            assert_eq!(recorded[at].0, *outcome, "{label}");
            assert_eq!(
                disabled[at],
                (outcome.to_string(), "absent".to_owned()),
                "{label}"
            );
            assert_eq!(
                named_site(&sites, &recorded[at].1),
                branch.map(|branch| lines[branch].clone()),
                "{label}"
            );
            assert_eq!(recorded[at].1 == "0", branch.is_none(), "{label}");
        }
    }
}

#[test]
fn native_statuses_name_the_interpreters_refused_call_and_keep_their_outcome() {
    let source = program("");
    let resolved = resolve(&source);
    let lines = expected(&source);
    let plain = codegen::emit_hir_c(&resolved).unwrap();
    let (c, sites) = depth_site::emit_hir_c(&resolved).unwrap();
    assert_eq!(plain, codegen::emit_hir_c(&resolved).unwrap());
    assert!(!plain.contains("spx_rt_call_depth_site") && !plain.contains("refused call"));
    for line in &lines {
        assert!(sites.iter().any(|site| site.to_string() == *line));
    }
    if !command_available("clang") {
        return;
    }
    // One context for every call. An earlier token keeps its own site.
    let harness = format!(
        r#"
static int show(const struct spx_context *context, spx_status_token token) {{
    const struct spx_normalized_status *status = spx_status_resolve(context, token);
    const struct spx_status_detail *detail = spx_status_resolve_detail(context, token);
    if (status == NULL || context->call_depth != 0) return 1;
    printf("%s/%u\t%s\n", status->domain_id, (unsigned)status->code,
        detail != NULL && detail->failure_expression != NULL ? detail->failure_expression : "-");
    return 0;
}}
int main(void) {{
    static struct spx_status_entry entries[16];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(1), entries, UINT32_C(16), NULL, NULL, NULL)) return 1;
    int64_t result = INT64_C(991);
    spx_status_token first = {choose}(&context, true, &result);
    if (show(&context, first)) return 2;
    if (show(&context, {choose}(&context, false, &result))) return 3;
    if (show(&context, {nested}(&context, true, &result))) return 4;
    if (show(&context, {ratio}(&context, INT64_C(0), &result))) return 5;
    if (result != INT64_C(991)) return 6;
    if ({left}(&context, INT64_C(5), &result) != SPX_STATUS_SUCCESS || result != 5) return 7;
    if (show(&context, {nested}(&context, false, &result))) return 8;
    if (show(&context, first)) return 9;
    return result == 5 ? 0 : 10;
}}
"#,
        choose = declaration("trace.choose"),
        nested = declaration("trace.nested"),
        ratio = declaration("trace.ratio"),
        left = declaration("trace.first"),
    );
    let depth = "semaprax.runtime.v1/1";
    let rows = |left: &str, right: &str| {
        let fault = "semaprax.arithmetic.v1/";
        vec![
            (depth, left.to_owned()),
            (depth, right.to_owned()),
            (depth, left.to_owned()),
            (fault, "-".to_owned()),
            (depth, right.to_owned()),
            (depth, left.to_owned()),
        ]
    };
    for optimization in ["-O0", "-O2"] {
        for (text, expected) in [(&c, rows(&lines[0], &lines[1])), (&plain, rows("-", "-"))] {
            let binary = Binary::probe(
                "call-depth-site",
                &format!("{text}\n{harness}"),
                optimization,
            );
            let out = binary.command().output().unwrap();
            assert!(out.status.success(), "{out:?}");
            let stdout = String::from_utf8(out.stdout).unwrap();
            let found = stdout.lines().collect::<Vec<_>>();
            assert_eq!(found.len(), expected.len(), "{stdout}");
            for (line, (status, site)) in found.iter().zip(expected) {
                let (found_status, found_site) = line.split_once('\t').unwrap();
                assert!(found_status.starts_with(status), "{stdout}");
                assert_eq!(found_site, site, "{stdout}");
            }
        }
        // The entry wrapper keeps its exit code and its first two lines.
        let run = |text: &str| {
            let binary = Binary::program("call-depth-site", text, Some(optimization));
            let out = binary.command().output().unwrap();
            assert_eq!(out.status.code(), Some(73), "{out:?}");
            assert!(out.stdout.is_empty(), "{out:?}");
            String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n")
        };
        assert_eq!(run(&c), format!("{}{}\n", run(&plain), lines[1]));
    }
}
