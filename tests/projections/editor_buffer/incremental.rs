use super::invoke_args;

const A: &str = "a app\nreturn 10";
const B: &str = "b app\nreturn 20";

fn frame(raw: &str) -> String {
    format!("{}\n{raw}", raw.len())
}

fn run(source: &str, commands: &str, warm: bool, exit: i32) -> String {
    let mut args = vec!["sketch-session", "4096"];
    if warm {
        args.push("--incremental")
    }
    let output = invoke_args(&args, format!("{}{commands}", frame(source)).as_bytes());
    assert_eq!(output.status.code(), Some(exit), "{output:?}");
    let out = String::from_utf8(output.stdout).unwrap();
    let (opening, rest) = out.split_once('\n').unwrap();
    let original = invoke_args(&["sketch-review", "4096", "--edits"], source.as_bytes());
    assert_eq!(format!("{opening}\n").as_bytes(), original.stdout);
    rest.to_string()
}

#[test]
fn patch_is_joint_in_original_coordinates_and_preserves_wire_parity() {
    let source = format!("{A}\n---\n{B}\n---\n{A}");
    let last = source.len();
    let accepted = format!("a app\nreturn 135\n---\n{B}\n---\na app\nreturn 1");
    let requests = format!(
        "stats 0\npatch 0 2\n13 15 3\n135{} {last} 0\nstats 1\nread 1\n",
        last - 1
    );
    let cold = invoke_args(&["sketch-check"], accepted.as_bytes());
    assert_eq!(cold.stdout, b"ok 3\n");
    for warm in [false, true] {
        let after = if warm {
            "checked 2 reused 1"
        } else {
            "checked 3 reused 0"
        };
        assert_eq!(
            run(&source, &requests, warm, 0),
            format!("checked 3 reused 0\nok 1 3\n{after}\n{}", frame(&accepted))
        );
    }
}

#[test]
fn reuse_is_by_exact_member_bytes_across_reordering_and_eviction() {
    let source = format!("{A}\n---\n{B}");
    let mut commands = String::new();
    let mut previous = source.clone();
    let mut replies = String::new();
    for (generation, (next, checked, reused)) in [
        (format!("{B}\n---\n{A}\n---\n{B}"), 0, 3),
        (format!("{B} \n---\n{B}"), 1, 1),
        (format!("{A}\n---\n{B}"), 1, 1),
        (format!("{A}\n---\n{B}"), 0, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let one = invoke_args(&["sketch-check"], next.as_bytes());
        assert!(one.status.success());
        let count = checked + reused;
        assert_eq!(one.stdout, format!("ok {count}\n").as_bytes());
        let g = generation + 1;
        commands.push_str(&format!(
            "edit {generation} 0 {} {}stats {g}\nread {g}\n",
            previous.len(),
            frame(&next)
        ));
        replies.push_str(&format!(
            "ok {g} {count}\nchecked {checked} reused {reused}\n{}",
            frame(&next)
        ));
        previous = next;
    }
    assert_eq!(run(&source, &commands, true, 0), replies);
}

#[test]
fn invalid_last_member_stale_batches_and_overlaps_leave_cache_unchanged() {
    let source = format!("{A}\n---\n{B}");
    let end = source.len();
    let commands=format!("patch 0 2\n13 15 2\n11{} {end} 1\n+patch 1 2\n0 1 7\nread 0\n3 4 0\npatch 0 2\n13 15 1\n114 15 1\n2patch 0 2\n13 13 1\n113 13 0\nstats 0\nread 0\nedit 0 13 15 2\n11stats 1\n",end-2);
    let bad = source.replace("10", "11").replace("20", "+");
    assert_eq!(
        invoke_args(&["sketch-check"], bad.as_bytes()).status.code(),
        Some(1)
    );
    for warm in [false, true] {
        let after = if warm {
            "checked 1 reused 1"
        } else {
            "checked 2 reused 0"
        };
        let expected = format!(
            "invalid 2\nstale\nrange\nrange\nchecked 2 reused 0\n{}ok 1 2\n{after}\n",
            frame(&source)
        );
        assert_eq!(run(&source, &commands, warm, 0), expected);
    }
}

#[test]
fn limit_and_framing_errors_never_promote_partial_patches() {
    let many = [A; 17].join("\n---\n");
    let commands = format!("edit 0 0 {} {}read 0\n", A.len(), frame(&many));
    assert_eq!(
        run(A, &commands, true, 0),
        format!("invalid 17\n{}", frame(A))
    );
    for command in [
        "patch 0 0\n",
        "patch 0 65\n",
        "patch 0 1\n0 0 65537\n",
        "patch 0 2\n13 15 1\n4",
        "patch 0 1\n1 2 3\nab",
    ] {
        assert_eq!(run(A, command, true, 1), "");
    }
    let flag = invoke_args(&["sketch-session", "4096", "--unknown"], b"");
    assert_eq!(flag.status.code(), Some(2));
}

#[test]
fn rejected_opening_member_cannot_be_a_cached_success() {
    let typo = "x m\nfn clip(n:i64)->i64{n}\nreturn clipp(2)";
    let src = format!("{A}\n---\n{typo}");
    let digest = format!(
        "{:x}",
        semaprax::digest_hex::LowerHex(<sha2::Sha256 as sha2::Digest>::digest(src.as_bytes()))
    );
    let commands = format!("edit 0 0 0 0\naccept 0 {digest}\nstats 1\nread 1\n");
    assert_eq!(
        run(&src, &commands, true, 0),
        format!(
            "invalid 2\nok 1 2\nchecked 1 reused 1\n{}",
            frame(&src.replace("clipp", "clip"))
        )
    );
}
