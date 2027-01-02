//! Bounded YAML configuration over supplied bytes. Expected trees, encodings and
//! faults are written down here, never derived from the parser under test.
use super::{
    compile_c, interpreter_i64, packages, run_and_capture_i64, run_examples_and_conformance,
    temporary, wasm_host,
};
use semaprax::{codegen, format, project, wasm};
use std::process::Command;

const COMPILER_STACK_BYTES: usize = 16 * 1024 * 1024;

#[test]
fn yaml_executes_on_all_three_backends() {
    run_examples_and_conformance(
        packages()
            .into_iter()
            .filter(|package| package.module == "std.yaml")
            .collect(),
    );
}

struct Case {
    label: String,
    /// The body of one `fn() -> i64`.
    body: String,
    expected: i64,
}

fn array(bytes: &[u8]) -> String {
    let items = bytes
        .iter()
        .map(|byte| format!("{byte}u8"))
        .collect::<Vec<_>>();
    format!("[{}]", items.join(", "))
}

/// A body that sees `bytes` as `view`.
fn over(label: &str, bytes: &[u8], expression: &str, expected: i64) -> Case {
    // An empty document is the empty range of a one-byte array.
    let body = if bytes.is_empty() {
        format!("let raw = [0u8]; let whole = array_as_slice(raw); let view = byte_range(whole, 0usize, 0usize); {expression}")
    } else {
        format!(
            "let raw = {}; let view = array_as_slice(raw); {expression}",
            array(bytes)
        )
    };
    Case {
        label: label.to_owned(),
        body,
        expected,
    }
}

/// The fault code times one million plus the fault offset.
fn fault(bytes: &[u8], code: i64, offset: i64) -> Case {
    over(
        &String::from_utf8_lossy(bytes),
        bytes,
        "fault_of(view, default_limits())",
        code * 1_000_000 + offset,
    )
}

fn limited(label: &str, document: &str, limits: [usize; 3], expected: i64) -> Case {
    let [bytes, depth, nodes] = limits;
    over(
        label,
        document.as_bytes(),
        &format!("let limits = Limits {{ bytes: {bytes}, depth: {depth}, nodes: {nodes} }}; fault_of(view, limits) / 1000000"),
        expected,
    )
}

/// `source` must encode to exactly `canonical`, and `canonical` to itself.
fn encodes(source: &str, canonical: &str) -> [Case; 2] {
    [source, canonical].map(|document| {
        over(
            document,
            document.as_bytes(),
            &format!(
                "let other = {}; let want = array_as_slice(other); encoded_as(view, want)",
                array(canonical.as_bytes())
            ),
            0,
        )
    })
}

const HELPERS: &str = r#"module consumer.app;
use type @id("std.yaml.content") from std.yaml as Content;
use type @id("std.yaml.limits") from std.yaml as Limits;
use type @id("std.yaml.tree") from std.yaml as Tree;
use function @id("std.yaml.default-limits") from std.yaml as default_limits;
use function @id("std.yaml.encode") from std.yaml as encode;
use function @id("std.yaml.fault-offset") from std.yaml as fault_offset;
use function @id("std.yaml.node-count") from std.yaml as node_count;
use function @id("std.yaml.parse") from std.yaml as parse;
use function @id("std.yaml.parse-fault") from std.yaml as parse_fault;
use function @id("std.yaml.scalar-type") from std.yaml as scalar_type;

@id("consumer.fault-of")
fn fault_of(view: borrow Slice<u8>, limits: Limits) -> i64
{
    let tree = parse(view, limits);
    let code = parse_fault(tree);
    if code == 0 { if node_count(tree) > 0 { 0 } else { 99 } } else { code * 1000000 + fault_offset(tree) }
}

@id("consumer.pick")
fn pick(view: borrow Slice<u8>, index: i64) -> u8
{
    match byte_get(view, usize_from_i64(index)) { Option::Some { value } => value, Option::None {} => 0u8, }
}

@id("consumer.same")
fn same(left: borrow Slice<u8>, right: borrow Slice<u8>) -> bool
{
    let length = i64_from_usize(byte_len(left));
    let mut index = 0;
    let mut equal = byte_len(left) == byte_len(right);
    while index < length && equal {
        equal = pick(left, index) == pick(right, index);
        index = index + 1;
        0
    }
    equal
}

@id("consumer.encoded-as")
fn encoded_as(view: borrow Slice<u8>, want: borrow Slice<u8>) -> i64
{
    let tree = parse(view, default_limits());
    let written = encode(view, tree);
    let equal = match borrow written { Content { data, fault } => fault == 0 && same(bytes_as_slice(data), want), };
    if parse_fault(tree) != 0 { 1 } else { if equal { 0 } else { 2 } }
}

@id("consumer.type-of")
fn type_of(view: borrow Slice<u8>) -> i64
{
    let tree = parse(view, default_limits());
    scalar_type(view, tree, 1)
}

@id("consumer.flood")
fn flood(size: i64, unit: borrow str) -> i64
{
    let pattern = str_as_bytes(unit);
    let period = i64_from_usize(byte_len(pattern));
    let mut data = bytes_zeroed_bounded(usize_from_i64(size), 65537usize);
    let mut index = 0;
    while index < size {
        let byte = pick(pattern, index % period);
        data = bytes_set(data, usize_from_i64(index), byte);
        index = index + 1;
        0
    }
    fault_of(bytes_as_slice(data), default_limits()) / 1000000
}
"#;

/// One consumer whose `main` returns the one-based number of the first failing
/// case, so every engine reports the same diagnosis.
fn consumer(cases: &[Case]) -> String {
    let mut source = HELPERS.to_owned();
    let mut checks = String::new();
    for (index, case) in cases.iter().enumerate() {
        source.push_str(&format!(
            "\n@id(\"consumer.case-{index}\")\nfn case_{index}() -> i64\n{{\n    {}\n}}\n",
            case.body
        ));
        checks.push_str(&format!(
            "    if failed == 0 && case_{index}() != {} {{ failed = {}; }}\n",
            case.expected,
            index + 1
        ));
    }
    source.push_str(&format!(
        "\n@id(\"consumer.main\")\nfn main() -> i64\n{{\n    let mut failed = 0;\n{checks}    failed\n}}\n"
    ));
    format::canonical(&semaprax::parse(&source, "yaml-consumer.spx").unwrap())
}

fn assert_cases(engine: &str, cases: &[Case], value: i64) {
    let failed = usize::try_from(value).ok().and_then(|n| n.checked_sub(1));
    let label = failed.and_then(|index| cases.get(index)).map(|c| &c.label);
    assert_eq!(value, 0, "{engine}: case {label:?} failed");
}

/// One execution path admits 2,097,152 owned bytes, which bounds `per_program`.
fn run_everywhere(label: &'static str, cases: Vec<Case>, per_program: usize) {
    std::thread::Builder::new()
        .stack_size(COMPILER_STACK_BYTES)
        .spawn(move || {
            for cases in cases.chunks(per_program) {
                run_program(label, cases);
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload));
}

fn run_program(label: &str, cases: &[Case]) {
    let scratch = temporary(label);
    std::fs::create_dir_all(scratch.join("src")).unwrap();
    std::fs::write(
        scratch.join("semaprax.toml"),
        "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"yaml-consumer\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"consumer.app\"\nsources = [\"src/app.spx\", \"src/tests.spx\"]\ntests = [\"consumer.tests\"]\n\n[exports]\nweb = []\n\n[dependencies]\nstd.yaml = \"=0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        scratch.join("src/tests.spx"),
        "module consumer.tests;\n\n@id(\"consumer.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
    )
    .unwrap();
    std::fs::write(scratch.join("src/app.spx"), consumer(cases)).unwrap();
    project::with_authenticated_project(&scratch.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions::new(1_048_576, 160_000_000).unwrap();
        let entry = snapshot.execute_entry(&options)?;
        assert_cases(
            "interpreter",
            cases,
            interpreter_i64(entry.outcome(), label),
        );
        let program = snapshot.entry_program();
        let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            let binary = scratch.join(format!("yaml{optimization}"));
            compile_c(&c, &binary, optimization);
            assert_cases(optimization, cases, run_and_capture_i64(&binary));
        }
        let module = wasm::emit_resolved_module(program).map_err(|error| vec![error])?;
        std::fs::write(scratch.join("yaml.wasm"), module).unwrap();
        // One node table, the encoded bytes and the measuring owner at most.
        std::fs::write(
            scratch.join("yaml.mjs"),
            wasm_host::wasm_conformance_js("yaml.wasm", 3, 0, None),
        )
        .unwrap();
        let node = Command::new("node")
            .arg("yaml.mjs")
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Core Wasm {label}: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        Ok(())
    })
    .unwrap();
    std::fs::remove_dir_all(scratch).unwrap();
}

const WORKFLOW: &str = r#"name: Release   # shown in the list
on:
  push:
    branches: [main, 'release/**']
    tags: ["v*"]
  workflow_dispatch: {}
permissions:
  contents: read
env:
  RETRIES: 03
  RATIO: 1.50
  ENABLED: yes

jobs:
  build:
    if: ${{ github.ref }}
    runs-on: ubuntu-latest
    steps:
      # Pinned by review.
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - name: "Build: all"
        run: |
          echo "one"

          make  all
"#;
const WORKFLOW_CANONICAL: &str = r#""name": "Release"
"on":
  "push":
    "branches":
      - "main"
      - "release/**"
    "tags":
      - "v*"
  "workflow_dispatch": {}
"permissions":
  "contents": "read"
"env":
  "RETRIES": 03
  "RATIO": 1.50
  "ENABLED": "yes"
"jobs":
  "build":
    "if": "${{ github.ref }}"
    "runs-on": "ubuntu-latest"
    "steps":
      - "uses": "actions/checkout@v4"
        "with":
          "fetch-depth": 0
      - "name": "Build: all"
        "run": "echo \"one\"\n\nmake  all\n"
"#;
/// Every scalar as text, which is how PyYAML's `BaseLoader` reads it.
const WORKFLOW_JSON: &str = r#"{"name": "Release", "on": {"push": {"branches": ["main", "release/**"], "tags": ["v*"]}, "workflow_dispatch": {}}, "permissions": {"contents": "read"}, "env": {"RETRIES": "03", "RATIO": "1.50", "ENABLED": "yes"}, "jobs": {"build": {"if": "${{ github.ref }}", "runs-on": "ubuntu-latest", "steps": [{"uses": "actions/checkout@v4", "with": {"fetch-depth": "0"}}, {"name": "Build: all", "run": "echo \"one\"\n\nmake  all\n"}]}}}"#;

const DEPLOYMENT: &str = "---\r\nkind: 'it''s'\r\nspec:\r\n- - a\r\n  - \"\\x41\\u00e9\\t\\U0001F600\"\r\n- keep: |+\r\n    x\r\n     y\r\n\r\n  strip: |-\r\n    z\r\n- []\r\n";
const DEPLOYMENT_CANONICAL: &str = "\"kind\": \"it's\"\n\"spec\":\n  - - \"a\"\n    - \"Aé\\t😀\"\n  - \"keep\": \"x\\n y\\n\\n\"\n    \"strip\": \"z\"\n  - []\n";
const DEPLOYMENT_JSON: &str = r#"{"kind": "it's", "spec": [["a", "A\u00e9\t\ud83d\ude00"], {"keep": "x\n y\n\n", "strip": "z"}, []]}"#;

#[test]
fn configuration_round_trips_to_one_canonical_form() {
    let mut cases = Vec::new();
    cases.extend(encodes(WORKFLOW, WORKFLOW_CANONICAL));
    cases.extend(encodes(DEPLOYMENT, DEPLOYMENT_CANONICAL));
    // Absent values, typed keys, quoted numbers and a hidden control character.
    cases.extend(encodes(
        "a:\nb:\n-\n- '1'\n1: ~\n\"2\": \"\\e\"\nc: |\n\n",
        "\"a\": null\n\"b\":\n  - null\n  - \"1\"\n1: ~\n\"2\": \"\\u001B\"\n\"c\": \"\"\n",
    ));
    cases.extend(encodes("# only a comment\n", "null\n"));
    run_everywhere("yaml-round-trip", cases, 4);
}

#[test]
fn plain_scalars_follow_the_core_schema() {
    let groups: &[(i64, &[&str])] = &[
        (1, &["~", "null", "Null", "NULL", ""]),
        (2, &["true", "False", "TRUE"]),
        (
            3,
            &["0", "-12", "+3", "0o17", "0xfF", "99999999999999999999"],
        ),
        (4, &["1.50", ".5", "1.", "-1e+9", "-.inf", ".NaN"]),
        (
            5,
            &[
                "on", "off", "yes", "no", "nULL", "tRUE", "1_000", "0o8", "1e", ".", ".Nan",
                "1.2.3", "'1'", "\"true\"", "12:30", "-x", "a#b", "http://x",
            ],
        ),
    ];
    let cases = groups
        .iter()
        .flat_map(|(kind, texts)| {
            texts.iter().map(move |text| {
                let document = format!("k: {text}\n");
                over(text, document.as_bytes(), "type_of(view)", *kind)
            })
        })
        .collect();
    run_everywhere("yaml-types", cases, 16);
}

#[test]
fn refused_documents_have_stable_faults_and_offsets() {
    let cases: &[(&str, i64, i64)] = &[
        // Malformed indentation and syntax.
        ("a:\n  b: 1\n c: 2\n", 3, 11),
        ("a: 1\n  b: 2\n", 3, 7),
        ("- a\n b: 1\n", 3, 5),
        ("a: 1\n- b\n", 3, 5),
        ("a:\n\tb: 1\n", 3, 3),
        ("-\ta: 1\n", 3, 0),
        ("a: b: c\n", 3, 3),
        ("a: - b\n", 3, 3),
        ("a: 'b' c\n", 3, 6),
        ("a: \"b", 3, 3),
        ("a: \"\\q\"\n", 3, 3),
        ("a: \"\\ud800\"\n", 3, 3),
        ("a: [b", 3, 5),
        ("a: [,]\n", 3, 4),
        ("a: @b\n", 3, 3),
        (": a\n", 3, 0),
        ("a: |\n   \n  b\n", 3, 3),
        // Valid YAML outside the subset.
        ("a: >\n  b\n", 4, 3),
        ("a: |2\n   b\n", 4, 3),
        ("a: {b: 1}\n", 4, 3),
        ("a: [[b]]\n", 4, 4),
        ("a: [b,\n  c]\n", 4, 6),
        ("a: [b: c]\n", 4, 5),
        ("a: b\n  c\n", 4, 7),
        ("a: \"b\n  c\"\n", 4, 3),
        ("? a\n: b\n", 4, 0),
        ("%YAML 1.2\n---\na: 1\n", 4, 0),
        ("a: 1\n---\nb: 2\n", 4, 5),
        ("a: 1\n...\n", 4, 5),
        // Nothing expands, so an alias bomb stops at its first anchor.
        ("a: &a [x, x]\nb: &b [*a, *a]\n", 5, 3),
        ("a: *b\n", 5, 3),
        ("a: [*b]\n", 5, 4),
        ("a: !!python/object:os.system x\n", 5, 3),
        ("&a b: 1\n", 5, 0),
        ("a:\n  <<: b\n", 5, 5),
        // Duplicates compare by decoded text.
        ("a: 1\nb: 2\na: 3\n", 6, 10),
        ("a: 1\n\"\\x61\": 2\n", 6, 5),
        ("x:\n- a: 1\n  a: 2\n", 6, 12),
        // Characters.
        ("a: \0\n", 1, 3),
        ("a: \rb\n", 1, 3),
        ("a: \u{85}\n", 1, 3),
        ("a: \u{2028}\n", 1, 3),
        ("\u{feff}a: 1\n", 1, 0),
    ];
    let mut all = cases
        .iter()
        .map(|(text, code, offset)| fault(text.as_bytes(), *code, *offset))
        .collect::<Vec<_>>();
    for bytes in [
        &b"a: \xff\n"[..],
        b"a: \xc0\x80\n",
        b"a: \xed\xa0\x80\n",
        b"a: \xe2\x98",
    ] {
        all.push(fault(bytes, 1, 3));
    }
    // Aa and BB have equal polynomial-31 fingerprints. Compare decoded
    // text up to the per-key budget, even with hostile collisions.
    let collisions = (0..9)
        .map(|n| {
            let mut key = String::new();
            for bit in 0..4 {
                key.push_str(if n & (1 << bit) == 0 { "Aa" } else { "BB" });
            }
            format!("{key}: 1\n")
        })
        .collect::<Vec<_>>();
    let admitted = collisions[..8].concat();
    all.push(fault(admitted.as_bytes(), 0, 0));
    all.push(fault(
        collisions.concat().as_bytes(),
        2,
        admitted.len() as i64,
    ));
    // The same key in two mappings is no duplicate.
    all.push(fault(b"- a: 1\n- a: 2\n", 0, 0));
    run_everywhere("yaml-faults", all, 16);
}

#[test]
fn limits_admit_their_exact_value_and_refuse_the_next() {
    let document = "a:\n- b\n";
    let size = document.len();
    let nested = |depth: usize| format!("{}x\n", "- ".repeat(depth));
    let wide = |count: usize| (0..count).map(|n| format!("{n}:\n")).collect::<String>();
    let keyed = |size: usize| format!("{}: 1\n", "k".repeat(size));
    let flood = |label: &str, size: usize, unit: &str, expected: i64| Case {
        label: label.to_owned(),
        body: format!("let unit = str\"{unit}\"; flood({size}, unit)"),
        expected,
    };
    let cases = vec![
        // One mapping, one sequence and one scalar.
        limited("all exact", document, [size, 2, 3], 0),
        limited("one byte short", document, [size - 1, 2, 3], 2),
        limited("one level short", document, [size, 1, 3], 2),
        limited("one node short", document, [size, 2, 2], 2),
        limited("raised limit", document, [65_537, 2, 3], 2),
        limited("32 levels", &nested(32), [65_536, 32, 2_048], 0),
        limited("33 levels", &nested(33), [65_536, 32, 2_048], 2),
        limited("170-byte key", &keyed(170), [65_536, 32, 2_048], 0),
        limited("171-byte key", &keyed(171), [65_536, 32, 2_048], 2),
        limited("512 entries", &wide(512), [65_536, 32, 2_048], 0),
        limited("513 entries", &wide(513), [65_536, 32, 2_048], 2),
        flood("2,048 nodes", 2 * 2_047, "-\\n", 0),
        flood("2,049 nodes", 2 * 2_048, "-\\n", 2),
        flood("65,536 bytes", 65_536, "#", 0),
        flood("65,537 bytes", 65_537, "#", 2),
    ];
    run_everywhere("yaml-limits", cases, 8);
}

/// PyYAML reads each source and its canonical form to the same written-down
/// tree. The encoder is tied to that form by the round-trip test above.
#[test]
#[ignore = "needs python3 with PyYAML; compares the admitted subset with an independent reader"]
fn admitted_subset_matches_an_independent_reader() {
    let scratch = temporary("yaml-independent");
    std::fs::create_dir_all(&scratch).unwrap();
    for (name, source, canonical, json) in [
        ("workflow", WORKFLOW, WORKFLOW_CANONICAL, WORKFLOW_JSON),
        (
            "deployment",
            DEPLOYMENT,
            DEPLOYMENT_CANONICAL,
            DEPLOYMENT_JSON,
        ),
    ] {
        for (suffix, text) in [
            ("source.yaml", source),
            ("canonical.yaml", canonical),
            ("json", json),
        ] {
            std::fs::write(scratch.join(format!("{name}.{suffix}")), text).unwrap();
        }
        let script = "import json, sys, yaml\n\
             name = sys.argv[1]\n\
             want = json.load(open(name + '.json', encoding='utf-8'))\n\
             for form in ('source', 'canonical'):\n\
             \x20   with open(name + '.' + form + '.yaml', 'rb') as stream:\n\
             \x20       got = yaml.load(stream, Loader=yaml.BaseLoader)\n\
             \x20   assert got == want, (form, got)\n";
        let output = Command::new("python3")
            .args(["-I", "-c", script, name])
            .current_dir(&scratch)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(scratch).unwrap();
}
