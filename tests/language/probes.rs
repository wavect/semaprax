use crate::temp_dir::TempDir;
use semaprax::{ast::Program, codegen, wasm};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) fn write_corpus(source: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new("language-corpus");
    let path = dir.join("corpus.spx");
    std::fs::write(&path, source).unwrap();
    (dir, path)
}

pub(super) fn interpret_canonical(
    source: &str,
    function: &str,
) -> semaprax::interpreter::Interpretation {
    use semaprax::interpreter::{interpret, InterpreterOptions};
    let dir = TempDir::new("language-interpreter");
    let path = dir.join("corpus.spx");
    let program = semaprax::parse(source, &path).unwrap();
    std::fs::write(&path, semaprax::format::canonical(&program)).unwrap();
    interpret(&path, function, &[], &InterpreterOptions::default()).unwrap()
}

pub(super) fn run_native(program: &Program) -> Output {
    let dir = TempDir::new("language-native");
    let binary = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    codegen::build(program, &binary).unwrap();
    Command::new(binary).output().unwrap()
}

pub(super) fn verify_web(program: &Program, args: &[&str]) -> Output {
    let dir = TempDir::new("language-web");
    let web = dir.join("web");
    wasm::build_web(program, &web).unwrap();
    Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs"))
        .arg(web)
        .args(args)
        .output()
        .unwrap()
}

pub(super) fn assert_native_main_exit_at_o0_o2(generated: &str, label: &str, expected: i32) {
    let main_symbol = crate::native_names::declaration("app.main");
    let probe = format!(
        r#"
int main(void) {{
    struct spx_status_entry entries[UINT32_C(32)];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(64), entries, UINT32_C(32), NULL, NULL, NULL)) return 10;
    int64_t result = 0;
    if ({main_symbol}(&context, &result) != SPX_STATUS_SUCCESS) return 11;
    return (int)result;
}}
"#,
    );
    crate::native_probe::with_native_probe(generated, &probe, label, |executable, optimization| {
        let executed = Command::new(executable).output().unwrap();
        assert_eq!(
            executed.status.code(),
            Some(expected),
            "{label} program exited unexpectedly at {optimization}: {}",
            String::from_utf8_lossy(&executed.stderr)
        );
    });
}

pub(super) fn run_scalar_probe(bytes: &[u8], expected: i64, label: &str) -> Output {
    const RUNNER: &str = r#"import { readFile } from "node:fs/promises";
const fail = (name) => () => { throw new Error(`unexpected host import ${name}`); };
const bytes = await readFile(process.argv[2]);
const expected = BigInt(process.argv[3]);
const { instance } = await WebAssembly.instantiate(bytes, { env: {
  spx_add: fail("spx_add"), spx_sub: fail("spx_sub"), spx_mul: fail("spx_mul"),
  spx_div: fail("spx_div"), spx_rem: fail("spx_rem"), spx_neg: fail("spx_neg"),
  spx_contract_fail: fail("spx_contract_fail"),
} });
for (let index = 0; index < 4096; index += 1) {
  const observed = instance.exports.semaprax_main();
  if (observed !== expected) throw new Error(`result mismatch ${observed}`);
}
"#;
    let script = format!("{RUNNER}console.log(\"{label}-wasm-ok\");\n");
    crate::node_probe::run_node_probe(bytes, &script, &[expected.to_string()])
}

pub(super) fn interpret_main(source: &str, stem: &str) -> serde_json::Value {
    use semaprax::interpreter::{self, InterpreterOptions, DEFAULT_MAX_STEPS};
    let path = crate::temp_source::write_named("main.spx", source);
    let options = InterpreterOptions::new(65536, DEFAULT_MAX_STEPS).unwrap();
    let envelope = interpreter::interpret(&path, "app.main", &[], &options)
        .unwrap_or_else(|errors| panic!("{stem}: {errors:?}"))
        .envelope;
    serde_json::from_str(&envelope).unwrap()
}

/// Keep child compiler scratch inside this invocation's fixture, including
/// executables retained when a checked failure exits the CLI early.
pub(super) fn run_cli(source: &str, stem: &str, native: bool) -> Output {
    let dir = TempDir::new("language-cli");
    let path = dir.join("main.spx");
    std::fs::write(&path, source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.arg("run").arg(&path);
    if native {
        command.arg("--native");
    }
    for key in ["TMPDIR", "TMP", "TEMP"] {
        command.env(key, dir.path());
    }
    let output = command
        .output()
        .unwrap_or_else(|err| panic!("{stem}: {err}"));
    dir.close().unwrap();
    output
}

/// A failed run keeps what it had printed, and its report says so after
/// anything was printed (#3039). The program prints to stdout only.
pub(super) fn keeps_output(stdout: &str, stderr: &str) {
    let note = semaprax::source_command::published_output(stdout.as_bytes(), b"");
    let line = note
        .as_deref()
        .unwrap_or("  published before the failure: ");
    let expected = usize::from(note.is_some());
    assert_eq!(stderr.matches(line).count(), expected, "{stderr}");
}

/// A failure report without the lines that quote the source and its position:
/// two spellings of one operation differ only there.
pub(super) fn failure_meaning(report: &str) -> Vec<&str> {
    report
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !line.starts_with("fault: ") && !line.starts_with("source: ")
        })
        .collect()
}

pub(super) fn native_cli(source: &str, stem: &str) -> (bool, String, String) {
    let output = run_cli(source, stem, true);
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

pub(super) fn checked_scalar_wasm(source: &str, stem: &str, path: &str) -> Option<String> {
    checked_wasm_with_owners(source, stem, path, "")
}

pub(super) fn checked_wasm_with_owners(
    source: &str,
    stem: &str,
    path: &str,
    owners: &str,
) -> Option<String> {
    if !crate::backend_tools::command_available("node") {
        return None;
    }
    let program = semaprax::parse(source, Path::new(path)).unwrap();
    let bytes = wasm::emit_module(&program).unwrap();
    assert_eq!(bytes, wasm::emit_module(&program).unwrap(), "{stem}");
    const NODE_RUNNER: &str = r#"import { readFile } from "node:fs/promises";
const bytes = await readFile(process.argv[2]);
const SPX_MIN = -(2n ** 63n), SPX_MAX = 2n ** 63n - 1n;
const bounded = (value, what) => {
  if (value < SPX_MIN || value > SPX_MAX) throw new RangeError(`checked ${what} failure`);
  return value;
};
// Copy-scalar vectors: every token is used once and settled before the exit.
let next = 1n;
const vectors = new Map();
const read = (token, tag) => {
  const vector = vectors.get(token);
  if (!vector || vector.tag !== tag) throw new Error("vector carrier");
  return vector;
};
const alloc = (tag, capacity, values) => { vectors.set(next, { tag, capacity, values }); return next++; };
const renew = (token, tag, values) => {
  const { capacity } = read(token, tag);
  vectors.delete(token);
  return alloc(tag, capacity, values);
};
const env = {
  spx_add: (a, b) => bounded(a + b, "addition"),
  spx_sub: (a, b) => bounded(a - b, "subtraction"),
  spx_mul: (a, b) => bounded(a * b, "multiplication"),
  spx_div: (a, b) => a / b,
  spx_rem: (a, b) => a % b,
  spx_neg: (a) => bounded(-a, "negation"),
  spx_contract_fail: () => { console.log("contract-failure"); process.exit(0); },
  // Aggregate modules declare the byte ABI even when their scalar
  // operations never use a byte buffer. Reject any unexpected access.
  ...Object.fromEntries(["copy","get","drop","as_slice"].map(op =>
    ["spx_bytes_"+op, () => { throw new Error("unexpected byte operation: "+op); }])),
  ...ownerImports,
  spx_vec_with_capacity: (tag, capacity) => alloc(tag, Number(capacity), []),
  spx_vec_push: (token, tag, bits) => {
    const { capacity, values } = read(token, tag);
    return values.length < capacity ? renew(token, tag, [...values, bits]) : 0n;
  },
  spx_vec_set: (token, tag, index, bits) => {
    const { values } = read(token, tag);
    return Number(index) < values.length ? renew(token, tag, values.with(Number(index), bits)) : 0n;
  },
  spx_vec_clear: (token, tag) => { read(token, tag); return renew(token, tag, []); },
  spx_vec_len: (token, tag) => BigInt(read(token, tag).values.length),
  spx_vec_get: (token, tag, index) => {
    const { values } = read(token, tag);
    if (Number(index) >= values.length) throw new RangeError("vector index");
    return values[Number(index)];
  },
  spx_vec_capacity: (token, tag) => BigInt(read(token, tag).capacity),
  spx_vec_reserve_exact: (token, tag, additional) => {
    const { capacity, values } = read(token, tag);
    vectors.delete(token);
    return alloc(tag, Math.max(capacity, values.length + Number(additional)), values);
  },
  spx_vec_drop: (token) => { if (!vectors.delete(token)) throw new Error("vector drop"); },
};
// A module that knows texts or owned elements imports the second generation of
// the vector operations, which means the same for scalars. Operations on texts
// and owned elements are linked, and any call of them is an error.
const module = new WebAssembly.Module(bytes);
for (const { name } of WebAssembly.Module.imports(module)) {
  if (name in env) continue;
  if (/^spx_vec_[a-z_]+_v2$/.test(name) && name.slice(0, -3) in env) env[name] = env[name.slice(0, -3)];
  else if (/^spx_(string|vec_leaf)_/.test(name)) env[name] = () => { throw new Error("unexpected owner operation: " + name); };
}
const instance = new WebAssembly.Instance(module, { env });
const result = instance.exports.semaprax_main();
if (vectors.size !== 0) throw new Error("vector leak");
checkOwners();
console.log(String(result));
"#;
    let owners = if owners.is_empty() {
        "const ownerImports = {}; const checkOwners = () => {};"
    } else {
        owners
    };
    let script = format!("{owners}\n{NODE_RUNNER}");
    let output = crate::node_probe::run_node_probe(&bytes, &script, &[]);
    assert!(
        output.status.success(),
        "Node leg {stem} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(super) fn assert_scalar_view(path: &Path, code: &str, value: &str, domain: &str, id: &str) {
    let host =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/owned_data/owned_leaf_vec/host.js");
    let output = Command::new("node")
        .arg(host)
        .arg(path)
        .args([code, value, "scalar-view", domain])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{id}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
