//! Read-only advice for repeated text prepends.
use super::*;
use serde_json::Value;

fn report(root: &Path, input: &str) -> Value {
    let args = [input, "--lint", "--prepends", "--json"];
    let output = cli(root, &args);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    same_result(&output, &cli(root, &args));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.prepend-advice.v1");
    assert!(report["revision"].as_str().is_some());
    assert_eq!(report["status"], "verified");
    report
}

fn marked(source: &str, span: &Value) -> String {
    let number = |name: &str| span[name].as_u64().unwrap() as usize;
    let start = number("start");
    let prefix = &source[..start];
    assert_eq!(number("line"), prefix.matches('\n').count() + 1, "{span}");
    assert_eq!(
        number("column"),
        prefix.rsplit('\n').next().unwrap().chars().count() + 1,
        "{span}"
    );
    source[start..number("end")].to_owned()
}

#[test]
fn prepend_advice_identifies_loop_and_recursive_operands() {
    let root = fixture();
    let source = r#"module p.prepends;
@id("p.loop") fn build(n: i64) -> string {
    let mut acc = "";
    let mut i = n;
    while i > 0 {
        acc = "x" + acc;
        acc = string_concat("y", acc);
        i = i - 1;
        0
    }
    acc
}
@id("p.rec") fn recur(n: i64, acc: string) -> string {
    if n == 0 { acc } else { recur(n - 1, "x" + acc) }
}
@id("p.append") fn append(n: i64) -> string {
    let mut acc = "";
    let mut i = n;
    while i > 0 {
        acc = acc + "x";
        i = i - 1;
        0
    }
    acc
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    fs::write(root.join("main.spx"), source).unwrap();
    let doc = report(&root, "main.spx");
    assert_eq!(doc["total"], 3, "{doc}");
    assert_eq!(doc["shown"], 3);
    assert_eq!(doc["sites"].as_array().unwrap().len(), 3);
    assert_eq!(doc["omitted"], 0);
    let sites = doc["sites"].as_array().unwrap();
    let expected = [
        ("p.loop", "loop", "\"x\" + acc"),
        ("p.loop", "loop", "string_concat(\"y\", acc)"),
        ("p.rec", "recursion", "\"x\" + acc"),
    ];
    for (site, (function, kind, expression)) in sites.iter().zip(expected) {
        assert_eq!(site["path"], "main.spx");
        assert_eq!(site["function"], function);
        assert_eq!(site["kind"], kind);
        assert_eq!(site["name"], "acc");
        assert!(!site["binding"].as_str().unwrap().is_empty());
        assert_eq!(marked(source, &site["location"]), expression);
        assert!(marked(source, &site["declared"]).contains("acc"));
    }
    assert_eq!(
        sites[0]["binding"],
        "declaration:6:p.loop:value:local:7:body.s0"
    );
    assert_eq!(sites[2]["binding"], "declaration:5:p.rec:value:param:1:1");
    assert_eq!(sites[0]["binding"], sites[1]["binding"]);
    assert_ne!(sites[0]["binding"], sites[2]["binding"]);
    let human = cli(&root, &["main.spx", "--lint", "--prepends"]);
    assert!(
        human.status.success() && human.stderr.is_empty(),
        "{human:?}"
    );
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(
        text.contains("advice[loop]") && text.contains("advice[recursion]"),
        "{text}"
    );
    assert_eq!(fs::read_to_string(root.join("main.spx")).unwrap(), source);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn prepend_advice_is_bounded_and_rejects_invalid_routes() {
    let root = fixture();
    let mut source = String::from("module p.many;\n");
    for i in 0..70 {
        source += &format!("@id(\"p.f{i}\") fn f{i}(n: i64, acc: string) -> string {{ if n == 0 {{ acc }} else {{ f{i}(n - 1, \"x\" + acc) }} }}\n");
    }
    source += "@id(\"app.main\") fn main() -> i64 { 0 }\n";
    fs::write(root.join("main.spx"), &source).unwrap();
    let doc = report(&root, "main.spx");
    assert_eq!(doc["total"], 70);
    assert_eq!(doc["shown"], 64);
    assert_eq!(doc["omitted"], 6);
    assert_eq!(doc["sites"].as_array().unwrap().len(), 64);
    let human = cli(&root, &["main.spx", "--lint", "--prepends"]);
    assert!(human.status.success());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("shown 64, omitted 6"), "{text}");
    for args in [
        &["main.spx", "--lint", "--prepends", "--fatal-warnings"][..],
        &["main.spx", "--lint", "--json", "--prepends"][..],
    ] {
        assert_eq!(cli(&root, args).status.code(), Some(2), "{args:?}");
    }
    fs::write(
        root.join("main.spx"),
        source.replace("fn main() -> i64 { 0 }", "fn main() -> i64 { true }"),
    )
    .unwrap();
    let bad = cli(&root, &["main.spx", "--lint", "--prepends", "--json"]);
    assert_eq!(bad.status.code(), Some(1));
    let text = String::from_utf8(bad.stdout).unwrap();
    assert!(
        text.contains("SPX-") && !text.contains("prepend-advice"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn prepend_advice_finds_real_json_column_project_site() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/json-column");
    let doc = report(&root, "semaprax.toml");
    let sites = doc["sites"].as_array().unwrap();
    let site = sites
        .iter()
        .find(|site| site["function"] == "column.core.f64_long_product" && site["name"] == "done")
        .unwrap_or_else(|| panic!("{doc}"));
    assert_eq!(site["kind"], "loop");
    assert_eq!(site["path"], "src/column.spx");
    let source = fs::read_to_string(root.join("src/column.spx")).unwrap();
    assert_eq!(marked(&source, &site["location"]), "string_concat(string_slice(string_from_i64(1000000000 + grown % 1000000000), 1, 10), done)");
    assert!(marked(&source, &site["declared"]).contains("done"));
}

#[test]
fn prepend_advice_excludes_reset_values_and_unrelated_joins() {
    let root = fixture();
    let source = r#"module p.resets;
@id("p.reset") fn reset(n: i64) -> string {
    let mut acc = "";
    let mut i = n;
    while i > 0 {
        acc = "fixed";
        acc = "x" + acc;
        i = i - 1;
        0
    }
    acc
}
@id("p.join") fn join(n: i64) -> string {
    let mut acc = "";
    let mut i = n;
    while i > 0 {
        let piece = "x" + "y";
        acc = piece + "fixed";
        i = i - 1;
        0
    }
    acc
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    fs::write(root.join("main.spx"), source).unwrap();
    let doc = report(&root, "main.spx");
    assert_eq!(doc["total"], 0, "{doc}");
    assert_eq!(doc["sites"].as_array().unwrap().len(), 0);
    // Shadowing fails ordinary admission, before cost advice.
    let shadow = source.replace("acc = \"fixed\";", "let acc = \"fixed\";");
    fs::write(root.join("main.spx"), shadow).unwrap();
    let invalid = cli(&root, &["main.spx", "--lint", "--prepends", "--json"]);
    assert_eq!(invalid.status.code(), Some(1));
    let diagnostic: Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(diagnostic["code"], "SPX-T209");
    assert!(diagnostic.get("sites").is_none());
    fs::remove_dir_all(root).unwrap();
}
