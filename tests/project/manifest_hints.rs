//! Fix hints on the two project-shape rejections a first hand-written
//! `semaprax.toml` most often meets: a Project v1 manifest whose six lines are
//! missing, reordered, or unterminated, and an `entry` that names a module
//! other than the one declaring `main`. Codes and messages are unchanged.

use crate::temp_dir::TempDir;
use std::path::Path;
use std::process::Command;

use semaprax::project::ProjectManifest;

const V1: &str = "schema = \"semaprax.project.v1\"\nname = \"calculator\"\nentry = \"calculator.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"calculator.add\"]\ntests = [\"calculator.tests\"]\n";

#[test]
fn v1_shape_rejection_lists_the_six_lines_in_order() {
    for hostile in [
        V1.replace("tests = [\"calculator.tests\"]\n", ""),
        V1.trim_end().to_owned(),
    ] {
        let diagnostics = ProjectManifest::parse(&hostile).unwrap_err();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "SPX-J100");
        let help = diagnostics[0]
            .help
            .as_deref()
            .unwrap_or_else(|| panic!("{} carries no fix hint", diagnostics[0]));
        assert!(help.contains("six lines in this order"), "{help}");
        assert!(help.contains("`tests = "), "{help}");
    }
}

#[test]
fn v1_reordered_keys_name_the_expected_key() {
    let hostile = V1.replace(
        "name = \"calculator\"\nentry = \"calculator.app\"\n",
        "entry = \"calculator.app\"\nname = \"calculator\"\n",
    );
    let diagnostics = ProjectManifest::parse(&hostile).unwrap_err();
    assert_eq!(diagnostics[0].code, "SPX-J100");
    assert_eq!(
        diagnostics[0].message,
        "Project v1 manifest expected canonical `name` string assignment"
    );
}

#[test]
fn v1_extra_key_and_valid_manifest_keep_their_behaviour() {
    let hostile = V1.replace(
        "tests = [\"calculator.tests\"]\n",
        "tests = [\"calculator.tests\"]\nversion = \"1.0.0\"\n",
    );
    let diagnostics = ProjectManifest::parse(&hostile).unwrap_err();
    assert_eq!(diagnostics[0].code, "SPX-J100");
    assert!(diagnostics[0].help.is_some());
    assert_eq!(ProjectManifest::parse(V1).unwrap().to_canonical_toml(), V1);
}

#[test]
fn entry_naming_a_module_without_main_explains_the_entry_key() {
    let root = TempDir::new_in(Path::new(env!("CARGO_TARGET_TMPDIR")), "manifest-hints");
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project"),
        &root,
    );
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        text.replace("entry = \"calculator.app\"", "entry = \"calculator.core\""),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(&manifest)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    let combined = format!("{stdout}{stderr}");
    assert!(combined.contains("\"code\":\"SPX-G172\""), "{combined}");
    assert!(
        combined
            .contains("workspace scalar provider module `calculator.app` may not declare `main`"),
        "{combined}"
    );
    assert!(
        combined.contains("`entry` in semaprax.toml must name the module that declares `main`"),
        "{combined}"
    );
}

#[test]
fn missing_use_line_names_the_import_form() {
    let root = TempDir::new_in(Path::new(env!("CARGO_TARGET_TMPDIR")), "import-hints");
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project"),
        &root,
    );
    let app = root.join("src").join("app.spx");
    let text = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        text.replace(
            "use function @id(\"calculator.add\") from calculator.core as add;\n",
            "",
        ),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(root.join("semaprax.toml"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap()
    );
    assert!(
        combined.contains("error[SPX-T203]: unknown function `add`"),
        "{combined}"
    );
    // The hint names the exact import, not a placeholder module.
    assert!(
        combined.contains("use function @id(\"calculator.add\") from calculator.core as add;"),
        "{combined}"
    );
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn ambiguous_project_import_names_owners_before_speculative_library_advice() {
    let root = TempDir::new_in(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "project-owner-hints",
    );
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project"),
        &root,
    );
    let app = root.join("src/app.spx");
    let manifest = root.join("semaprax.toml");
    let original = std::fs::read_to_string(&app).unwrap();
    let call = "add(multiply(6, 7), subtract(divide(4, 2), 2))";
    std::fs::write(
        &app,
        original.replace(call, &format!("canonicaliz({call})")),
    )
    .unwrap();
    let text = std::fs::read_to_string(&manifest).unwrap();
    let mut extra = String::new();
    for suffix in ["alpha", "beta", "delta", "omega", "zeta"] {
        extra.push_str(&format!(", \"src/x{suffix}.spx\""));
        std::fs::write(
            root.join(format!("src/x{suffix}.spx")),
            format!("module calculator.{suffix};\n\n@id(\"{suffix}.op\")\nfn canonicaliz(value: i64) -> i64\n{{\n    value\n}}\n"),
        ).unwrap();
    }
    std::fs::write(
        &manifest,
        text.replace("\"src/tests.spx\"]", &format!("\"src/tests.spx\"{extra}]")),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(&manifest)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("error[SPX-T203]: unknown function `canonicaliz`"),
        "{combined}"
    );
    assert!(
        combined.contains("5 matching project declarations"),
        "{combined}"
    );
    let mut remaining = combined.as_str();
    for suffix in ["alpha", "beta", "delta", "omega"] {
        remaining = remaining
            .split_once(&format!("`{suffix}.op` in `calculator.{suffix}`"))
            .unwrap_or_else(|| panic!("{combined}"))
            .1;
    }
    assert!(!combined.contains("zeta.op"));
    assert!(!combined.contains("std.int.decimal"));
    assert!(!combined.contains("import it directly"));
    assert_eq!(
        std::fs::read_to_string(&app).unwrap(),
        original.replace(call, &format!("canonicaliz({call})"))
    );
}

const ADD_IMPORT: &str = "use function @id(\"calculator.add\") from calculator.core as add;";
const TARGET_MISMATCH: &str = "target module, declaration kind, or explicit identity disagrees";
const PROVIDER_MISSING: &str = "target module is missing or equals the caller module";

fn import_project() -> (TempDir, String) {
    let root = TempDir::new_in(Path::new(env!("CARGO_TARGET_TMPDIR")), "project-use-hints");
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project"),
        &root,
    );
    let app = std::fs::read_to_string(root.join("src/app.spx")).unwrap();
    (root, app)
}

fn check_import(root: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(root.join("semaprax.toml"))
        .arg("--json")
        .output()
        .unwrap()
}

fn rejected_use(root: &Path, app: &str, message: &str, line: usize) -> String {
    let path = root.join("src/app.spx");
    std::fs::write(&path, app).unwrap();
    let output = check_import(root);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-G172", "{diagnostic}");
    assert_eq!(diagnostic["message"], message, "{diagnostic}");
    assert_eq!(diagnostic["path"], "src/app.spx");
    assert_eq!(diagnostic["location"]["line"], line);
    assert_eq!(diagnostic["location"]["column"], 1);
    let help = diagnostic["help"].as_str().unwrap();
    assert!(help.len() <= 4096 && !help.chars().any(char::is_control));
    assert!(!help.contains(&root.to_string_lossy()[..]));
    assert_eq!(std::fs::read_to_string(path).unwrap(), app);
    help.to_owned()
}

fn check_correction(root: &Path, app: &str) {
    std::fs::write(root.join("src/app.spx"), app).unwrap();
    let output = check_import(root);
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn import_target_diagnoses_owner_kind_and_automatic_identity() {
    let (root, app) = import_project();
    for (source, reason) in [
        (
            app.replacen("calculator.core", "calculator.tests", 1),
            "requested provider differs",
        ),
        (
            app.replacen("use function", "use type", 1),
            "import kind differs",
        ),
    ] {
        let help = rejected_use(&root, &source, TARGET_MISMATCH, 2);
        assert!(help.contains(reason), "{help}");
        assert!(help.contains("function in module \"calculator.core\""));
        assert!(help.contains("semaprax query 'src/core.spx'"));
    }
    let provider = root.join("src/core.spx");
    let core = std::fs::read_to_string(&provider).unwrap();
    let escaped = format!("calc.\n{}", "界".repeat(90));
    std::fs::write(&provider, core.replace("calculator.add", &escaped)).unwrap();
    let wrong = app.replacen("calculator.add", &escaped, 1).replacen(
        "calculator.core",
        "calculator.tests",
        1,
    );
    let help = rejected_use(&root, &wrong, TARGET_MISMATCH, 2);
    assert!(help.contains("calc.\\n") && help.contains('…'), "{help}");
    std::fs::write(&provider, core.replace("@id(\"calculator.add\")\n", "")).unwrap();
    let automatic = app.replacen("calculator.add", "auto:calculator.core.add", 1);
    let help = rejected_use(&root, &automatic, TARGET_MISMATCH, 2);
    assert!(help.contains("identity is automatic"), "{help}");
    std::fs::write(provider, core).unwrap();
    check_correction(&root, &app);
}

#[test]
fn duplicate_import_and_alias_conflicts_locate_the_binding() {
    let (root, app) = import_project();
    let duplicate = format!("{ADD_IMPORT}\n{}", ADD_IMPORT.replace("as add", "as other"));
    let help = rejected_use(
        &root,
        &app.replace(ADD_IMPORT, &duplicate),
        "the same workspace target is imported more than once",
        3,
    );
    assert!(
        help.contains("already imported as \"add\" at 2:1"),
        "{help}"
    );
    for (source, line, expected) in [
        (
            app.replace("as divide;", "as add;"),
            3,
            "earlier import at 2:1",
        ),
        (
            app.replace("as add;", "as main;"),
            2,
            "local function at 8:4",
        ),
        (
            app.replace("as add;", "as vec_push;"),
            2,
            "built-in operation",
        ),
        (
            app.replace(
                ADD_IMPORT,
                "use type @id(\"calculator.add\") from calculator.core as Option;",
            ),
            2,
            "prelude type",
        ),
    ] {
        let help = rejected_use(
            &root,
            &source,
            "alias is duplicated or shadows a local/prelude declaration",
            line,
        );
        assert!(
            help.contains(expected) && help.contains("fresh alias"),
            "{help}"
        );
    }
    check_correction(
        &root,
        &app.replace("as add;", "as plus;").replace("add(", "plus("),
    );
}

#[test]
fn missing_module_uses_only_exact_explicit_identity_evidence() {
    let (root, app) = import_project();
    let typo = app.replacen("calculator.core", "calculator.croe", 1);
    let help = rejected_use(&root, &typo, PROVIDER_MISSING, 2);
    assert!(help.contains("module \"calculator.core\""), "{help}");
    assert!(help.contains("semaprax query 'src/core.spx'"));
    for id in ["calculator.unknown", "calculator.app.main"] {
        let help = rejected_use(
            &root,
            &typo.replacen("calculator.add", id, 1),
            PROVIDER_MISSING,
            2,
        );
        assert!(help.contains("no file listed"), "{help}");
        assert!(!help.contains("semaprax query"));
    }
    let self_import = app.replacen("calculator.core", "calculator.app", 1);
    assert!(rejected_use(&root, &self_import, PROVIDER_MISSING, 2).contains("imports from itself"));
    // Duplicate owners are refused before any provider lookup or suggestion.
    let tests = root.join("src/tests.spx");
    let test_source = std::fs::read_to_string(&tests).unwrap();
    std::fs::write(
        &tests,
        test_source.replace("calculator.tests.main", "calculator.add"),
    )
    .unwrap();
    std::fs::write(root.join("src/app.spx"), typo).unwrap();
    let output = check_import(&root);
    assert_eq!(output.status.code(), Some(1));
    let diagnostic: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-G172");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("is duplicated by"),
        "{diagnostic}"
    );
    assert_eq!(diagnostic["help"], serde_json::Value::Null);
    std::fs::write(tests, test_source).unwrap();
    check_correction(&root, &app);
}

#[test]
fn unlisted_provider_requires_complete_unique_parse_and_matching_target() {
    let (root, original) = import_project();
    let app = original
        .replacen("calculator.add", "calculator.util.add", 1)
        .replacen("calculator.core", "calculator.util", 1);
    let provider = "module calculator.util;\n\n@id(\"calculator.util.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n";
    let util = root.join("src/util.spx");
    let other = root.join("src/other.spx");
    let manifest = root.join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let hint = || rejected_use(&root, &app, PROVIDER_MISSING, 2);
    std::fs::write(&util, "module calculator.util;\nfn broken(\n").unwrap();
    let broken = hint();
    assert!(
        broken.contains("`src/util.spx`") && broken.contains("fails to parse (SPX-P"),
        "{broken}"
    );
    assert!(!broken.contains("add it there"));
    std::fs::write(&util, provider.replace("calculator.util.add", "wrong.id")).unwrap();
    assert!(hint().contains("requested explicit @id and kind"));
    std::fs::write(&util, provider).unwrap();
    std::fs::write(&other, provider).unwrap();
    let ambiguity = hint();
    assert!(
        ambiguity.contains("`src/other.spx` and `src/util.spx`"),
        "{ambiguity}"
    );
    assert!(!ambiguity.contains("add it there"));
    std::fs::write(&other, vec![b' '; 1024 * 1024 + 1]).unwrap();
    assert!(hint().contains("incomplete"));
    std::fs::remove_file(&other).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&util, &other).unwrap();
        assert!(hint().contains("incomplete"));
        std::fs::remove_file(&other).unwrap();
    }
    assert!(hint().contains("`src/util.spx` declares module `calculator.util`"));
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), text);
    std::fs::write(
        &manifest,
        text.replace("\"src/tests.spx\"]", "\"src/tests.spx\", \"src/util.spx\"]"),
    )
    .unwrap();
    check_correction(&root, &app);
}

#[test]
fn malformed_identity_spans_match_direct_and_transitive_project_checks() {
    // Preserve the calculator's tests and exports. The entry calls add in
    // core, which now imports sum from the third module in this chain.
    let (root, _) = import_project();
    let manifest = root.join("semaprax.toml");
    let core = root.join("src/core.spx");
    let leaf = "src/leaf.spx";
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        text.replace("\"src/tests.spx\"", "\"src/leaf.spx\", \"src/tests.spx\""),
    )
    .unwrap();
    let text = std::fs::read_to_string(&core).unwrap();
    let header = "module calculator.core;\n\
                  use function @id(\"calculator.sum\") from calculator.leaf as sum;";
    let importing = text.replace("module calculator.core;", header).replacen(
        "left + right",
        "sum(left, right)",
        1,
    );
    std::fs::write(&core, importing).unwrap();
    let run = |input: &str, json: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.current_dir(root.path()).args(["check", input]);
        if json {
            command.arg("--json");
        }
        command.output().unwrap()
    };
    let import = "workspace module use @id expects a string literal";
    for (tail, token, column, code, message) in [
        (
            "use function @idx\n    (\"other.f\") from other as f;\n",
            "idx",
            15,
            "SPX-G170",
            "workspace module use requires the `@id` attribute",
        ),
        (
            "use function @id(71) from other as f;\n",
            "71",
            18,
            "SPX-G170",
            import,
        ),
        ("use function @id(\n", "", 1, "SPX-G170", import),
        ("@id(\n", "", 1, "SPX-P103", "@id expects a string literal"),
    ] {
        let source = format!("module calculator.leaf;\n// café 🙂\n{tail}");
        std::fs::write(root.join(leaf), &source).unwrap();
        let line = if token.is_empty() { 4 } else { 3 };
        let start = source.rfind(token).unwrap();
        for input in [leaf, "semaprax.toml"] {
            let human = run(input, false);
            assert_eq!(human.status.code(), Some(1), "{human:?}");
            assert!(human.stdout.is_empty());
            assert_eq!(
                String::from_utf8(human.stderr)
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap(),
                format!("error[{code}]: {message} at {leaf}:{line}:{column}")
            );
            let json = run(input, true);
            assert_eq!(json.status.code(), Some(1), "{json:?}");
            assert!(json.stderr.is_empty());
            let row: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
            assert_eq!(row["code"], code);
            assert_eq!(row["message"], message);
            assert_eq!(row["path"], leaf);
            assert_eq!(
                row["location"],
                serde_json::json!({
                    "start": start, "end": start + token.len(), "line": line, "column": column
                })
            );
        }
    }
    let valid = r#"module calculator.leaf;

@id("calculator.sum")
fn sum(left: i64, right: i64) -> i64
{
    left + right
}
"#;
    std::fs::write(root.join(leaf), valid).unwrap();
    let repaired = check_import(&root);
    assert!(repaired.status.success(), "{repaired:?}");
}
