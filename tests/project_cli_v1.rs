use crate::standalone_cli::{cli, stderr, stdout};
use std::collections::BTreeMap;
use std::path::Path;

use wasmparser::{ExternalKind, Parser, Payload};

#[path = "project_cli_v1/boundary_answers.rs"]
mod boundary_answers;
#[path = "project_cli_v1/declared_collections.rs"]
mod declared_collections;
#[path = "project_cli_v1/declared_inputs.rs"]
mod declared_inputs;
#[path = "project_cli_v1/edit_scope.rs"]
mod edit_scope;
#[path = "project_cli_v1/effect_comparison.rs"]
mod effect_comparison;
#[path = "project_cli_v1/import_preview.rs"]
mod import_preview;
#[path = "project_cli_v1/native_test.rs"]
mod native_test;

#[path = "support/backend_tools.rs"]
mod backend_tools;
#[path = "support/calculator_project.rs"]
mod calculator_project;
#[allow(
    dead_code,
    reason = "Shared digest helpers; this harness uses only sha256_hex."
)]
#[path = "support/sha256.rs"]
mod sha256;
#[path = "support/standalone_cli.rs"]
mod standalone_cli;
#[path = "support/temp_dir.rs"]
mod temp_dir;

const WEB_INVENTORY: &[&str] = &[
    "app.wasm",
    "index.html",
    "package.json",
    "semaprax.bindings.d.ts",
    "semaprax.bindings.js",
    "semaprax.js",
    "semaprax.scalar-exports.json",
];
const WEB_EXPORTS: &[&str] = &[
    "calculator.add",
    "calculator.divide",
    "calculator.is-negative",
    "calculator.multiply",
    "calculator.not",
    "calculator.subtract",
];

struct Fixture {
    root: temp_dir::TempDir,
}

fn fixture(label: &str) -> Fixture {
    Fixture {
        root: calculator_project::calculator(&format!("project-cli-v1-{label}")),
    }
}

fn package_files(directory: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            (
                entry.file_name().into_string().unwrap(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

fn raw_symbol(id: &str) -> String {
    let mut symbol = String::from("spx_scalar_");
    for byte in id.bytes() {
        symbol.push_str(&format!("{byte:02x}"));
    }
    symbol
}

fn wasm_function_exports(bytes: &[u8]) -> Vec<String> {
    Parser::new(0)
        .parse_all(bytes)
        .filter_map(|payload| match payload.unwrap() {
            Payload::ExportSection(section) => Some(
                section
                    .into_iter()
                    .filter_map(|export| {
                        let export = export.unwrap();
                        (export.kind == ExternalKind::Func).then(|| export.name.to_owned())
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn implicit_and_explicit_project_checks_authenticate_the_same_manifest() {
    let fixture = fixture("check");
    let implicit = cli(&fixture.root, &["check"]);
    assert!(
        implicit.status.success(),
        "implicit check failed: {}",
        stderr(&implicit)
    );

    let explicit_path = fixture.root.join("semaprax.toml");
    let explicit = cli(
        &fixture.root,
        &["check", "--manifest-path", explicit_path.to_str().unwrap()],
    );
    assert!(
        explicit.status.success(),
        "explicit check failed: {}",
        stderr(&explicit)
    );
    assert_eq!(stdout(&implicit), stdout(&explicit));
    assert!(stdout(&implicit).starts_with("verified project calculator (sha256:"));

    let named = cli(&fixture.root, &["check", "semaprax.toml"]);
    assert!(
        named.status.success(),
        "named check failed: {}",
        stderr(&named)
    );
    assert_eq!(stdout(&implicit), stdout(&named));

    let json_default = cli(&fixture.root, &["check", "--json"]);
    assert!(
        json_default.status.success(),
        "JSON default check failed: {}",
        stderr(&json_default)
    );
    let json_default_value: serde_json::Value =
        serde_json::from_str(stdout(&json_default).trim_end()).unwrap();
    assert_eq!(json_default_value["status"], "verified");
    assert_eq!(json_default_value["name"], "calculator");
    let json_explicit = cli(
        &fixture.root,
        &[
            "check",
            "--json",
            "--manifest-path",
            explicit_path.to_str().unwrap(),
        ],
    );
    assert!(
        json_explicit.status.success(),
        "JSON explicit check failed: {}",
        stderr(&json_explicit)
    );
    assert_eq!(stdout(&json_explicit), stdout(&json_default));
}

#[test]
fn directory_operands_select_the_project_manifest() {
    let fixture = fixture("directory");
    let manifest = cli(&fixture.root, &["check", "semaprax.toml"]);
    assert!(manifest.status.success(), "{}", stderr(&manifest));
    let root = fixture.root.to_str().unwrap();
    for operand in [".", "./", root] {
        let directory = cli(&fixture.root, &["check", operand]);
        assert!(
            directory.status.success(),
            "check {operand} failed: {}",
            stderr(&directory)
        );
        assert_eq!(stdout(&directory), stdout(&manifest), "check {operand}");
    }
    let run = cli(&fixture.root, &["run", "."]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "42\n");
    let test = cli(&fixture.root, &["test", root]);
    assert!(test.status.success(), "{}", stderr(&test));
    assert_eq!(stdout(&test), "project tests passed\n");
    // `fmt` resolves the same operands; the committed example is canonical.
    for operand in [".", "semaprax.toml", root] {
        let formatted = cli(&fixture.root, &["fmt", operand, "--check"]);
        assert!(
            formatted.status.success(),
            "fmt {operand}: {}",
            stderr(&formatted)
        );
        assert!(formatted.stdout.is_empty() && formatted.stderr.is_empty());
    }
    // `--manifest-path` stays exact: a directory there is not a manifest.
    let exact = cli(&fixture.root, &["check", "--manifest-path", "."]);
    assert_eq!(exact.status.code(), Some(1));
    assert!(stdout(&exact).is_empty());
    assert!(
        stderr(&exact).starts_with("error[SPX-J1"),
        "{}",
        stderr(&exact)
    );
}

#[test]
fn project_web_builds_are_manifest_owned_and_byte_exact() {
    let fixture = fixture("web");
    let implicit_output = fixture.root.join("implicit-web");
    let implicit = cli(
        &fixture.root,
        &["build", "-o", implicit_output.to_str().unwrap()],
    );
    assert!(
        implicit.status.success(),
        "implicit project web build failed: {}",
        stderr(&implicit)
    );
    assert_eq!(
        stdout(&implicit),
        format!("built project web package {}\n", implicit_output.display())
    );

    let explicit_output = fixture.root.join("explicit-web");
    let manifest = fixture.root.join("semaprax.toml");
    let explicit = cli(
        &fixture.root,
        &[
            "build",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "--target",
            "wasm",
            "--output",
            explicit_output.to_str().unwrap(),
        ],
    );
    assert!(
        explicit.status.success(),
        "explicit project web build failed: {}",
        stderr(&explicit)
    );
    assert_eq!(
        stdout(&explicit),
        format!("built project web package {}\n", explicit_output.display())
    );

    let default_output = fixture.root.join("calculator-web");
    let default = cli(&fixture.root, &["build", "--json"]);
    assert!(
        default.status.success(),
        "default JSON project build failed: {}",
        stderr(&default)
    );
    assert!(stderr(&default).is_empty());
    let report: serde_json::Value = serde_json::from_str(stdout(&default).trim()).unwrap();
    assert_eq!(report["status"], "built");
    assert_eq!(report["target"], "web");
    assert_eq!(report["product"], "project web package");
    assert_eq!(report["output"], default_output.display().to_string());

    let implicit_files = package_files(&implicit_output);
    let explicit_files = package_files(&explicit_output);
    assert_eq!(implicit_files, explicit_files);
    assert_eq!(implicit_files, package_files(&default_output));
    assert_eq!(
        implicit_files
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        WEB_INVENTORY
    );
    assert_eq!(
        wasm_function_exports(&implicit_files["app.wasm"]),
        WEB_EXPORTS
            .iter()
            .copied()
            .map(raw_symbol)
            .collect::<Vec<_>>()
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&implicit_files["semaprax.scalar-exports.json"]).unwrap();
    assert_eq!(manifest["schema"], "semaprax.web-project.v1");
    assert_eq!(manifest["project_schema"], "semaprax.project.v1");
    assert_eq!(manifest["project"], "calculator");
    assert!(manifest["project_graph_digest"]
        .as_str()
        .is_some_and(|digest| digest.starts_with("sha256:") && digest.len() == 71));
    assert_eq!(
        manifest["scalar_abi"]["functions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|function| function["stable_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        WEB_EXPORTS
    );
}

#[test]
fn standalone_project_target_error_uses_the_project_catalog() {
    let fixture = fixture("target-catalog");
    let rejected = cli(&fixture.root, &["build", "--target", "bogus"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert!(rejected.stdout.is_empty());
    assert_eq!(
        stderr(&rejected),
        "unsupported target `bogus`; available: native, web, wasm, npm, oci\n\
hint: run `semaprax build --help` for usage\n"
    );
}

#[test]
fn project_build_rejections_happen_before_any_output_clobber() {
    let fixture = fixture("rejections");
    let source = fixture.root.join("src/app.spx");
    let manifest = fixture.root.join("semaprax.toml");
    let blocked_output = fixture
        .root
        .join(format!("blocked-output{}", std::env::consts::EXE_SUFFIX));
    let sentinel = b"foreign output must survive";
    std::fs::write(&blocked_output, sentinel).unwrap();

    for (label, arguments, expected) in [
        (
            "source-and-manifest",
            vec![
                "build",
                source.to_str().unwrap(),
                "--manifest-path",
                manifest.to_str().unwrap(),
                "--target",
                "web",
                "-o",
                blocked_output.to_str().unwrap(),
            ],
            "build cannot combine an input file with --manifest-path",
        ),
        (
            "manifest-owned-export",
            vec![
                "build",
                "semaprax.toml",
                "--target",
                "web",
                "--export",
                "calculator.add",
                "-o",
                blocked_output.to_str().unwrap(),
            ],
            "Project v1 takes its entry and web exports only from the authenticated manifest",
        ),
        (
            "native-callable-target",
            vec![
                "build",
                "semaprax.toml",
                "--target",
                "native-callable",
                "--function",
                "calculator.add",
                "-o",
                blocked_output.to_str().unwrap(),
            ],
            "unsupported target `native-callable`; available: native, web, wasm, npm",
        ),
    ] {
        let output = cli(&fixture.root, &arguments);
        assert_eq!(output.status.code(), Some(2), "{label}: {output:?}");
        assert!(
            stderr(&output).contains(expected),
            "{label}: {}",
            stderr(&output)
        );
        assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel, "{label}");
    }

    let v1_npm = cli(
        &fixture.root,
        &[
            "build",
            "semaprax.toml",
            "--target",
            "npm",
            "-o",
            blocked_output.to_str().unwrap(),
        ],
    );
    assert_eq!(v1_npm.status.code(), Some(1), "{v1_npm:?}");
    assert!(stderr(&v1_npm).contains("SPX-I307"), "{}", stderr(&v1_npm));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let existing_native = cli(
        &fixture.root,
        &[
            "build",
            "semaprax.toml",
            "--target",
            "native",
            "-o",
            blocked_output.to_str().unwrap(),
        ],
    );
    assert_eq!(existing_native.status.code(), Some(1));
    assert!(
        stderr(&existing_native).contains("SPX-I307"),
        "{}",
        stderr(&existing_native)
    );
    assert!(stderr(&existing_native).contains("exists"));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let missing_build = cli(&fixture.root, &["build", "--manifest-path"]);
    assert_eq!(missing_build.status.code(), Some(2));
    assert!(stderr(&missing_build).contains("build option `--manifest-path` requires a value"));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let missing_check = cli(&fixture.root, &["check", "--manifest-path"]);
    assert_eq!(missing_check.status.code(), Some(2));
    assert!(stderr(&missing_check).contains("check option `--manifest-path` requires a value"));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let mixed_check = cli(
        &fixture.root,
        &["check", "src/app.spx", "--manifest-path", "semaprax.toml"],
    );
    assert_eq!(mixed_check.status.code(), Some(2));
    assert!(stderr(&mixed_check).contains("check cannot combine an input file"));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let unknown_check = cli(&fixture.root, &["check", "src/app.spx", "--unknown"]);
    assert_eq!(unknown_check.status.code(), Some(2));
    assert!(stderr(&unknown_check).contains("unknown check option `--unknown`"));
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);

    let existing = cli(
        &fixture.root,
        &[
            "build",
            "semaprax.toml",
            "--target",
            "web",
            "-o",
            blocked_output.to_str().unwrap(),
        ],
    );
    assert_eq!(existing.status.code(), Some(1));
    assert!(
        stderr(&existing).contains("SPX-I307"),
        "{}",
        stderr(&existing)
    );
    assert_eq!(std::fs::read(&blocked_output).unwrap(), sentinel);
}

/// A `use` of a module no listed source declares keeps its `SPX-G172` code and
/// message; the project layer adds the `help` that names the unlisted file, or
/// says that no listed file declares the module.
#[test]
fn unresolved_import_hint_names_the_unlisted_source_file() {
    let fixture = fixture("unlisted-module");
    let app = fixture.root.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    let source = source.replacen(
        "use function @id(\"calculator.divide\") from calculator.core as divide;\n",
        "use function @id(\"calculator.divide\") from calculator.core as divide;\nuse function @id(\"calculator.util.double\") from calculator.util as double;\n",
        1,
    );
    let source = source.replacen(
        "add(multiply(6, 7), subtract(divide(4, 2), 2))",
        "double(add(multiply(6, 7), subtract(divide(4, 2), 2)))",
        1,
    );
    std::fs::write(&app, &source).unwrap();
    std::fs::write(
        fixture.root.join("src/util.spx"),
        "module calculator.util;\n\n@id(\"calculator.util.double\")\nfn double(value: i64) -> i64\n{\n    value * 2\n}\n",
    )
    .unwrap();

    let unlisted = cli(&fixture.root, &["check", "."]);
    assert_eq!(unlisted.status.code(), Some(1));
    assert_eq!(
        stderr(&unlisted),
        "error[SPX-G172]: target module is missing or equals the caller module at src/app.spx:4:1\n  help: `src/util.spx` declares module `calculator.util` but is not listed under `sources` in semaprax.toml; add it there\n"
    );
    let json = cli(&fixture.root, &["check", ".", "--json"]);
    assert_eq!(json.status.code(), Some(1));
    let diagnostic: serde_json::Value = serde_json::from_str(stdout(&json).trim_end()).unwrap();
    assert_eq!(diagnostic["code"], "SPX-G172");
    assert_eq!(
        diagnostic["message"],
        "target module is missing or equals the caller module"
    );
    assert_eq!(
        diagnostic["help"],
        "`src/util.spx` declares module `calculator.util` but is not listed under `sources` in semaprax.toml; add it there"
    );

    std::fs::remove_file(fixture.root.join("src/util.spx")).unwrap();
    let missing = cli(&fixture.root, &["check", "."]);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        stderr(&missing),
        "error[SPX-G172]: target module is missing or equals the caller module at src/app.spx:4:1\n  help: no file listed under `sources` in semaprax.toml declares module `calculator.util`; declare it in a listed `.spx` file or add that file to `sources`\n"
    );

    // Listing the file resolves the import without any hint.
    std::fs::write(
        fixture.root.join("src/util.spx"),
        "module calculator.util;\n\n@id(\"calculator.util.double\")\nfn double(value: i64) -> i64\n{\n    value * 2\n}\n",
    )
    .unwrap();
    let manifest = fixture.root.join("semaprax.toml");
    let toml = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        toml.replacen(
            "\"src/tests.spx\"]",
            "\"src/tests.spx\", \"src/util.spx\"]",
            1,
        ),
    )
    .unwrap();
    let listed = cli(&fixture.root, &["check", "."]);
    assert!(listed.status.success(), "{}", stderr(&listed));
    let run = cli(&fixture.root, &["run", "."]);
    assert_eq!(stdout(&run), "84\n", "{}", stderr(&run));
}

/// A call to a function another listed module declares, without its `use`,
/// keeps `SPX-T203`; the project layer replaces the generic import template
/// with the exact `use` line for that declaration.
#[test]
fn unknown_function_hint_names_the_exact_import_line() {
    let fixture = fixture("missing-import");
    let app = fixture.root.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    let without_import = source.replacen(
        "use function @id(\"calculator.divide\") from calculator.core as divide;\n",
        "",
        1,
    );
    assert_ne!(without_import, source, "the fixture imports divide");
    std::fs::write(&app, &without_import).unwrap();

    let output = cli(&fixture.root, &["check", "."]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains(
            "help: `divide` is declared in module `calculator.core`; import it directly after the `module` line: `use function @id(\"calculator.divide\") from calculator.core as divide;`"
        ),
        "{}",
        stderr(&output)
    );

    let standard_library_call =
        without_import.replace("divide(4, 2)", "csv_record_field_into(4, 2)");
    std::fs::write(&app, standard_library_call).unwrap();
    let output = cli(&fixture.root, &["check", "."]);
    assert_eq!(output.status.code(), Some(1));
    let help = stderr(&output);
    assert!(
        help.contains("add `[dependencies] std.data.csv = \"^0.1.0\"`"),
        "{help}"
    );
    assert!(
        help.contains("from std.data.csv.decode as csv_record_field_into;"),
        "{help}"
    );
}

#[test]
fn a_scalar_project_builds_an_npm_package_that_node_imports_by_name() {
    let fixture = fixture("scalar-npm");
    let consumer = fixture.root.join("consumer");
    let output = consumer.join("node_modules/calculator");
    std::fs::create_dir_all(output.parent().unwrap()).unwrap();
    let built = cli(
        &fixture.root,
        &[
            "build",
            "semaprax.toml",
            "--target",
            "npm",
            "-o",
            output.to_str().unwrap(),
        ],
    );
    assert!(built.status.success(), "{}", stderr(&built));

    let files = package_files(&output);
    let package: serde_json::Value = serde_json::from_slice(&files["package.json"]).unwrap();
    assert_eq!(package["name"], "calculator");
    assert_eq!(package["version"], "0.0.0");
    assert_eq!(package["private"], true);
    let exports: serde_json::Value =
        serde_json::from_slice(&files["semaprax.scalar-exports.json"]).unwrap();
    for artifact in exports["artifacts"].as_array().unwrap() {
        let path = artifact["path"].as_str().unwrap();
        assert_eq!(
            artifact["sha256"],
            sha256::sha256_hex(&files[path]),
            "{path}"
        );
    }

    if !backend_tools::command_available("node") {
        return;
    }
    std::fs::write(
        consumer.join("main.mjs"),
        r#"import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { instantiateBytes } from "calculator";
const wasm = readFileSync(fileURLToPath(import.meta.resolve("calculator/app.wasm")));
const { functions } = await instantiateBytes(wasm);
const { ok, value } = functions["calculator.add"](2n, 3n);
if (!ok || value !== 5n) throw new Error("calculator.add");
"#,
    )
    .unwrap();
    let run = std::process::Command::new("node")
        // Keep the Windows verbatim prefix of the canonical fixture out of Node's argv.
        .current_dir(&consumer)
        .arg("main.mjs")
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
}
