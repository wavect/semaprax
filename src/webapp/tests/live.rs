use super::*;

const SOURCE: &str = "module desk;

record Member {
    email: string,
    active: bool,
    admin: bool,
    team: i64,
}

record Task {
    team: i64,
    title: string,
    points: i64,
}

record TaskLive {
    events: i64,
}

fn member_account(email: string, active: bool) -> bool
{
    active
}

fn member_can_write(my_admin: bool) -> bool
{
    my_admin
}

fn task_can_read(team: i64, my_team: i64) -> bool
{
    team == my_team
}

fn task_can_write(my_active: bool) -> bool
{
    my_active
}

fn task_live() -> TaskLive
{
    TaskLive { events: 4 }
}
";

#[test]
fn live_feeds_are_declared_and_absent_elsewhere() {
    let path = write_temp("live-shape", SOURCE);
    let projection = generate(&path).unwrap();
    assert_eq!(schema(&projection).matches(",\n    live: 4").count(), 1);
    assert!(!schema(&projection).contains("name: \"TaskLive\""));
    assert!(projection.api.contains("live(4)"));
    let contract: serde_json::Value = serde_json::from_str(&api_json(&path).unwrap()).unwrap();
    assert_eq!(contract["live"]["enabled_by"], "--live-updates");
    assert_eq!(
        contract["live"]["entities"],
        serde_json::json!({ "task": 4 })
    );

    let desk = write_temp("live-none", DESK);
    let plain = generate(&desk).unwrap();
    assert!(!schema(&plain).contains("live:"));
    assert!(!plain.api.contains("live"));
    assert!(!api_json(&desk).unwrap().contains("\"live\""));
}

#[test]
fn live_bounds_fail_closed() {
    for (name, body) in [
        ("no-account", "record ItemLive { events: i64, } fn item_live() -> ItemLive { ItemLive { events: 1 } }"),
        ("zero", "record ItemLive { events: i64, } fn item_live() -> ItemLive { ItemLive { events: 0 } }"),
        ("large", "record ItemLive { events: i64, } fn item_live() -> ItemLive { ItemLive { events: 1025 } }"),
        ("field", "record ItemLive { rows: i64, } fn item_live() -> ItemLive { ItemLive { rows: 1 } }"),
        ("parameter", "record ItemLive { events: i64, } fn item_live(count: i64) -> ItemLive { ItemLive { events: 1 } }"),
    ] {
        let source = format!("module m; record Item {{ count: i64, }} {body}");
        let errors = generate(&write_temp(&format!("live-{name}"), &source)).unwrap_err();
        assert!(
            errors.iter().any(|error| error.code == "SPX-WA102"),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn live_updates_follow_authority_and_resume_without_gaps() {
    run_script("live-http", "live.mjs", &[]);
}

/// Opt-in. `SEMAPRAX_PLAYWRIGHT` names an installed Playwright package and
/// `SEMAPRAX_CHROMIUM` optionally names the browser to launch.
#[test]
#[ignore = "requires a local Playwright installation"]
fn live_updates_reach_a_second_browser() {
    let playwright = std::env::var_os("SEMAPRAX_PLAYWRIGHT")
        .expect("set SEMAPRAX_PLAYWRIGHT to a Playwright package");
    let mut args = vec![playwright];
    args.extend(std::env::var_os("SEMAPRAX_CHROMIUM"));
    run_script("live-browser", "live_browser.mjs", &args);
}

fn run_script(name: &str, script: &str, args: &[std::ffi::OsString]) {
    let path = write_temp(name, SOURCE);
    let projection = generate(&path).unwrap();
    let out = path.with_file_name(format!("{name}-out"));
    let _ = std::fs::remove_dir_all(&out);
    write(&out, &projection).unwrap();
    let run = std::process::Command::new("node")
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/webapp/tests")
                .join(script),
        )
        .arg(&out)
        .args(args)
        .output()
        .expect("Node is required for the generated live update gate");
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    std::fs::remove_dir_all(out).unwrap();
}
