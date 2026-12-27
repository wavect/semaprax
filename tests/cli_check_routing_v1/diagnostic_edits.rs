//! Checked edits on `check <file> --json` rows and `fix <file> --apply`.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[path = "../support/shadowed_calls.rs"]
mod shadowed_calls;

fn digest(source: &str) -> String {
    let hex: String = Sha256::digest(source.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256:{hex}")
}

fn rows(root: &Path, source: &str) -> Vec<Value> {
    fs::write(root.join("app.spx"), source).unwrap();
    let output = cli(root, &["app.spx", "--json"]);
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn fix(root: &Path, tail: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["fix", "app.spx", "--apply"])
        .args(tail)
        .current_dir(root)
        .output()
        .unwrap()
}

/// Rebuild the candidate from the wire form alone, as a consumer would.
fn rebuild(source: &str, fix: &Value) -> String {
    assert_eq!(fix["source_sha256"], digest(source));
    let mut text = source.to_owned();
    for edit in fix["edits"].as_array().unwrap().iter().rev() {
        let at = |key: &str| usize::try_from(edit[key].as_u64().unwrap()).unwrap();
        text.replace_range(
            at("start")..at("end"),
            edit["replacement"].as_str().unwrap(),
        );
    }
    assert_eq!(fix["candidate_sha256"], digest(&text));
    text
}

const HEAD: &str = "module demo.app;\n\n";
const ADD: &str =
    "@id(\"demo.add\")\nfn add(count: i64, step: i64) -> i64 {\n    count + step\n}\n\n";

fn main_with(body: &str) -> String {
    format!("{HEAD}{ADD}@id(\"demo.main\")\nfn main() -> i64 {{\n{body}}}\n")
}

#[test]
fn diagnostic_edits_are_exact_and_fix_applies_them() {
    let root = fixture();
    let exit = |word: &str| {
        main_with(&format!(
            "    let mut i = 0;\n    while i < 9 {{\n        i = i + 1;\n        if i > 3 {{ {word} }}\n    }}\n    i\n"
        ))
    };
    let cases = [
        (
            "SPX-T202",
            main_with("    add(1, 2)\n").replace("count + step", "conut + step"),
            main_with("    add(1, 2)\n"),
        ),
        (
            "SPX-T203",
            main_with("    ad(1, 2)\n"),
            main_with("    add(1, 2)\n"),
        ),
        (
            "SPX-U101",
            main_with("    let sum = 0;\n    sum = add(1, 2);\n    sum\n"),
            main_with("    let mut sum = 0;\n    sum = add(1, 2);\n    sum\n"),
        ),
        ("SPX-P106", exit("break"), exit("break;")),
        ("SPX-P106", exit("continue"), exit("continue;")),
    ];
    for (code, before, after) in cases {
        let found = rows(&root, &before);
        assert_eq!(found[0]["code"], code, "{before}");
        assert_eq!(found[0]["fix"]["review"], Value::Null, "{found:?}");
        assert_eq!(rebuild(&before, &found[0]["fix"]), after);

        let output = fix(&root, &[&digest(&before)]);
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["schema"], "semaprax.fix-apply.v1");
        assert_eq!(report["status"], "applied");
        assert_eq!(report["applied"], json!([code]));
        assert_eq!(report["remaining"]["errors"], 0);
        assert_eq!(report["candidate_sha256"], digest(&after));
        assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), after);
    }
}

fn clock(permit: &str, tick: &str, main: &str) -> String {
    format!(
        "{HEAD}{permit}@id(\"demo.clock\")\nfn clock() -> i64\n    uses {{ clock.read }}\n{{\n    1\n}}\n\n\
         @id(\"demo.tick\")\nfn tick() -> i64{tick}{{\n    clock()\n}}\n\n\
         @id(\"demo.main\")\nfn main() -> i64{main}{{\n    tick()\n}}\n"
    )
}

#[test]
fn diagnostic_edits_follow_effects_and_hold_back_permits() {
    const PERMIT: &str = "permit { clock.read }\n\n";
    const USES: &str = "\n    uses { clock.read }\n";
    let root = fixture();
    // The parser writes the `uses` lines that the permit covers (#3036).
    let found = rows(&root, &clock(PERMIT, " ", " "));
    assert!(
        found.iter().all(|row| row["severity"] != "error"),
        "{found:?}"
    );

    // A `uses` written by hand is not widened by the parser, so the edit is the
    // way to declare the effect. The caller of the repaired function needs it
    // too, and one edit reaches both, without a review.
    let both = "permit { clock.read, demo.other }\n\n";
    let narrow = "\n    uses { demo.other }\n";
    let wide = "\n    uses { demo.other, clock.read }\n";
    let before = clock(both, narrow, narrow);
    let after = clock(both, wide, wide);
    let found = rows(&root, &before);
    assert_eq!(found[0]["code"], "SPX-E102");
    assert_eq!(found[0]["fix"]["review"], Value::Null);
    assert_eq!(rebuild(&before, &found[0]["fix"]), after);
    assert!(fix(&root, &[&digest(&before)]).status.success());
    assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), after);

    // An existing set is extended in place.
    let other = "permit { clock.read, demo.other }\n\n";
    let before = clock(other, "\n    uses { demo.other }\n", USES);
    let found = rows(&root, &before);
    let fixed = found
        .iter()
        .find(|row| row["message"].as_str().unwrap().contains("to `tick`"))
        .unwrap();
    assert!(rebuild(&before, &fixed["fix"]).contains("uses { demo.other, clock.read }"));

    // Widening the module's authority is offered, marked, and never default.
    let before = clock("", USES, USES);
    let after = clock(PERMIT, USES, USES);
    let found = rows(&root, &before);
    assert_eq!(found[0]["code"], "SPX-E101");
    assert_eq!(found[0]["fix"]["review"], "permit");
    let hash = digest(&before);
    for tail in [&[hash.as_str()][..], &[&hash, "--accept", "identity"][..]] {
        let output = fix(&root, tail);
        assert!(output.status.success());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["status"], "unchanged");
        assert_eq!(report["needs_review"][0]["review"], "permit");
        assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), before);
    }
    assert!(fix(&root, &[&hash, "--accept", "permit"]).status.success());
    assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), after);

    // A missing `uses` whose module lacks the permit inherits the marking.
    let before = clock("", " ", " ");
    let found = rows(&root, &before);
    // The first row is `clock`, which declares the effect itself.
    assert_eq!(found[1]["code"], "SPX-E102");
    assert_eq!(found[1]["fix"]["review"], "permit");
    // The edit adds the permit and the line in `tick`. Its caller needs no
    // line: under the permit the parser writes it (#3036). The edit that
    // reaches a caller is the one of the `uses` written by hand, above.
    let tick_only = clock(PERMIT, USES, " ");
    assert_eq!(rebuild(&before, &found[1]["fix"]), tick_only);
    assert!(rows(&root, &tick_only)
        .iter()
        .all(|row| row["severity"] != "error"));
    // `fix` applies the first edit, the permit, and nothing remains to add.
    fs::write(root.join("app.spx"), &before).unwrap();
    let output = fix(&root, &[&digest(&before), "--accept", "permit"]);
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["applied"], json!(["SPX-E101"]));
    assert_eq!(report["remaining"]["errors"], 0);
    assert_eq!(
        fs::read_to_string(root.join("app.spx")).unwrap(),
        clock(PERMIT, " ", " ")
    );
}

#[test]
fn diagnostic_edits_name_identities_only_on_request() {
    let root = fixture();
    let after = main_with("    add(1, 2)\n");
    let before = after.replace("@id(\"demo.add\")\n", "");
    let after = after.replace("demo.add", "demo.app.add");
    let found = rows(&root, &before);
    assert_eq!(found[0]["code"], "SPX-S103");
    assert_eq!(found[0]["fix"]["review"], "identity");
    assert_eq!(rebuild(&before, &found[0]["fix"]), after);
    let hash = digest(&before);
    assert!(fix(&root, &[&hash]).status.success());
    assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), before);
    assert!(fix(&root, &[&hash, "--accept", "identity"])
        .status
        .success());
    assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), after);
}

#[test]
fn diagnostic_edits_are_withheld_when_not_certain() {
    let root = fixture();
    let keys = |row: &Value| row.as_object().unwrap().len();
    for before in [
        // Two equally near names.
        main_with("    let total = 1;\n    let totas = 2;\n    totax\n"),
        // Names that differ only in a digit.
        main_with("    let row1 = 1;\n    row2\n"),
        // The near name has the wrong type, so the edit adds an error.
        main_with("    let flag = true;\n    flga + 1\n"),
        // Assignment to a parameter now verifies without any diagnostic edit.
        main_with("    add(1, 2)\n").replace("    count + step", "    count = 1;\n    count + step"),
        // The exit fix exposes an unrelated type error.
        main_with("    let mut i = 0;\n    while i < 9 {\n        i = i + 1;\n        if i > 3 { break }\n    }\n    true\n"),
    ] {
        for row in rows(&root, &before) {
            assert!(row.get("fix").is_none(), "{before}\n{row}");
            if row["status"] == "verified" {
                assert!(before.contains("count = 1;"));
                assert_eq!(keys(&row), 3);
            } else {
                assert_eq!(keys(&row), 6);
            }
        }
        let output = fix(&root, &[&digest(&before)]);
        assert!(output.status.success());
        assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), before);
    }
}

#[test]
fn diagnostic_edits_refuse_shadowed_calls() {
    let root = fixture();
    for source in shadowed_calls::sources() {
        let found = rows(&root, &source);
        assert!(
            found.iter().any(|r| r["code"] == "SPX-T203"
                && r["help"]
                    .as_str()
                    .is_some_and(|s| s.contains("a local binding hides `clip`"))),
            "{found:?}"
        );
        assert!(found.iter().all(|r| r.get("fix").is_none()), "{found:?}");
        let output = fix(&root, &[&digest(&source)]);
        assert!(output.status.success(), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["status"], "unchanged");
        assert_eq!(report["applied"], json!([]));
        assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), source);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn diagnostic_edits_refuse_stale_bytes_and_open_grammar() {
    let root = fixture();
    let before = main_with("    ad(1, 2)\n");
    fs::write(root.join("app.spx"), format!("{before}// later\n")).unwrap();
    let hash = digest(&before);
    let stale = fix(&root, &[&hash]);
    assert_eq!(stale.status.code(), Some(1));
    assert!(stale.stdout.is_empty());
    assert!(String::from_utf8(stale.stderr)
        .unwrap()
        .contains("stale_source"));
    for tail in [
        &[][..],
        &["sha256:0"][..],
        &[&hash, "--accept"][..],
        &[&hash, "--accept", "all"][..],
    ] {
        assert_eq!(fix(&root, tail).status.code(), Some(2), "{tail:?}");
    }
    assert!(fs::read_to_string(root.join("app.spx"))
        .unwrap()
        .ends_with("// later\n"));
}

#[test]
fn mismatched_closer_locates_the_real_opener_and_checks_the_exact_edit() {
    let root = fixture();
    let before = main_with("    add(1, add( // é 🦀 ) } ]\n        2, 3])\n");
    let start = before.rfind(']').unwrap();
    let line = before[..before.find(" // é").unwrap()].lines().count();
    let found = rows(&root, &before);
    assert_eq!(found.len(), 1);
    let row = &found[0];
    assert_eq!(row["code"], "SPX-P106");
    assert_eq!(row["message"], "expected `)` after call arguments");
    assert_eq!(row["location"]["start"], start);
    assert_eq!(row["location"]["end"], start + 1);
    assert_eq!(
        row["related"],
        json!([{
            "path":"app.spx", "line":line, "column":15, "label":"`(` opens here"
        }])
    );
    let expected = before.replace("3])", "3))");
    assert_eq!(row["fix"]["review"], Value::Null);
    assert_eq!(
        row["fix"]["edits"],
        json!([{
            "start":start, "end":start+1, "replacement":")"
        }])
    );
    assert_eq!(rebuild(&before, &row["fix"]), expected);
    let human = cli(&root, &["app.spx"]);
    assert_eq!(human.status.code(), Some(1));
    let err = String::from_utf8(human.stderr).unwrap();
    assert!(
        err.contains(&format!("related: {line}:15 `(` opens here")),
        "{err}"
    );
    let file = root.join("app.spx");
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    let stale = format!("{before}// changed\n");
    fs::write(&file, &stale).unwrap();
    let hash = digest(&before);
    assert_eq!(fix(&root, &[&hash]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(&file).unwrap(), stale);
    fs::write(&file, &before).unwrap();
    assert!(fix(&root, &[&hash]).status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    assert!(cli(&root, &["app.spx"]).status.success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn mismatched_closer_keeps_strings_opaque_and_refuses_ambiguous_edits() {
    let root = fixture();
    let before = main_with("    string_len(\"é(]}\" ]\n");
    let found = rows(&root, &before);
    let row = &found[0];
    assert_eq!(row["location"]["start"], before.rfind(']').unwrap());
    assert!(row.get("related").is_none());
    assert!(row["help"].as_str().unwrap().contains(":15 with `)`"));
    assert_eq!(
        rebuild(&before, &row["fix"]),
        before.replace("\" ]", "\" )")
    );
    for body in [
        "    add(1, 2\n",
        "    add(1, (2]]\n",
        "    add(1, 2])\n",
        "    add(true, 2]\n",
        "    ad(1, 2]\n",
        "    add(1, 2) ]\n",
    ] {
        let source = main_with(body);
        let found = rows(&root, &source);
        assert!(found.iter().any(|r| r["severity"] == "error"), "{source}");
        assert!(
            found.iter().all(|r| r.get("fix").is_none()),
            "{source}: {found:?}"
        );
        assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), source);
    }
    for source in [
        main_with("    0\n").replace(r#""demo.main")"#, r#""demo.main"]"#),
        r#"module demo; permit { process.stdout.write ] @id("demo.main") fn main() -> i64 { 0 }"#
            .to_owned(),
    ] {
        let found = rows(&root, &source);
        assert_eq!(found[0]["code"], "SPX-P106");
        assert!(found[0].get("fix").is_none());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn diagnostic_edits_call_before_negation_preserves_the_original_location() {
    let root = fixture();
    let before = concat!(
        "module demo;\r\n// 東京\r\n",
        "@id(\"demo.id\") fn id(b: bool) -> bool { b }\r\n",
        "@id(\"demo.flip\") fn flip(b: bool) -> bool {\r\n",
        "    id(b) // ) !b\r\n    !b\r\n}\r\n",
        "@id(\"app.main\") fn main() -> i64 { if flip(false) { 1 } else { 0 } }\r\n",
    );
    let at = before.find(" // )").unwrap();
    let bang = before.rfind('!').unwrap();
    let found = rows(&root, before);
    assert_eq!(found.len(), 1);
    let row = &found[0];
    assert_eq!(row["code"], "SPX-P106");
    assert_eq!(row["location"]["start"], bang);
    assert_eq!(row["location"]["end"], bang + 1);
    assert_eq!(row["related"][0]["line"], 5);
    assert_eq!(row["related"][0]["column"], 9);
    assert_eq!(
        row["fix"]["edits"],
        json!([{"start":at, "end":at, "replacement":";"}])
    );
    let expected = before.replace("id(b) //", "id(b); //");
    assert_eq!(rebuild(before, &row["fix"]), expected);
    let file = root.join("app.spx");
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert!(fix(&root, &[&digest(before)]).status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);

    for body in ["id!(b)", "id(b) !b", "b\n    !b", "id(b)\n    !1"] {
        let source = before.replace("id(b) // ) !b\r\n    !b", body);
        let found = rows(&root, &source);
        assert_eq!(found[0]["code"], "SPX-P106", "{source}: {found:?}");
        assert!(found.iter().all(|r| r.get("fix").is_none()), "{found:?}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn diagnostic_edits_literal_comma_rechecks_only_the_original_bytes() {
    let root = fixture();
    let file = root.join("app.spx");
    let before = main_with("    add(12 // 東京 ) 99,\n        345)\n").replace('\n', "\r\n");
    let start = before.find("345").unwrap();
    let insert = before.find("12 ").unwrap() + 2;
    let found = rows(&root, &before);
    assert_eq!(found.len(), 1);
    let row = &found[0];
    assert_eq!(row["code"], "SPX-P106");
    assert_eq!(row["message"], "expected `)` after call arguments");
    assert_eq!(row["location"]["start"], start);
    assert_eq!(row["location"]["end"], start + 3);
    assert_eq!(row["fix"]["review"], Value::Null);
    assert_eq!(
        row["fix"]["edits"],
        json!([{"start":insert,"end":insert,"replacement":","}])
    );
    let expected = before.replace("12 //", "12, //");
    assert_eq!(rebuild(&before, &row["fix"]), expected);
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert_eq!(cli(&root, &["app.spx"]).status.code(), Some(1));

    let stale = format!("{before}// drift\r\n");
    fs::write(&file, &stale).unwrap();
    let hash = digest(&before);
    assert_eq!(fix(&root, &[&hash]).status.code(), Some(1));
    assert_eq!(fs::read_to_string(&file).unwrap(), stale);
    fs::write(&file, &before).unwrap();
    let applied = fix(&root, &[&hash]);
    assert!(applied.status.success(), "{applied:?}");
    let report: Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(report["applied"], json!(["SPX-P106"]));
    assert_eq!(report["candidate_sha256"], digest(&expected));
    assert_eq!(fs::read_to_string(&file).unwrap(), expected);
    assert!(cli(&root, &["app.spx"]).status.success());

    // Exercise both the two-argument form and two complete interior
    // arguments following a nested call.
    for (from, to) in [
        ("add(1 2)", "add(1, 2)"),
        ("four(add(0, 0), 1 2, 3)", "four(add(0, 0), 1, 2, 3)"),
    ] {
        let source = main_with(&format!("    {from}\n")).replace(
            ADD,
            &format!(
                "{ADD}@id(\"demo.four\") fn four(a:i64,b:i64,c:i64,d:i64)->i64 {{ a+b+c+d }}\n"
            ),
        );
        let found = rows(&root, &source);
        assert_eq!(rebuild(&source, &found[0]["fix"]), source.replace(from, to));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn diagnostic_edits_literal_comma_refuses_fragments_shadowing_and_second_fixes() {
    let root = fixture();
    let definitions = format!("{ADD}@id(\"demo.one\") fn one(x:i64)->i64 {{x}}\n");
    for body in [
        "ad(1 2)",
        "one(1 2)",
        "add(1 + 2 3)",
        "add(-1 2)",
        "add(1 2 + 3)",
        "add(1 2 3)",
        "add(1 2) + add(3 4)",
        "add(1 2]",
        "add(1 \"2\")",
        "add(1 2) + ad(3, 4)",
        "let add = add; add(1 2)",
        "one(1).add(1 2)",
        "add(1 2i32)",
        "add(1 2.0)",
        "add((1) 2)",
        "add(1 (2))",
    ] {
        let source = main_with(&format!("    {body}\n")).replace(ADD, &definitions);
        let found = rows(&root, &source);
        assert!(
            found.iter().any(|r| r["severity"] == "error"),
            "{body}: {found:?}"
        );
        assert!(
            found.iter().all(|r| r.get("fix").is_none()),
            "{body}: {found:?}"
        );
    }
    let record = r#"module demo;
@id("pair") record Pair { @id("a") a: i64, @id("b") b: i64, }
@id("main") fn main() -> i64 { let p = Pair(1 2); p.a }
"#;
    let found = rows(&root, record);
    assert_eq!(found[0]["code"], "SPX-P106");
    assert!(found[0].get("fix").is_none());
    let refused = fix(&root, &[&digest(record)]);
    assert!(refused.status.success());
    assert_eq!(fs::read_to_string(root.join("app.spx")).unwrap(), record);
    fs::remove_dir_all(root).unwrap();
}
