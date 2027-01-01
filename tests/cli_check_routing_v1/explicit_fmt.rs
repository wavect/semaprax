use super::temp_dir::TempDir;
use std::fs;
use std::process::Command;

#[test]
fn explicit_fmt_restores_workboard_and_previews_without_writing() {
    const ORIGINAL: &str = include_str!("../../examples/webapp/workboard.spx");
    const FILE: &str = "workboard.spx";
    let root = TempDir::new("explicit-fmt");
    let path = root.join(FILE);
    fs::write(&path, ORIGINAL).unwrap();

    let fmt = |args: &[&str], code: i32| {
        let out = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(&root)
            .arg("fmt")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        out
    };
    let unchanged = |expected: &str| {
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    };
    fmt(&["--explicit", FILE, "--check"], 0);
    unchanged(ORIGINAL);
    fmt(&[FILE], 0);
    let short = fs::read_to_string(&path).unwrap();
    assert!(short.len() < ORIGINAL.len());
    fmt(&[FILE, "--check"], 0);
    fmt(&["--explicit", FILE, "--check"], 1);
    unchanged(&short);
    for (flag, schema) in [
        ("--json", "semaprax.fmt-check.v1"),
        ("--edits", "semaprax.fmt-edits.v1"),
    ] {
        let out = fmt(&["--explicit", FILE, "--check", flag], 1);
        assert!(out.stderr.is_empty());
        let preview: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(preview["schema"], schema);
        assert_eq!(preview["canonical"], false);
        let change = &preview["changes"][0];
        assert_eq!(change["path"], FILE);
        let edits: Vec<(usize, usize, String)> = if flag == "--edits" {
            serde_json::from_value(change["edits"].clone()).unwrap()
        } else {
            vec![(
                change["start"].as_u64().unwrap() as usize,
                change["end"].as_u64().unwrap() as usize,
                change["replacement"].as_str().unwrap().to_owned(),
            )]
        };
        let mut replay = short.clone();
        for (start, end, text) in edits.into_iter().rev() {
            replay.replace_range(start..end, &text);
        }
        assert_eq!(replay, ORIGINAL);
        unchanged(&short);
    }
    for option in ["--explicit", "--compact", "--json", "--edits"] {
        let bad = fmt(&["--explicit", FILE, option], 2);
        assert!(bad.stdout.is_empty() && !bad.stderr.is_empty());
        unchanged(&short);
    }
    for _ in 0..2 {
        fmt(&["--explicit", FILE], 0);
        unchanged(ORIGINAL);
    }
    fmt(&["--explicit", FILE, "--check"], 0);
    fmt(&[FILE, "--check"], 1);
    unchanged(ORIGINAL);

    let invalid = "not a module\n";
    fs::write(&path, invalid).unwrap();
    let bad = fmt(&["--explicit", FILE], 1);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("SPX-P104"));
    unchanged(invalid);
    root.close().unwrap();
}
