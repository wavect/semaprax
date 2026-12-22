use super::{invoke_args, Digest, Sha256, Value};

const FIRST: &str = "probe app\nfn clip(n:i64)->i64{n}\nreturn clip(clipp(22))";
const LAST: &str = "other x\nfn scale(n:i64)->i64{n}\nfn read()->i64{scle(30)}\nreturn read()";
const GOOD: &str = "good ready\nreturn 12";

fn run(source: &str, flag: &str, ok: bool) -> Value {
    let output = invoke_args(&["sketch-review", "4096", flag], source.as_bytes());
    assert_eq!(
        output.status.code(),
        Some(if ok { 0 } else { 1 }),
        "{output:?}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    let doc: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        doc[1],
        format!(
            "{:x}",
            semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
        )
    );
    doc
}

#[test]
fn compact_preserves_advice_codes_ranges_and_structural_failures() {
    let source = [
        FIRST,
        GOOD,
        "m x\nreturn 1 +",
        "invalid",
        "m x\nreturn cannot_resolve_this(1)",
    ]
    .join("\n---\n");
    let full = invoke_args(&["sketch-review", "4096"], source.as_bytes());
    let json: Value = serde_json::from_slice(&full.stdout).unwrap();
    let compact = run(&source, "--compact", false);
    assert_eq!(compact[0], "sr1");
    assert_eq!(compact[2], 5);
    let errors = json["projection"]["failures"].as_array().unwrap();
    assert_eq!(errors.len(), 4);
    let rows = compact[3].as_array().unwrap();
    assert_eq!(rows.len(), errors.len());
    for (row, err) in rows.iter().zip(errors) {
        if let Some(reason) = err.get("reason") {
            assert_eq!(row, &serde_json::json!([err["member"], reason]));
        } else {
            let advice = err["help"].as_str().or(err["message"].as_str()).unwrap();
            assert_eq!(
                row,
                &serde_json::json!([
                    err["member"],
                    err["range"][0],
                    err["range"][1],
                    err["code"],
                    advice
                ])
            );
        }
    }
    assert!(rows[1][1].is_null() && rows[1][2].is_null());
    assert!(serde_json::to_vec(&compact).unwrap().len() < full.stdout.len());
}

#[test]
fn all_edits_are_in_original_coordinates_and_preserve_unaffected_members() {
    let source = [FIRST, GOOD, LAST].join("\n---\n");
    let plan = run(&source, "--edits", false);
    assert_eq!(plan[0], "se1");
    assert_eq!(plan[2], 3);
    let a = source.find("clipp").unwrap();
    let b = source.find("scle").unwrap();
    assert_eq!(
        plan[3],
        serde_json::json!([[1, a, a + 5, "clip"], [3, b, b + 4, "scale"]])
    );
    let mut fixed = source.clone();
    for row in plan[3].as_array().unwrap().iter().rev() {
        fixed.replace_range(
            row[1].as_u64().unwrap() as usize..row[2].as_u64().unwrap() as usize,
            row[3].as_str().unwrap(),
        );
    }
    assert_eq!(
        fixed,
        source.replace("clipp", "clip").replace("scle", "scale")
    );
    assert_eq!(
        invoke_args(&["sketch-check"], fixed.as_bytes()).stdout,
        b"ok 3\n"
    );
    for flag in ["--compact", "--edits"] {
        let accepted = run(&fixed, flag, true);
        assert_eq!(accepted[3], serde_json::json!([]));
        assert_ne!(plan[1], accepted[1]);
        let drift = run(&(source.clone() + "\n"), flag, false);
        assert_ne!(plan[1], drift[1]);
    }
}

#[test]
fn suppress_the_whole_plan_when_any_repair_is_uncertain_or_fails_recheck() {
    for last in [
        "wrong",
        "p x\nreturn missing(1)",
        "p x\nreturn print(1)",
        "p x\nfn cap(n:i64)->i64{n}\nfn cat(n:i64)->i64{n}\nreturn car(1)",
        "p x\nfn clip(n:i64)->i64{n}\nreturn clop(1,2)",
        "p x\nfn clip(n:i64)->i64{n}\nreturn clop(1)+clop(2)",
        "p x\nreturn mian()",
    ] {
        let source = [FIRST, last].join("\n---\n");
        let output = invoke_args(&["sketch-review", "4096", "--edits"], source.as_bytes());
        assert_eq!(output.status.code(), Some(1), "{last}");
        assert!(output.stdout.is_empty(), "{last}");
        assert_eq!(
            output.stderr,
            b"editor-buffer sketch-review cannot verify a complete repair\n"
        );
    }
}

#[test]
fn both_new_modes_enforce_exact_reply_budgets_and_exclusive_flags() {
    for flag in ["--compact", "--edits"] {
        let size = serde_json::to_vec(&run(FIRST, flag, false)).unwrap().len() + 1;
        let output = invoke_args(
            &["sketch-review", &size.to_string(), flag],
            FIRST.as_bytes(),
        );
        assert_eq!(output.stdout.len(), size);
        assert_eq!(output.stdout.last(), Some(&b'\n'));
        let tiny = invoke_args(
            &["sketch-review", &(size - 1).to_string(), flag],
            FIRST.as_bytes(),
        );
        assert!(tiny.stdout.is_empty());
        assert_eq!(tiny.status.code(), Some(1));
        let bad = invoke_args(
            &["sketch-review", "4096", flag, "--brief"],
            FIRST.as_bytes(),
        );
        assert!(bad.stdout.is_empty());
        assert_eq!(bad.status.code(), Some(2));
    }
}
