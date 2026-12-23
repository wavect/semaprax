//! `semaprax doc --contracts`: signatures, contracts and descriptions of the
//! declarations with a declared `@id`, without bodies, as deterministic
//! Markdown and JSON, for one file and for a Project.

use super::{checked, cli, write_named};
use semaprax::doc;

const REVIEW: &str = "module demo.review;\n\n// Seats of one booking.\n@id(\"demo.seats\")\nrecord Seats {\n    @id(\"demo.seats.limit\")\n    limit: i64,\n    @id(\"demo.seats.used\")\n    used: i64,\n}\n    requires used <= limit\n\n// Free seats left.\n@id(\"demo.free\")\nfn free(seats: Seats) -> i64\n    ensures result >= 0\n{\n    seats.limit - seats.used\n}\n\n@id(\"demo.half\")\nfn half(value: i64) -> i64\n    requires value >= 0\n{\n    let marker = value / 2;\n    marker\n}\n\nfn helper(value: i64) -> i64\n{\n    value + 4242\n}\n\n@id(\"demo.main\")\nfn main() -> i64\n{\n    helper(half(free(Seats { limit: 3, used: 1 })))\n}\n";

#[test]
fn contracts_view_of_a_file_prints_signatures_contracts_and_descriptions_only() {
    let path = write_named("review.spx", REVIEW);
    let (program, comments) = checked(&path);
    let document = doc::document(&program, &comments);
    let markdown = doc::contracts::markdown(&document);
    assert_eq!(doc::contracts::markdown(&document), markdown);
    assert!(markdown.starts_with("# Contracts of module `demo.review`\n\n"));
    assert!(markdown.contains("- Declarations: 4; functions and methods without a contract: 1\n"));
    assert!(markdown.contains(
        "\n## record `Seats`\n\nSeats of one booking.\n\n```spx\n@id(\"demo.seats\")\nrecord Seats {\n"
    ));
    assert!(markdown.contains("- Identity: `demo.seats`\n- Invariants: `used <= limit`\n"));
    assert!(markdown.contains(
        "\n## function `free`\n\nFree seats left.\n\n```spx\n@id(\"demo.free\")\nfn free(seats: Seats) -> i64\n    ensures result >= 0\n```\n\n- Identity: `demo.free`\n- Ensures: `result >= 0`\n"
    ));
    assert!(markdown.contains("- Identity: `demo.half`\n- Requires: `value >= 0`\n"));
    assert!(markdown.ends_with("- Identity: `demo.main`\n- Contracts: none\n"));
    // No body, no declaration without a declared identity, no member list.
    for absent in [
        "marker",
        "4242",
        "helper",
        "seats.limit - seats.used",
        "Fields",
    ] {
        assert!(!markdown.contains(absent), "{absent}");
    }

    let path = path.to_str().unwrap();
    let output = cli(&[path, "--contracts"]);
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), markdown);

    let output = cli(&[path, "--contracts", "--json"]);
    assert!(output.status.success());
    assert_eq!(output.stdout, cli(&["--json", "--contracts", path]).stdout);
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text, doc::contracts::file(&document, true));
    assert_eq!(text.lines().count(), 1);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["schema"], "semaprax.doc-contracts.v1");
    assert_eq!(value["module"], "demo.review");
    let declarations = value["declarations"].as_array().unwrap();
    let ids: Vec<_> = declarations.iter().map(|item| &item["id"]).collect();
    assert_eq!(ids, ["demo.seats", "demo.free", "demo.half", "demo.main"]);
    assert_eq!(declarations[0]["invariants"][0], "used <= limit");
    assert_eq!(declarations[0]["description"][0], "Seats of one booking.");
    assert_eq!(declarations[1]["ensures"][0], "result >= 0");
    assert_eq!(declarations[2]["requires"][0], "value >= 0");
    assert!(declarations[3]["requires"].as_array().unwrap().is_empty());
    assert!(!text.contains("marker") && !text.contains("4242"));

    for refused in [
        &[path, "--contracts", "--max-bytes", "64"][..],
        &[path, "--contracts", "--links"][..],
        &[path, "--contracts", "--contracts"][..],
    ] {
        let output = cli(refused);
        assert_eq!(output.status.code(), Some(2), "{refused:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn contracts_view_of_a_project_covers_every_module_without_bodies() {
    let manifest = "examples/calculator-project/semaprax.toml";
    let output = cli(&[manifest, "--contracts"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(cli(&[manifest, "--contracts"]).stdout, output.stdout);
    let markdown = String::from_utf8(output.stdout).unwrap();
    assert!(markdown.starts_with("# Contracts of Project `calculator`\n\n- Project revision: `"));
    for present in [
        "\n- Source: `src/app.spx`\n\n# Contracts of module `calculator.app`\n",
        "\n- Source: `src/core.spx`\n\n# Contracts of module `calculator.core`\n",
        "fn divide(left: i64, right: i64) -> i64\n    requires right != 0\n```\n\n- Identity: `calculator.divide`\n- Requires: `right != 0`\n",
        "- Identity: `calculator.add`\n- Contracts: none\n",
    ] {
        assert!(markdown.contains(present), "{present}");
    }
    assert!(!markdown.contains("left / right") && !markdown.contains("left + right"));

    let output = cli(&[manifest, "--contracts", "--json"]);
    assert!(output.status.success());
    assert_eq!(
        cli(&[manifest, "--contracts", "--json"]).stdout,
        output.stdout
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema"], "semaprax.project-doc-contracts.v1");
    assert_eq!(value["project"], "calculator");
    let modules = value["modules"].as_array().unwrap();
    let paths: Vec<_> = modules.iter().map(|module| &module["path"]).collect();
    assert_eq!(paths, ["src/app.spx", "src/core.spx", "src/tests.spx"]);
    let divide = modules[1]["document"]["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "calculator.divide")
        .unwrap();
    assert_eq!(divide["requires"][0], "right != 0");
    assert!(divide.get("facts").is_none() && divide.get("members").is_none());

    let selected = cli(&[
        manifest,
        "--contracts",
        "--module",
        "src/core.spx",
        "--json",
    ]);
    assert!(selected.status.success());
    let selected: serde_json::Value = serde_json::from_slice(&selected.stdout).unwrap();
    assert_eq!(selected["modules"].as_array().unwrap().len(), 1);
    assert_eq!(selected["modules"][0], modules[1]);
    let refused = cli(&[manifest, "--contracts", "--module", "../outside.spx"]);
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
}
