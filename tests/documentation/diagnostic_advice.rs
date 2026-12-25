//! `explain` and `help diagnostic` answer for every installed code, from the
//! committed source index, and the curated fixes compile.

use std::path::Path;

use semaprax::installed_diagnostics::{installed_diagnostic_advice, installed_diagnostic_catalog};

use super::agent_cli::{semaprax, stdout};
use super::diagnostic_extractor::render;
use super::temp_dir::TempDir;

const INDEX: &str = "docs/DIAGNOSTIC-SOURCE-INDEX.json";

#[test]
fn diagnostic_source_index_matches_the_compiler_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pinned = std::fs::read_to_string(root.join(INDEX)).unwrap();
    assert!(
        pinned == render(root),
        "{INDEX} is stale: run `cargo test --locked -p semaprax --test documentation -- \
         --ignored regenerate_diagnostic_source_index`"
    );
}

#[test]
#[ignore = "regenerates the pinned diagnostic source index"]
fn regenerate_diagnostic_source_index() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::write(root.join(INDEX), render(root)).unwrap();
}

#[test]
fn every_diagnostic_code_has_an_offline_answer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join(INDEX)).unwrap()).unwrap();
    let indexed = index["codes"].as_object().unwrap();
    let catalog: serde_json::Value =
        serde_json::from_str(installed_diagnostic_catalog().unwrap().to_json()).unwrap();
    let codes = catalog["payload"]["diagnostics"].as_array().unwrap();
    assert_eq!(codes.len(), indexed.len());
    for row in codes {
        let code = row["code"].as_str().unwrap();
        assert!(indexed.contains_key(code), "{code}");
        let advice = installed_diagnostic_advice(code).unwrap();
        assert!(advice.len() <= 2_048, "{code} is not short:\n{advice}");
    }
    assert!(installed_diagnostic_advice("SPX-Z999").is_none());

    let directory = TempDir::new("diagnostic-advice");
    for (code, expected) in [
        ("SPX-E101", "fix: `permit { clock.read }`"),
        ("SPX-E102", "fix: `uses { clock.read }`"),
        ("SPX-J121", "fix: Bundled std.* = \"^0.1.0\""),
        ("SPX-G540", "No curated advice for this code.\narea: src/"),
        ("SPX-G540", "message: installed diagnostic "),
    ] {
        let help = stdout(directory.path(), &["help", "diagnostic", code]);
        assert!(help.starts_with(&format!("{code}\n")), "{help}");
        assert!(help.contains(expected), "{help}");
        let explained = stdout(directory.path(), &["explain", code]);
        assert!(explained.contains(expected), "{explained}");
    }
    let unknown = semaprax(directory.path(), &["help", "diagnostic", "SPX-Z999"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(unknown.stdout.is_empty());
}

fn check(directory: &Path, target: &str) -> String {
    let output = semaprax(directory, &["check", target]);
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn curated_effect_and_dependency_fixes_compile() {
    let directory = TempDir::new("diagnostic-fixes");
    let file = directory.path().join("clock.spx");
    let program = |permit: &str, uses: &str| {
        format!(
            "module app.clock;\n{permit}\n@id(\"app.tick\")\nfn tick(value: i64) -> i64\n    \
             uses {{ clock.read }}\n{{\n    value + 1\n}}\n\n@id(\"app.main\")\n\
             fn main() -> i64\n{uses}{{\n    tick(41)\n}}\n"
        )
    };
    let permit = "\npermit { clock.read }\n";
    let uses = "    uses { clock.read }\n";
    for (source, expected) in [
        (program("", uses), "SPX-E101"),
        (program("", ""), "SPX-E102"),
        // The parser writes the `uses` line that a `permit` covers.
        (program(permit, ""), "verified clock.spx"),
        (program(permit, uses), "verified clock.spx"),
    ] {
        std::fs::write(&file, source).unwrap();
        let report = check(directory.path(), "clock.spx");
        assert!(report.contains(expected), "{report}");
    }

    stdout(directory.path(), &["new", "app"]);
    let manifest = directory.path().join("app/semaprax.toml");
    let original = std::fs::read_to_string(&manifest).unwrap();
    // `add` refuses such a range, so the row is edited by hand.
    stdout(directory.path(), &["add", "app", "std.text", "^0.1.0"]);
    let declared = std::fs::read_to_string(&manifest).unwrap();
    let broken = declared.replace("^0.1.0", "^9.9.9");
    assert_ne!(broken, declared);
    std::fs::write(&manifest, broken).unwrap();
    let report = check(directory.path(), "app");
    assert!(report.contains("SPX-J121"), "{report}");
    let fixed = std::fs::read_to_string(&manifest)
        .unwrap()
        .replace("^9.9.9", "^0.1.0");
    assert_ne!(fixed, original);
    std::fs::write(&manifest, fixed).unwrap();
    let report = check(directory.path(), "app");
    assert!(report.contains("verified project app"), "{report}");
}
