//! `semaprax run --step-profile N` (`docs/INTERPRETER-V1.md`).
use super::{cli, write_temp};

const SOURCE: &str = r#"module profile;
@id("app.leaf")
fn leaf(n: i64) -> i64 requires n >= 0 { n + 1 }
@id("app.loop")
fn work(count: i64) -> i64 {
    let mut index = 0;
    while index < count { index = leaf(index); }
    index
}
@id("app.main")
fn main() -> i64 { work(20) }
"#;

/// `(steps, calls, function)` rows after checking the total line.
fn rows(profile: &str) -> (usize, Vec<(usize, usize, String)>) {
    let mut lines = profile.lines();
    let total = lines
        .next()
        .and_then(|line| line.strip_prefix("step profile: "))
        .and_then(|line| line.split(' ').next())
        .unwrap_or_else(|| panic!("{profile}"))
        .parse()
        .unwrap();
    let rows = lines
        .filter(|line| !line.starts_with("omitted: "))
        .map(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            assert_eq!((words[1], words[3]), ("steps", "calls"), "{line}");
            (
                words[0].parse().unwrap(),
                words[2].parse().unwrap(),
                words[4].to_owned(),
            )
        })
        .collect();
    (total, rows)
}

#[test]
fn step_profile_sums_to_the_unchanged_fuel_and_sorts_by_cost() {
    let path = write_temp(SOURCE);
    let file = path.to_str().unwrap();
    let plain = cli(&["run", file, "--json"]);
    let profiled = cli(&["run", file, "--json", "--step-profile", "10"]);
    assert_eq!((profiled.0, &profiled.1), (plain.0, &plain.1));
    assert!(plain.2.is_empty());
    let envelope: serde_json::Value = serde_json::from_str(&plain.1).unwrap();
    let (total, all) = rows(&profiled.2);
    assert_eq!(
        serde_json::json!(total),
        envelope["payload"]["fuel"]["steps_used"]
    );
    assert_eq!(all.iter().map(|row| row.0).sum::<usize>(), total);
    assert!(all.windows(2).all(|pair| pair[0].0 >= pair[1].0));
    let calls: Vec<_> = all.iter().map(|row| (row.1, row.2.as_str())).collect();
    assert_eq!(calls, [(1, "app.loop"), (20, "app.leaf"), (1, "app.main")]);
    assert_eq!(
        cli(&["run", file, "--json", "--step-profile", "10"]),
        profiled
    );

    // Bounded output names what it leaves out.
    let bounded = cli(&["run", file, "--step-profile", "1"]);
    assert_eq!((bounded.0, bounded.1.as_str()), (0, "20\n"));
    assert_eq!(rows(&bounded.2), (total, all[..1].to_vec()));
    assert!(bounded.2.ends_with(&format!(
        "omitted: 2 functions, {} steps\n",
        total - all[0].0
    )));

    // An exhausted budget stops at the same step and still has a profile.
    let budget = (total - 5).to_string();
    let exhausted = cli(&["run", file, "--max-steps", &budget]);
    let profiled = cli(&["run", file, "--max-steps", &budget, "--step-profile", "9"]);
    assert_eq!(exhausted.0, 1);
    assert_eq!((profiled.0, &profiled.1), (1, &exhausted.1));
    let profile = profiled.2.strip_prefix(&exhausted.2).unwrap();
    assert_eq!(rows(profile).0, total - 5);

    let (code, stdout, _) = cli(&["run", file, "--step-profile", "1", "--native"]);
    assert_eq!((code, stdout.as_str()), (2, ""));
}

#[test]
fn step_profile_covers_projects_and_command_programs() {
    let (code, stdout, stderr) =
        cli(&["run", "examples/calculator-project", "--step-profile", "9"]);
    assert_eq!((code, stdout.as_str()), (0, "42\n"));
    let (_, functions) = rows(&stderr);
    assert_eq!(functions.len(), 5, "{stderr}");

    let command = write_temp(
        "module tool;\npermit { process.args.read, process.stdout.write };\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.args.read }\n{ if args_len() == 1usize { 7 } else { 3 } }\n",
    );
    let file = command.to_str().unwrap();
    let plain = cli(&["run", file, "--", "x"]);
    let profiled = cli(&["run", file, "--step-profile", "9", "--", "x"]);
    assert_eq!((plain.0, profiled.0), (7, 7), "{plain:?}");
    assert_eq!(rows(&profiled.2).1[0].2, "app.main");
}
