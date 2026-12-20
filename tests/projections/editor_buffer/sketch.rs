use super::invoke;

const CLIP: &str =
    "probe app\nfn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}\nreturn clip(27,21)";
const TARGET: &str = include_str!("../../../benchmarks/cross-language-v1/thera/cases/clip.spx");
const ANSWER: &str = "probe app\nreturn 42";

fn accepted(op: &str, input: &str) -> String {
    let output = invoke(op, input.as_bytes());
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

fn refused(op: &str, input: &str, member: usize) {
    let out = invoke(op, input.as_bytes());
    assert_eq!(out.status.code(), Some(1), "{op} {input}");
    assert!(out.stdout.is_empty());
    assert_eq!(
        out.stderr,
        format!("editor-buffer {op} refused member {member}\n").as_bytes()
    );
}

#[test]
fn single_and_batch_emit_the_checked_targets_in_input_order() {
    assert_eq!(accepted("sketch", CLIP), TARGET);
    assert_eq!(accepted("sketch", &format!("{CLIP}\n")), TARGET);
    let other = accepted("sketch", ANSWER);
    assert!(other.contains("@id(\"app.main\")"));
    let batch = format!("{CLIP}\n---\n{ANSWER}\n---\n{CLIP}\n");
    let expected = [TARGET, &other, TARGET]
        .map(|s| format!("{}\n{s}", s.len()))
        .concat();
    assert_eq!(accepted("sketch-batch", &batch), expected);
    assert_eq!(accepted("sketch-check", &batch), "ok 3\n");
    assert_eq!(accepted("sketch-check", CLIP), "ok 1\n");
    refused("sketch", &batch, 2);
}

#[test]
fn rejected_members_never_release_a_partial_batch() {
    for op in ["sketch-batch", "sketch-check"] {
        for i in 0..3 {
            let mut cases = [CLIP, ANSWER, CLIP];
            cases[i] = "probe app\nreturn missing()";
            refused(op, &cases.join("\n---\n"), i + 1);
        }
        refused(op, &format!("{CLIP}\n---\n"), 2);
        refused(op, &[ANSWER; 17].join("\n---\n"), 17);
    }
    assert_eq!(
        accepted("sketch-check", &[ANSWER; 16].join("\n---\n")),
        "ok 16\n"
    );
}

#[test]
fn sketch_preserves_the_creation_profile_and_entry_boundary() {
    for bad in [
        "",
        "probe app\nreturn ",
        "probe app\n42",
        "probe app\nreturn true",
        "probe app\nreturn 1;2",
        "probe app\nreturn 0} fn escape()->i64{1",
        "probe app\nfn main()->i64{0}\nreturn 1",
        "probe app\n@id(\"old.f\")\nfn f()->i64{1}\nreturn f()",
        "probe app\nfn f()->i64{1\nreturn 1}",
        "probe app\nreturn 1//2",
        "probe core.x\nreturn 1",
        "probe app\nreturn 1\n\n",
    ] {
        refused("sketch", bad, 1);
    }
    for op in ["sketch", "sketch-batch", "sketch-check"] {
        let out = super::invoke_args(&[op, "extra"], ANSWER.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let too_large = invoke(op, &[b'x'; 65537]);
        assert_eq!(too_large.status.code(), Some(1));
        assert!(too_large.stdout.is_empty());
    }
}
