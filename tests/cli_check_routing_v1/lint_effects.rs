//! SPX-LINT019: a declared effect in `uses` or `permit` that nothing needs.
use super::*;

const EFFECTS: &str = r#"module p.n019;
permit { audit.write, process.environment.read, process.stdout.write }
@id("w") fn w(b: borrow Bytes) -> usize uses { process.stdout.write } { stdout_append(bytes_as_slice(b)) }
@id("n") fn n(b: borrow Bytes) -> usize uses { process.environment.read, process.stdout.write } { w(b) } //!
@id("s") fn s(v: i64) -> i64 uses { process.stdout.write } { v + 1 } //!
@id("e") fn e() -> usize uses { process.environment.read } { env_len() }
@id("c") fn c() -> usize uses { process.environment.read } { e() }
@id("a") fn a(v: i64) -> i64 uses { audit.write } { v + 1 }
@id("app.main") fn main() -> i64 uses { process.stdout.write } { 0 } //!
"#;

#[test]
fn lint_reports_only_effects_that_nothing_needs() {
    marked_findings(
        EFFECTS,
        "SPX-LINT019",
        &["process.environment.read", "process.stdout.write"],
        &["unneeded effect process.stdout.write"],
    );
}

/// `quiet` needs nothing, `pass` and `main` only hand its effect on, and
/// `print` needs one of its two effects.
const CHAIN: &str = r#"module app.effects;

permit { clock.read, fs.read, process.args.read, process.stdout.write }

@id("app.quiet")
fn quiet(n: i64) -> i64
    uses { clock.read }
{
    n
}

@id("app.pass")
fn pass(n: i64) -> i64
    uses { clock.read }
{
    quiet(n)
}

@id("app.print")
fn print(n: i64) -> i64
    uses { clock.read, process.stdout.write }
{
    println("x");
    pass(n)
}

@id("app.count")
fn count() -> usize
    uses { process.args.read }
{
    args_len()
}

@id("app.main")
fn main() -> i64
    uses { clock.read, process.stdout.write }
{
    print(1)
}
"#;

const SHORT: &str = r#"module app.effects;

permit { process.args.read, process.stdout.write }

@id("app.quiet")
fn quiet(n: i64) -> i64
{
    n
}

@id("app.pass")
fn pass(n: i64) -> i64
{
    quiet(n)
}

@id("app.print")
fn print(n: i64) -> i64
    uses { process.stdout.write }
{
    println("x");
    pass(n)
}

@id("app.count")
fn count() -> usize
    uses { process.args.read }
{
    args_len()
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    print(1)
}
"#;

/// The line and the message of each finding.
fn unneeded(rows: &[serde_json::Value]) -> Vec<(u64, &str)> {
    let found = rows.iter().filter(|row| row["code"] == "SPX-LINT019");
    found
        .map(|row| {
            let line = row["location"]["line"].as_u64().unwrap();
            (line, row["message"].as_str().unwrap())
        })
        .collect()
}

fn plan(root: &Path, source: &str) -> serde_json::Value {
    fs::write(root.join("lint.spx"), source).unwrap();
    let plan = cli(root, &["lint.spx", "--lint", "--fix-plan", "--json"]);
    assert!(plan.status.success(), "{plan:?}");
    serde_json::from_slice(&plan.stdout).unwrap()
}

#[test]
fn lint_effects_follow_a_call_chain_to_the_permits() {
    let root = fixture();
    let rows = lint_rows(&root, CHAIN);
    assert_eq!(
        unneeded(&rows),
        [
            (3, "module `app.effects` permits `clock.read` and `fs.read`, but no function needs them"),
            (6, "`quiet` declares `clock.read`, but nothing in it needs it"),
            (13, "`pass` declares `clock.read`, but nothing in it needs it"),
            (20, "`print` declares `clock.read`, but nothing in it needs it"),
            (35, "`main` declares `clock.read`, but nothing in it needs it"),
        ]
    );
    assert_eq!(unneeded(&lint_rows(&root, SHORT)), []);
    // Every row of the review names a function, so it leaves out the permits.
    fs::write(root.join("lint.spx"), CHAIN).unwrap();
    let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
    assert!(review.status.success(), "{review:?}");
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["counts"]["SPX-LINT019"], 4, "{review}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_effects_fix_plan_shortens_a_whole_chain() {
    let root = fixture();
    let ready = plan(&root, CHAIN);
    assert_eq!(ready["status"], "ready", "{ready}");
    assert_eq!(ready["edits"].as_array().unwrap().len(), 5, "{ready}");
    let digest = ready["source"].as_str().unwrap();
    let preview = cli(&root, &["lint.spx", "--lint", "--fix-preview", digest]);
    assert_eq!(String::from_utf8(preview.stdout).unwrap(), SHORT);

    // A comment keeps its list, and the callers then need the effect.
    let commented = CHAIN.replacen("uses { clock.read }", "uses { // why\n clock.read }", 1);
    let manual = plan(&root, &commented);
    assert_eq!(manual["status"], "manual", "{manual}");
    let reasons = manual["manual"].as_array().unwrap().iter();
    let reasons: Vec<_> = reasons.map(|row| row["reason"].as_str().unwrap()).collect();
    assert!(reasons.contains(&"comment_in_effects"), "{manual}");
    assert!(reasons.contains(&"candidate_verification"), "{manual}");

    // `run` refuses a file with this permit and accepts it without.
    let refused = CHAIN.replacen("permit { ", "permit { audit.write, ", 1);
    let refused = plan(&root, &refused);
    assert_eq!(refused["edits"].as_array().unwrap().len(), 4, "{refused}");
    assert_eq!(refused["manual"][0]["reason"], "changes_run_result");

    // Without this permit `run` prints the value of `main` instead of returning
    // it as the exit status, so the author decides.
    let tick = "module app.tick;\n\npermit { clock.read }\n\n@id(\"app.main\")\nfn main() -> i64\n    uses { clock.read }\n{\n    42\n}\n";
    let status = plan(&root, tick);
    assert_eq!(status["edits"].as_array().unwrap().len(), 1, "{status}");
    assert_eq!(status["manual"][0]["reason"], "changes_run_result");
    fs::remove_dir_all(root).unwrap();
}

/// Below a manifest, the Project alone knows which permits it fixes.
#[test]
fn lint_effects_leave_the_permits_of_a_project_file_to_the_project() {
    let root = fixture();
    let source =
        "module app.idle;\npermit { clock.read }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    assert_eq!(unneeded(&lint_rows(&root, source)).len(), 1);
    fs::write(root.join("semaprax.toml"), "").unwrap();
    assert_eq!(unneeded(&lint_rows(&root, source)), []);
    fs::remove_dir_all(root).unwrap();
}
