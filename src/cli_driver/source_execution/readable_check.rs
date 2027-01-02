//! `check --readable <project> [--json]`: the ordinary check of a Project whose
//! saved files are in the readable layout. It writes nothing. The output is that
//! of a canonical copy, with every position in the saved text.
//! `docs/CANONICAL-COMMENTS-V1.md` owns the contract.
use super::{
    cli, lint, lost_report, project, publish_diagnostics, publish_line, report, Diagnostic,
};

const FLAG: &str = "--readable";

pub(crate) fn selected(args: &[String]) -> bool {
    args.iter().skip(1).any(|argument| argument == FLAG)
}

/// What the check of the canonical texts found.
struct Checked {
    name: String,
    revision: String,
    warnings: Vec<Diagnostic>,
    joined: bool,
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let usage = || {
        eprintln!("check --readable requires <dir>|semaprax.toml [--json]");
        2u8
    };
    let (flags, rest): (Vec<String>, Vec<String>) = args[1..]
        .iter()
        .cloned()
        .partition(|argument| argument == FLAG);
    if flags.len() != 1 {
        return Err(usage());
    }
    let options = cli::project::parse_check_options(&rest)?;
    let json = options.json;
    let cli::project::CheckInput::Project(manifest) = options.input else {
        return Err(usage());
    };
    let (loaded, refuted) = lint::with_refutations(|| {
        project::with_readable_project(
            &manifest,
            cli::fmt::readable_layout,
            |snapshot| {
                snapshot.check()?;
                Ok(Checked {
                    name: snapshot.manifest().name().to_owned(),
                    revision: snapshot.project_revision().to_owned(),
                    warnings: cli::project_lock::check_contracts(snapshot)?,
                    joined: false,
                })
            },
            |linked| {
                let mut warnings = linked.warnings().to_vec();
                warnings.extend(lint::joined_refutations(linked));
                Ok(Checked {
                    name: linked.name().to_owned(),
                    revision: linked.revision().to_owned(),
                    warnings,
                    joined: true,
                })
            },
        )
    });
    let (mut checked, places) = loaded.map_err(|errors| {
        let errors = cli::manifest_hint::hint_missing_manifest(errors, &manifest);
        report(&errors, json)
    })?;
    // A joined program has the refutations of its own check.
    if !checked.joined {
        let refuted = refuted.map_err(|errors| report(&places.locate(errors), json))?;
        checked.warnings.extend(refuted);
    }
    publish_diagnostics(&places.locate(checked.warnings), json).map_err(lost_report)?;
    let (name, revision) = (checked.name, checked.revision);
    let verified = if json {
        format!(
            "{{\"status\":\"verified\",\"name\":{},\"revision\":{}}}",
            semaprax::diagnostic::quote_json(&name),
            semaprax::diagnostic::quote_json(&revision)
        )
    } else {
        format!("verified project {name} ({revision})")
    };
    publish_line(verified).map_err(lost_report)
}
