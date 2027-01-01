//! Explicit physical private files for joined Project interpreter tests.
#[cfg(unix)]
use super::*;
#[cfg(unix)]
use std::time::{Duration, Instant};

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    #[cfg(not(unix))]
    {
        let _ = args;
        eprintln!("private filesystem tests require Unix");
        return Err(2);
    }
    #[cfg(unix)]
    run_unix(args)
}

#[cfg(unix)]
fn run_unix(args: &[String]) -> Result<(), u8> {
    let mut project = None;
    let mut parent = None;
    let mut access = None;
    let mut timeout = None;
    let mut selected = None;
    let mut json = false;
    let mut at = 0;
    while at < args.len() {
        let arg = &args[at];
        if arg == "--json" && !json {
            json = true;
            at += 1;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--private-files" | "--private-access" | "--private-timeout-ms" | "--case"
        ) {
            let value = args
                .get(at + 1)
                .filter(|s| !s.starts_with('-'))
                .ok_or_else(|| {
                    eprintln!("{arg} requires a value");
                    2
                })?;
            let slot = match arg.as_str() {
                "--private-files" => &mut parent,
                "--private-access" => &mut access,
                "--private-timeout-ms" => &mut timeout,
                _ => &mut selected,
            };
            if slot.replace(value.clone()).is_some() {
                eprintln!("duplicate {arg}");
                return Err(2);
            }
            at += 2;
            continue;
        }
        if arg.starts_with('-') || project.replace(arg.clone()).is_some() {
            eprintln!("unsupported private test option");
            return Err(2);
        }
        at += 1;
    }
    let parent = PathBuf::from(parent.ok_or_else(|| {
        eprintln!("--private-files requires an absolute private parent");
        2
    })?);
    let (read, write) = match access.as_deref() {
        Some("read") => (true, false),
        Some("write") => (false, true),
        Some("read-write") => (true, true),
        _ => {
            eprintln!("--private-access requires read, write, or read-write");
            return Err(2);
        }
    };
    let millis: u64 = timeout
        .as_deref()
        .and_then(|s| {
            s.parse()
                .ok()
                .filter(|n: &u64| (1..=300_000).contains(n) && n.to_string() == s)
        })
        .ok_or_else(|| {
            eprintln!("--private-timeout-ms requires 1..300000");
            2
        })?;
    let path = cli::project::resolve_positional(PathBuf::from(project.ok_or_else(|| {
        eprintln!("private tests require a project");
        2
    })?));
    if !cli::project::is_project_manifest(&path) || !parent.is_absolute() {
        eprintln!("private tests require a project and absolute parent");
        return Err(2);
    }
    let linked =
        semaprax::project::ProjectProgram::load(&path).map_err(|errors| report(&errors, json))?;
    if parent.starts_with(linked.root()) {
        eprintln!("private parent must be outside the project");
        return Err(2);
    }
    let tests = linked.tests().map_err(|errors| report(&errors, json))?;
    let chosen: Vec<_> = tests
        .into_iter()
        .filter(|t| selected.as_ref().is_none_or(|id| id == t.stable_id()))
        .collect();
    if chosen.is_empty() || selected.is_some() && chosen.len() != 1 {
        eprintln!("private test case not found or ambiguous");
        return Err(2);
    }
    // Reject every selected effect outside the two explicitly supplied file capabilities.
    for test in &chosen {
        let function = linked
            .joined()
            .functions
            .iter()
            .find(|f| f.stable_id == test.stable_id())
            .ok_or(2)?;
        if function
            .effects
            .iter()
            .any(|e| !matches!(e.as_str(), "fs.read" | "fs.write"))
        {
            eprintln!("private tests admit only filesystem effects");
            return Err(2);
        }
    }
    let mut rows = Vec::new();
    for test in chosen {
        let mut files = semaprax::filesystem_provider::PrivateCaseFiles::create(
            &parent, read, write,
        )
        .map_err(|e| {
            eprintln!("cannot create private case root: {e:?}");
            2
        })?;
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(millis))
            .ok_or(2)?;
        files.set_deadline(deadline);
        let outcome = semaprax::declared_inputs::interpret_private(
            linked.whole(),
            &test,
            &mut files,
            semaprax::declared_inputs::CommandSteps::Exactly(semaprax::interpreter::RUN_MAX_STEPS),
        );
        let expired = Instant::now() >= deadline;
        files.cleanup().map_err(|e| {
            eprintln!("private case cleanup refused: {e:?}");
            2
        })?;
        let run = outcome.map_err(|errors| report(&errors, json))?;
        let passed = !expired && run.outcome == TestOutcome::Returned(0);
        rows.push(
            serde_json::json!({"stable_id": test.stable_id(), "passed": passed,
            "outcome": if expired { "deadline" } else { run.outcome.kind() }}),
        );
    }
    let passed = rows.iter().all(|row| row["passed"] == true);
    if json {
        println!(
            "{}",
            serde_json::json!({"schema":"semaprax.private-project-tests.v1","authority":"explicit","passed":passed,"tests":rows})
        );
    } else {
        for row in &rows {
            println!(
                "{}: {}",
                row["stable_id"].as_str().unwrap_or(""),
                if row["passed"] == true {
                    "passed"
                } else {
                    "failed"
                }
            );
        }
    }
    if passed {
        Ok(())
    } else {
        Err(1)
    }
}
