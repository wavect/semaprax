//! Explicit Project contract goal catalog and review. The only path argument
//! is the Project manifest. Goal input cannot direct any filesystem reads.
use semaprax::{project, requirement_traceability::goals};
use std::io::{Read, Write};
use std::path::Path;

pub(super) fn run(manifest: &Path, args: &[String]) -> Result<(), u8> {
    let (catalog, strict) = match args {
        [flag, json] if flag == "--goal-catalog" && json == "--json" => (true, false),
        [flag, json] if flag == "--goals" && json == "--json" => (false, false),
        [flag, mode, json] if flag == "--goals" && mode == "--strict" && json == "--json" => {
            (false, true)
        }
        _ => {
            eprintln!("expected semaprax project-assurance-manifest <semaprax.toml> (--goal-catalog | --goals [--strict]) --json");
            return Err(2);
        }
    };
    let mut input = Vec::new();
    if !catalog {
        std::io::stdin()
            .lock()
            .take(goals::INPUT_LIMIT as u64 + 1)
            .read_to_end(&mut input)
            .map_err(|_| {
                eprintln!("cannot read project goals");
                2u8
            })?;
    }
    // Buffer the whole result until held inputs have been reauthenticated.
    let (bytes, passed) = project::with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        let revision = snapshot.retain_revision();
        if catalog {
            Ok((goals::catalog(&revision)?, true))
        } else {
            let report = goals::evaluate(&revision, &input)?;
            Ok((report.to_json().to_owned(), report.strict_passed()))
        }
    })
    .map_err(|errors| super::report(&errors, false))?;
    std::io::stdout()
        .lock()
        .write_all(bytes.as_bytes())
        .map_err(|_| 1u8)?;
    if strict && !passed {
        Err(1)
    } else {
        Ok(())
    }
}
