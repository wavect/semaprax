use super::*;
use serde_json::Value;

fn plan(root: &Path) -> Value {
    let out = cli(root, &["lint.spx", "--lint", "--rename-plan", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn preview(root: &Path, digest: &str) -> Output {
    cli(root, &["lint.spx", "--lint", "--rename-preview", digest])
}

#[test]
fn rename_plan_is_deterministic_source_bound_and_inert() {
    let root = fixture();
    let source = "// café 🐝\r\nmodule lint;\r\n@id(\"app.main\") fn main() -> i64 {\r\n    let _hint = 8;\r\n    _hint + _hint\r\n}\r\n";
    fs::write(root.join("lint.spx"), source).unwrap();
    let first = plan(&root);
    assert_eq!(first, plan(&root));
    assert_eq!(first["schema"], "semaprax.lint-rename.v1");
    assert_eq!(first["status"], "ready", "{first}");
    let edits = first["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 3);
    for edit in edits {
        let start = edit["start"].as_u64().unwrap() as usize;
        let end = edit["end"].as_u64().unwrap() as usize;
        assert_eq!(&source[start..end], "_");
        assert_eq!(edit["replacement"], "");
    }
    let out = preview(&root, first["source"].as_str().unwrap());
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        source.replace("_hint", "hint")
    );
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    let changed = format!("// comment-only drift\r\n{source}");
    fs::write(root.join("lint.spx"), &changed).unwrap();
    let stale = preview(&root, first["source"].as_str().unwrap());
    assert_eq!(stale.status.code(), Some(1));
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("stale_source"));
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), changed);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rename_keeps_ambiguous_names_comments_and_other_bindings_manual() {
    let root = fixture();
    for source in [
        "module lint; fn main() -> i64 { let _hint = 8; let hint = 3; _hint + hint }\n",
        "// _hint remains in the comment\nmodule lint; fn main() -> i64 { let _hint = 8; _hint + 1 }\n",
        "module lint; fn main() -> i64 { let _hint = 8; let _other = 3; _hint + _other }\n",
    ] {
        fs::write(root.join("lint.spx"), source).unwrap();
        let result = plan(&root);
        assert_eq!(result["status"], "manual", "{result}");
        assert_eq!(result["edits"], serde_json::json!([]));
        let out = preview(&root, result["source"].as_str().unwrap());
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rename_rejects_bad_options_invalid_source_and_oversized_input() {
    let root = fixture();
    fs::write(root.join("lint.spx"), VALID).unwrap();
    for flags in [
        vec!["lint.spx", "--lint", "--rename-preview", "sha256:abc"],
        vec!["lint.spx", "--lint", "--rename-plan"],
        vec![
            "lint.spx",
            "--lint",
            "--rename-plan",
            "--fatal-warnings",
            "--json",
        ],
        vec!["lint.spx", "--lint", "--rename-preview", "digest", "--json"],
    ] {
        let out = cli(&root, &flags);
        assert_eq!(out.status.code(), Some(2), "{flags:?} {out:?}");
        assert!(out.stdout.is_empty());
    }
    for source in [
        INVALID.to_owned(),
        "module lint; fn main() -> i64 { missing }".to_owned(),
    ] {
        fs::write(root.join("lint.spx"), &source).unwrap();
        let out = cli(&root, &["lint.spx", "--lint", "--rename-plan", "--json"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("semaprax.lint-rename.v1"));
        assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    }
    fs::write(root.join("lint.spx"), " ".repeat((1 << 20) + 1)).unwrap();
    let out = cli(&root, &["lint.spx", "--lint", "--rename-plan", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_rename_never_crosses_siblings_or_edits_keyword_and_large_sets() {
    let root = fixture();
    for body in [
        "if true { let _n = 2; _n } else { let _n = 3; _n }".to_owned(),
        "let _if = 2; _if".to_owned(),
        "let _n = 8; let n = 9; _n + n".to_owned(),
        "let mut _n = 1; _n".to_owned(),
        format!("let _n = 2; {}", vec!["_n"; 64].join(" + ")),
    ] {
        let text = format!("module lint;\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n");
        fs::write(root.join("lint.spx"), &text).unwrap();
        let data = plan(&root);
        assert_eq!(data["status"], "manual", "{body}");
        assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), text);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_rename_preserves_shifted_discard_and_implicit_identity_warning() {
    let root = fixture();
    let source = "module lint;\n@id(\"m\") fn main() -> i64 { f() }\nfn f() -> i64 { let _hint = 8; 42; _hint + _hint }\n";
    fs::write(root.join("lint.spx"), source).unwrap();
    let repair = plan(&root);
    assert_eq!(repair["status"], "ready", "{repair}");
    assert_eq!(repair["candidate"]["remaining"], 1);
    let output = preview(&root, repair["source"].as_str().unwrap());
    assert!(output.status.success(), "{output:?}");
    let candidate = String::from_utf8(output.stdout).unwrap();
    assert_eq!(candidate, source.replace("_hint", "hint"));
    for text in [source, candidate.as_str()] {
        fs::write(root.join("projected.spx"), text).unwrap();
        let run = cli(&root, &["projected.spx", "--lint", "--review", "--json"]);
        let doc: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(doc["compiler_warnings"], 1, "{doc}");
        assert_eq!(doc["findings"][0]["code"], "SPX-LINT001");
        assert_eq!(doc["findings"][0]["start"], text.find("42;").unwrap());
    }
    assert_eq!(fs::read_to_string(root.join("lint.spx")).unwrap(), source);
    fs::remove_dir_all(root).unwrap();
}
