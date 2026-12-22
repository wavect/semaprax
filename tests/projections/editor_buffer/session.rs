use super::{invoke_args, Digest, Sha256};

const BAD: &str =
    "probe app\nfn clip(n:i64)->i64{n}\nreturn clip(clipp(22))\n---\nother x\nreturn 12";

fn frame(src: &str) -> String {
    format!("{}\n{src}", src.len())
}

fn start(src: &str) -> String {
    let report = invoke_args(&["sketch-review", "4096", "--edits"], src.as_bytes());
    assert!(!report.stdout.is_empty(), "{report:?}");
    String::from_utf8(report.stdout).unwrap()
}

fn run(stream: &str, budget: usize, code: i32) -> String {
    let output = invoke_args(&["sketch-session", &budget.to_string()], stream.as_bytes());
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn explicit_accept_is_bound_to_source_and_generation() {
    let digest = format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(BAD.as_bytes()))
    );
    let accept = format!("accept 0 {digest}\n");
    let clean = BAD.replace("clipp", "clip");
    let input = format!(
        "{}accept 0 {}\nread 0\n{accept}{accept}accept 1 {digest}\nread 1\n",
        frame(BAD),
        "0".repeat(64)
    );
    let expected = format!(
        "{}stale\n{}ok 1 2\nstale\nnone\n{}",
        start(BAD),
        frame(BAD),
        frame(&clean)
    );
    assert_eq!(run(&input, 4096, 0), expected);
}

#[test]
fn edited_generation_rechecks_every_member_and_consumes_stale_bodies() {
    let src = BAD.replace("clipp", "clip");
    let end = src.len();
    let start_byte = end - 2;
    let input=format!("{}edit 0 {start_byte} {end} 1\n+read 0\nedit 0 {start_byte} {end} 2\n43edit 0 0 0 7\nread 1\nread 1\nedit 1 {end} 0 0\nread 1\n",frame(&src));
    let next = frame(&src.replace("12", "43"));
    assert_eq!(
        run(&input, 4096, 0),
        format!(
            "{}invalid 2\n{}ok 1 2\nstale\n{next}range\n{next}",
            start(&src),
            frame(&src)
        )
    );
}

#[test]
fn session_rejects_bad_frames_and_excess_commands() {
    for input in ["", "65537\n", "4\nabc", "5\nééé", "2\n42", "1\r\nx"] {
        assert_eq!(run(input, 4096, 1), "");
    }
    let base = frame(BAD);
    let initial = start(BAD);
    for tail in [
        "read 0",
        "read 0\nbogus\n",
        "edit 0 0 0 2\nx",
        "edit 0 0 0 1\né",
    ] {
        let prefix = if tail.starts_with("read 0\n") {
            base.clone()
        } else {
            String::new()
        };
        assert_eq!(
            run(&format!("{base}{tail}"), 4096, 1),
            format!("{initial}{prefix}")
        );
    }
    assert_eq!(
        run(&format!("{base}{}", "read 1\n".repeat(65)), 4096, 1),
        format!("{initial}{}", "stale\n".repeat(64))
    );
    assert_eq!(run("", 0, 2), "");
}

#[test]
fn budget_is_per_reply_and_failed_read_does_not_change_revision() {
    let src = BAD
        .replace("clipp", "clip")
        .replace("return 12", &format!("return {}12", " ".repeat(120)));
    let initial = start(&src);
    let input = format!(
        "{}read 0\nedit 0 {} {} 1\n3read 1\n",
        frame(&src),
        src.len() - 1,
        src.len()
    );
    assert_eq!(run(&input, initial.len() - 1, 1), "");
    assert_eq!(
        run(&input, initial.len(), 0),
        format!("{initial}limit\nok 1 2\nlimit\n")
    );
}
