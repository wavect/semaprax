//! The monomorphic iterator tail is the source carrier for LAW-08's list lane.
use crate::temp_dir::TempDir;

const REVERSE: &str = include_str!("../fixtures/law08-structural-list.spx");

const IMMUTABLE_LIST: &str = r#"module test.immutable_list;
@id("list.sum") fn sum(input: List<i64>) -> i64 {
    match list_uncons(input) {
        ListStep::Nil {} => 0,
        ListStep::Cons { head, tail } => head + sum(tail),
    }
}
@id("app.main") fn main() -> i64 {
    sum(list_cons(1, list_cons(2, list_nil())))
}
"#;

#[test]
fn immutable_list_source_matches_real_cons_tail_in_graph_and_interpreter() {
    let program = semaprax::check(IMMUTABLE_LIST, "immutable-list.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let reparsed = semaprax::check(&canonical, "immutable-list-canonical.spx").unwrap();
    assert_eq!(canonical, semaprax::format::canonical(&reparsed));
    let resolved = semaprax::hir::resolve(&reparsed).unwrap();
    semaprax::hir::validate(&resolved).unwrap();
    let graph = semaprax::graph::to_json(&reparsed).unwrap();
    semaprax::graph::verify_json(&reparsed, &graph).unwrap();
    assert!(graph.contains("core.list.cons"));
    assert!(graph.contains("core.list-step.cons.tail"));
    let wrong_element = IMMUTABLE_LIST.replace("List<i64>", "List<bool>");
    assert!(
        semaprax::check(&wrong_element, "unsupported-list-element.spx")
            .unwrap_err()
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-T291")
    );
    let directory = TempDir::new("law08-immutable-list");
    let path = directory.join("immutable-list.spx");
    std::fs::write(&path, &canonical).unwrap();
    let options = semaprax::interpreter::InterpreterOptions::new(
        65_536,
        semaprax::interpreter::DEFAULT_MAX_STEPS,
    )
    .unwrap();
    let outcome = semaprax::interpreter::interpret(&path, "app.main", &[], &options).unwrap();
    let result: serde_json::Value = serde_json::from_str(&outcome.envelope).unwrap();
    assert_eq!(result["payload"]["outcome"]["kind"], "returned");
    assert_eq!(result["payload"]["outcome"]["value"], "3");
    let native = semaprax::codegen::emit_c(&reparsed).unwrap();
    assert_eq!(native, semaprax::codegen::emit_c(&reparsed).unwrap());
    assert!(native.contains("spx_list_cons"));
    let wasm = semaprax::wasm::emit_module(&reparsed).unwrap();
    assert_eq!(wasm, semaprax::wasm::emit_module(&reparsed).unwrap());
    wasmparser::Validator::new().validate_all(&wasm).unwrap();
}

/// A raw Core Wasm module gives a list the whole memory, so it still refuses one
/// beside a record or text and names what it found. The Web package keeps the
/// cells in the module memory instead and runs the same programs.
#[test]
fn a_list_beside_a_record_or_text_runs_in_a_web_package_and_not_as_a_raw_module() {
    const SUM: &str = "module web.listed;

@id(\"web.listed.sum\")
fn sum(v: List<i64>) -> i64
{
    match list_uncons(v) {
        ListStep::Nil {} => 0,
        ListStep::Cons { head, tail } => head + sum(tail),
    }
}

@id(\"web.listed.main\")
fn main() -> i64
{
    sum(list_cons(4, list_cons(5, list_nil())))
}
";
    const RECORD: &str = "
record Point { x: i64, y: i64 }

@id(\"web.listed.first\")
fn first() -> i64
{
    let p = Point { x: 1, y: 2 };
    p.x
}
";
    const TEXT: &str = "
@id(\"web.listed.text\")
fn text() -> string
{
    \"a\"
}
";
    let closed = semaprax::check(SUM, "listed.spx").unwrap();
    wasmparser::Validator::new()
        .validate_all(&semaprax::wasm::emit_module(&closed).unwrap())
        .unwrap();
    for (more, named) in [(RECORD, "has the type `Point`"), (TEXT, "has text values")] {
        let source = format!("{SUM}{more}");
        let program = semaprax::check(&source, "listed.spx").unwrap();
        let error = semaprax::wasm::emit_module(&program).unwrap_err();
        assert_eq!(error.code, "SPX-W130");
        let help = error.help.unwrap();
        assert!(help.contains(named), "{help}");
        assert!(help.contains("`Vec<i64>`"), "{help}");

        let interpreted = crate::probes::run_cli(&source, "listed", false);
        assert!(
            interpreted.status.success(),
            "{}",
            String::from_utf8_lossy(&interpreted.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&interpreted.stdout).trim(), "9");
        if crate::backend_tools::command_available("clang") {
            let (success, stdout, stderr) = crate::probes::native_cli(&source, "listed");
            assert!(success, "{stderr}");
            assert_eq!(stdout, "9");
        }
        if crate::backend_tools::command_available("node") {
            let root = TempDir::new("listed-web");
            let package = root.join("web");
            semaprax::wasm::build_web(&program, &package).unwrap();
            std::fs::write(
                package.join("probe.mjs"),
                "import {readFile} from 'node:fs/promises';
import {instantiateBytes} from './semaprax.js';
const {instance}=await instantiateBytes(await readFile('./app.wasm'));
for(let i=0;i<3;i++){const actual=instance.exports.semaprax_main();if(actual!==9n)throw Error(`call ${i}: ${actual}`);}
",
            )
            .unwrap();
            let output = std::process::Command::new("node")
                .arg("probe.mjs")
                .current_dir(&package)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{named}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

#[test]
fn immutable_list_source_executes_in_core_wasm_with_private_cells_and_root_reset() {
    use std::process::Command;
    let node = std::env::var_os("SEMAPRAX_LAW_NODE");
    let program = semaprax::check(IMMUTABLE_LIST, "immutable-list-core-wasm.spx").unwrap();
    let bytes = semaprax::wasm::emit_module(&program).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    let directory = TempDir::new("law08-immutable-wasm");
    let path = directory.join("immutable-list.wasm");
    std::fs::write(&path, bytes).unwrap();
    let script = r#"
import { readFileSync } from 'node:fs';
const env = {
  spx_add: (a, b) => a + b,
  spx_sub: (a, b) => a - b,
  spx_mul: (a, b) => a * b,
  spx_div: (a, b) => a / b,
  spx_rem: (a, b) => a % b,
  spx_neg: a => -a,
  spx_contract_fail: code => { throw Error(`unexpected status ${code}`); },
};
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[1]), { env });
for (let i = 0; i < 3; i++) {
  const observed = instance.exports.semaprax_main();
  if (observed !== 3n) throw Error(`Core Wasm List result ${observed}`);
}
"#;
    let run = Command::new(node.as_deref().unwrap_or(std::ffi::OsStr::new("node")))
        .args(["--input-type=module", "--eval", script])
        .arg(&path)
        .output();
    let run = match run {
        Err(error) if node.is_none() && error.kind() == std::io::ErrorKind::NotFound => return,
        result => result.expect("start Node.js for the Core Wasm list fixture"),
    };
    assert!(
        run.status.success(),
        "Core Wasm stdout={} stderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
#[ignore = "requires explicitly provisioned C11 compiler"]
fn immutable_list_source_executes_in_native_c_at_o0_and_o2() {
    use std::process::Command;
    let clang = std::env::var("CLANG").expect("explicit C11 compiler");
    let program = semaprax::check(IMMUTABLE_LIST, "immutable-list-native.spx").unwrap();
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    let symbol = crate::native_names::declaration("app.main");
    let probe = format!(
        r#"
int main(void) {{
    struct spx_status_entry entries[UINT32_C(64)];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(1000), entries, UINT32_C(64), NULL, NULL, NULL)) return 10;
    int64_t out = 0;
    if ({symbol}(&context, &out) != SPX_STATUS_SUCCESS || out != INT64_C(3)) return 11;
    if (context.list_nodes != NULL) return 12;
    spx_list_v1 tail = NULL, left = NULL, right = NULL;
    if (spx_list_cons(&context, INT64_C(2), NULL, &tail)) return 13;
    if (spx_list_cons(&context, INT64_C(1), tail, &left)) return 14;
    if (spx_list_cons(&context, INT64_C(3), tail, &right)) return 15;
    if (left->tail != tail || right->tail != tail || tail->head != INT64_C(2)) return 16;
    spx_list_v1 full = NULL;
    for (uint64_t i = UINT64_C(0); i < SPX_LIST_MAX_LENGTH; ++i) {{
        spx_list_v1 next = NULL;
        if (spx_list_cons(&context, (int64_t)i, full, &next)) return 17;
        full = next;
    }}
    spx_list_v1 unchanged = full;
    if (spx_list_cons(&context, INT64_C(-1), full, &unchanged) == SPX_STATUS_SUCCESS) return 18;
    if (unchanged != full || full->length != SPX_LIST_MAX_LENGTH) return 19;
    spx_list_release(&context);
    if (context.list_nodes != NULL) return 20;
    return 0;
}}
"#
    );
    let directory = TempDir::new("law08-immutable-native");
    for optimization in ["-O0", "-O2"] {
        let stem = &optimization[2..];
        let c = directory.join(format!("{stem}.c"));
        let executable = directory.join(stem);
        std::fs::write(&c, format!("{generated}\n{probe}")).unwrap();
        let built = Command::new(&clang)
            .args([
                "-std=c11",
                optimization,
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DSPX_NO_ENTRY_WRAPPER",
            ])
            .arg(&c)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "C11 {optimization}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let result = Command::new(&executable).output().unwrap();
        assert!(
            result.status.success(),
            "C11 {optimization}: {:?} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn wrong_reverse_bodies_keep_this_length_but_cannot_inherit_order_or_involution() {
    use semaprax::proof_export::list_induction::{self, ProofModule};
    let proofs: ProofModule =
        serde_json::from_str(include_str!("../../proofs/law08/list-lemmas.json")).unwrap();
    let directory = TempDir::new("law08-wrong");
    for (replacement, observed) in [
        ("vec_push<i64>(reverse(rest), 0)", "7"),
        (
            "append(vec_push<i64>(vec_with_capacity<i64>(8192usize), item), rest)",
            "8",
        ),
    ] {
        let source = REVERSE.replace("vec_push<i64>(reverse(rest), item)", replacement);
        let program = semaprax::check(&source, "wrong-reverse-law08.spx").unwrap();
        let path = directory.join(format!("wrong-{observed}.spx"));
        std::fs::write(&path, &source).unwrap();
        let options = semaprax::interpreter::InterpreterOptions::new(
            65_536,
            semaprax::interpreter::DEFAULT_MAX_STEPS,
        )
        .unwrap();
        let result = semaprax::interpreter::interpret(&path, "app.main", &[], &options).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&result.envelope).unwrap();
        assert_eq!(envelope["payload"]["outcome"]["value"], observed);
        // A successful three-element execution is only a bounded control.
        // The source authenticator refuses to relabel either as the exact
        // unbounded reverse definition and fixed order law.
        let error = list_induction::prove(&program, &proofs, &NoKernel).unwrap_err();
        assert_eq!(error.code, "SPX-LI001");
    }
}

struct NoKernel;
impl semaprax::proof_export::LeanKernel for NoKernel {
    fn check(
        &self,
        _: &str,
    ) -> Result<semaprax::proof_export::KernelRun, semaprax::diagnostic::Diagnostic> {
        panic!("unsupported source must refuse before kernel authority")
    }
}

#[test]
fn monomorphic_owned_iterator_tail_can_return_sequence_from_match() {
    let program = semaprax::check(REVERSE, "structural-list.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let reparsed = semaprax::check(&canonical, "structural-list-canonical.spx").unwrap();
    assert_eq!(canonical, semaprax::format::canonical(&reparsed));
    let resolved = semaprax::hir::resolve(&reparsed).unwrap();
    semaprax::hir::validate(&resolved).unwrap();
    let graph = semaprax::graph::to_json(&reparsed).unwrap();
    semaprax::graph::verify_json(&reparsed, &graph).unwrap();
    let directory = TempDir::new("law08-structural-list");
    let path = directory.join("structural-list.spx");
    std::fs::write(&path, &canonical).unwrap();
    let options = semaprax::interpreter::InterpreterOptions::new(
        65_536,
        semaprax::interpreter::DEFAULT_MAX_STEPS,
    )
    .unwrap();
    let outcome = semaprax::interpreter::interpret(&path, "app.main", &[], &options).unwrap();
    let result: serde_json::Value = serde_json::from_str(&outcome.envelope).unwrap();
    assert_eq!(result["payload"]["outcome"]["kind"], "returned");
    assert_eq!(result["payload"]["outcome"]["value"], "9");
    let c = semaprax::codegen::emit_c(&reparsed).unwrap();
    assert_eq!(c, semaprax::codegen::emit_c(&reparsed).unwrap());
    let wasm = semaprax::wasm::emit_module(&reparsed).unwrap();
    assert_eq!(wasm, semaprax::wasm::emit_module(&reparsed).unwrap());
}

#[test]
#[ignore = "requires explicitly provisioned pinned Lean 4.34.0 executable"]
fn pinned_lean_replays_source_bound_unbounded_list_laws() {
    use semaprax::agent_runtime::AgentCancellation;
    use semaprax::proof_export::installed::{HostProfile, InstalledProofTool, Limits, ToolKind};
    use semaprax::proof_export::list_induction::{self, ProofModule};
    let program = semaprax::check(REVERSE, "structural-list-law08.spx").unwrap();
    let proofs: ProofModule =
        serde_json::from_str(include_str!("../../proofs/law08/list-lemmas.json")).unwrap();
    let lean = std::env::var("SEMAPRAX_LAW_LEAN").expect("explicit pinned Lean binary");
    let version = std::env::var("SEMAPRAX_LAW_LEAN_VERSION").expect("exact Lean version line");
    let tool = InstalledProofTool::open(
        std::path::Path::new(&lean),
        &std::env::current_dir().unwrap(),
        ToolKind::Lean,
        &version,
        HostProfile::TrustedLocal,
        Limits::default(),
        AgentCancellation::new(),
    )
    .unwrap();
    let certificate = list_induction::prove(&program, &proofs, &tool).unwrap();
    assert_eq!(certificate.coverage.len(), program.functions.len());
    assert_eq!(
        certificate
            .coverage
            .iter()
            .filter(|row| row.outcome == "exported_direct_tail")
            .count(),
        2
    );
    assert_eq!(certificate.axioms.len(), 5);
    assert!(certificate
        .axioms
        .iter()
        .all(|(_, axioms)| axioms.iter().all(|axiom| matches!(
            axiom.as_str(),
            "propext" | "Quot.sound" | "Classical.choice"
        ))));
    list_induction::verify(&program, &certificate, &tool).unwrap();
    list_induction::verify_against_module(&program, &proofs, &certificate, &tool).unwrap();
    let mut stale_current_module = proofs.clone();
    stale_current_module.append_eq.push_str("\n  simp");
    let stale = list_induction::verify_against_module(
        &program,
        &stale_current_module,
        &certificate,
        &NoKernel,
    )
    .unwrap_err();
    assert_eq!(stale.code, "SPX-LI001");

    let mut wrong_association = certificate.clone();
    wrong_association.theorem_law_ids[0].1 = "list.reverse".into();
    assert!(list_induction::verify(&program, &wrong_association, &tool).is_err());
    let mut swapped_definition = certificate.clone();
    swapped_definition.definitions_sha256 = "sha256:swapped".into();
    assert!(list_induction::verify(&program, &swapped_definition, &tool).is_err());
    let mut swapped_exported_body = certificate.clone();
    swapped_exported_body.lean_source = swapped_exported_body
        .lean_source
        .replace("(reverse rest) ++ [item]", "item :: reverse rest");
    assert!(list_induction::verify(&program, &swapped_exported_body, &tool).is_err());
    let mut changed_lemma_assumption = certificate.clone();
    changed_lemma_assumption
        .proof_module
        .append_eq
        .push_str("\n  simp");
    assert!(list_induction::verify(&program, &changed_lemma_assumption, &tool).is_err());
    let mut changed_element_semantics = certificate.clone();
    changed_element_semantics.profile = "semaprax.list-induction-u8.v1".into();
    assert!(list_induction::verify(&program, &changed_element_semantics, &tool).is_err());
    let wrong_source = REVERSE.replace(
        "vec_push<i64>(reverse(rest), item)",
        "vec_push<i64>(reverse(rest), item + 1)",
    );
    let wrong_program = semaprax::check(&wrong_source, "wrong-reverse.spx").unwrap();
    assert!(list_induction::verify(&wrong_program, &certificate, &tool).is_err());
    let nondecreasing = REVERSE.replace("reverse(rest)", "reverse(input)");
    if let Ok(program) = semaprax::check(&nondecreasing, "nondecreasing.spx") {
        assert!(list_induction::prove(&program, &proofs, &tool).is_err());
    }
    let mut extra_axiom = proofs.clone();
    extra_axiom
        .reverse_length
        .push_str("\naxiom invented : False");
    assert!(list_induction::prove(&program, &extra_axiom, &tool).is_err());
    let mut cyclic = proofs;
    cyclic.append_eq = "exact append_empty left".into();
    assert!(list_induction::prove(&program, &cyclic, &tool).is_err());
    cyclic.append_eq = "decide".into(); // finite testing cannot prove this universal theorem.
    assert!(list_induction::prove(&program, &cyclic, &tool).is_err());
}

#[test]
#[ignore = "requires explicitly provisioned C11 compiler"]
fn recursive_list_match_executes_in_native_c_at_o0_and_o2() {
    use std::process::Command;
    let clang = std::env::var("CLANG").expect("explicit C11 compiler");
    let program = semaprax::check(REVERSE, "structural-list-native.spx").unwrap();
    let generated = semaprax::codegen::emit_c(&program).unwrap();
    let symbol = crate::native_names::declaration("app.main");
    let probe = format!(
        r#"
int main(void) {{
    struct spx_status_entry entries[UINT32_C(64)];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(1000), entries, UINT32_C(64), NULL, NULL, NULL)) return 10;
    int64_t out = 0;
    if ({symbol}(&context, &out) != SPX_STATUS_SUCCESS || out != INT64_C(9)) return 11;
    return 0;
}}
"#
    );
    let directory = TempDir::new("law08-native");
    for optimization in ["-O0", "-O2"] {
        let stem = &optimization[2..];
        let c = directory.join(format!("{stem}.c"));
        let executable = directory.join(stem);
        std::fs::write(&c, format!("{generated}\n{probe}")).unwrap();
        let built = Command::new(&clang)
            .args([
                "-std=c11",
                optimization,
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DSPX_NO_ENTRY_WRAPPER",
            ])
            .arg(&c)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "C11 {optimization}: {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let result = Command::new(&executable).output().unwrap();
        assert!(
            result.status.success(),
            "C11 {optimization}: {:?} {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
#[ignore = "requires explicitly provisioned Node.js Core Wasm runtime"]
fn recursive_list_match_executes_in_core_wasm_with_owned_vec_host() {
    use std::process::Command;
    let node = std::env::var("SEMAPRAX_LAW_NODE").expect("explicit Node.js binary");
    let program = semaprax::check(REVERSE, "structural-list-wasm.spx").unwrap();
    let bytes = semaprax::wasm::emit_module(&program).unwrap();
    wasmparser::Validator::new().validate_all(&bytes).unwrap();
    let directory = TempDir::new("law08-recursive-wasm");
    let path = directory.join("structural-list.wasm");
    std::fs::write(&path, bytes).unwrap();
    let script = r#"
import { readFileSync } from 'node:fs';
const entries = new Map();
let next = 1n;
const key = value => {
  if (typeof value !== 'bigint' || value === 0n) throw Error('invalid vector handle');
  return value.toString();
};
const read = (handle, tag) => {
  const entry = entries.get(key(handle));
  if (!entry || entry.tag !== tag) throw Error('stale or mistyped vector');
  return entry;
};
const alloc = (tag, capacity, values = []) => {
  const handle = next++;
  entries.set(key(handle), { tag, capacity, values });
  return handle;
};
const env = {
  spx_add: (a, b) => a + b,
  spx_sub: (a, b) => a - b,
  spx_mul: (a, b) => a * b,
  spx_div: (a, b) => a / b,
  spx_rem: (a, b) => a % b,
  spx_neg: a => -a,
  spx_contract_fail: code => { throw Error(`unexpected contract ${code}`); },
  spx_vec_with_capacity: (tag, capacity) => {
    const n = Number(capacity);
    return Number.isSafeInteger(n) && n >= 0 && n <= 8192 ? alloc(tag, n) : 0n;
  },
  spx_vec_push: (source, tag, value) => {
    const old = read(source, tag);
    if (old.values.length >= old.capacity) return 0n;
    const values = [...old.values, value];
    entries.delete(key(source));
    return alloc(tag, old.capacity, values);
  },
  spx_vec_len: (source, tag) => BigInt(read(source, tag).values.length),
  spx_vec_capacity: (source, tag) => BigInt(read(source, tag).capacity),
  spx_vec_get: (source, tag, index) => {
    const old = read(source, tag);
    const n = Number(index);
    if (!Number.isSafeInteger(n) || n < 0 || n >= old.values.length) throw Error('vector index');
    return old.values[n];
  },
  spx_vec_drop: source => {
    if (!entries.delete(key(source))) throw Error('double vector drop');
  },
};
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[1]), { env });
const observed = instance.exports.semaprax_main();
if (observed !== 9n || entries.size !== 0) {
  throw Error(`Core Wasm list result ${observed}, live vectors ${entries.size}`);
}
"#;
    let run = Command::new(node)
        .args(["--input-type=module", "--eval", script])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "Core Wasm stdout={} stderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
