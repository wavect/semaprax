//! SPX-LINT019: effects in `uses` or `permit` that nothing performs.
use super::*;

/// `quiet` performs nothing, `pass` only calls it, and `print` performs one of
/// its two effects.
const SOURCE: &str = r#"module app.effects;

permit { clock.read, fs.read, process.stdout.write }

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

@id("app.main")
fn main() -> i64
    uses { clock.read, process.stdout.write }
{
    print(1)
}
"#;

const FIXED: &str = r#"module app.effects;

permit { process.stdout.write }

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

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    print(1)
}
"#;

fn effects(root: &Path, source: &str) -> Vec<(u64, String, String)> {
    lint_rows(root, source)
        .iter()
        .filter(|row| row["code"] == "SPX-LINT019")
        .map(|row| {
            (
                row["location"]["line"].as_u64().unwrap(),
                row["message"].as_str().unwrap().to_owned(),
                row["help"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn lint_effects_names_what_a_call_chain_never_performs() {
    let root = fixture();
    let row = |line: u64, message: &str, help: &str| (line, message.to_owned(), help.to_owned());
    assert_eq!(
        effects(&root, SOURCE),
        [
            row(
                3,
                "module `app.effects` permits `clock.read`, `fs.read`, but no function performs it",
                "write `permit { process.stdout.write }`"
            ),
            row(
                7,
                "`quiet` declares `clock.read`, but nothing it calls performs it",
                "remove `uses { clock.read }`"
            ),
            row(
                14,
                "`pass` declares `clock.read`, but nothing it calls performs it",
                "remove `uses { clock.read }`"
            ),
            row(
                21,
                "`print` declares `clock.read`, but nothing it calls performs it",
                "write `uses { process.stdout.write }`"
            ),
            row(
                29,
                "`main` declares `clock.read`, but nothing it calls performs it",
                "write `uses { process.stdout.write }`"
            ),
        ]
    );
    assert_eq!(effects(&root, FIXED), []);
    fs::remove_dir_all(root).unwrap();
}

/// The plan removes the whole chain at once: any single edit would be refused.
#[test]
fn lint_effects_fix_plan_removes_the_unused_effects() {
    let root = fixture();
    fs::write(root.join("lint.spx"), SOURCE).unwrap();
    let plan = cli(&root, &["lint.spx", "--lint", "--fix-plan", "--json"]);
    assert!(plan.status.success(), "{plan:?}");
    let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(plan["status"], "ready", "{plan}");
    assert_eq!(plan["edits"].as_array().unwrap().len(), 5, "{plan}");
    let digest = plan["source"].as_str().unwrap();
    let preview = cli(&root, &["lint.spx", "--lint", "--fix-preview", digest]);
    assert_eq!(String::from_utf8(preview.stdout).unwrap(), FIXED);

    let commented = SOURCE.replace("uses { clock.read }\n", "uses { // why\n clock.read }\n");
    fs::write(root.join("lint.spx"), commented).unwrap();
    let plan = cli(&root, &["lint.spx", "--lint", "--fix-plan", "--json"]);
    let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(plan["manual"][0]["reason"], "comment_in_effects", "{plan}");

    fs::write(root.join("lint.spx"), SOURCE).unwrap();
    let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["counts"]["SPX-LINT019"], 5, "{review}");
    fs::remove_dir_all(root).unwrap();
}

/// An import, the four permits of a command and a used effect are not surplus.
#[test]
fn lint_effects_is_silent_where_a_declaration_decides() {
    let root = fixture();
    let import = r#"module app.imported;
permit { host.dispose }
@id("app.token") resource Token { @id("app.token.drop") drop import "host.dispose"; }
@id("app.host") interface Host permits { host.dispose } {
    @id("host.dispose") import fn dispose(token: own Token) -> unit effects { host.dispose } failure infallible consumes token always;
}
@id("app.take") fn take(token: own Token) -> i64
    uses { host.dispose } { 1 }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let command = "module app.command;\npermit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    for source in [import, command] {
        assert_eq!(effects(&root, source), [], "{source}");
    }
    fs::remove_dir_all(root).unwrap();
}
