//! `semaprax service`: one persistent canonical semantic workspace over stdio.

use std::path::PathBuf;

use semaprax::diagnostic::Diagnostic;
use semaprax::project::with_authenticated_project;
use semaprax::semantic_service_mcp::{serve_semantic_workspace_mcp, SemanticWorkspaceMcpSession};
use semaprax::semantic_service_transport::serve_semantic_workspace_stdio;

use super::mcp_tools::ProjectTools;
use super::project::{is_project_manifest, resolve_positional};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Stdio,
    /// `service --mcp`: the Project must load before the session starts.
    Mcp,
    /// `mcp`: the session starts in any directory and loads on demand. It
    /// lists a short catalogue unless `--all-tools` asks for every tool.
    McpOnDemand {
        all_tools: bool,
    },
}

pub(crate) struct ServiceOptions {
    manifest: PathBuf,
    mode: Mode,
}

pub(crate) fn parse(args: &[String]) -> Result<ServiceOptions, u8> {
    let (project, mode) = match args {
        [project] => (project, Mode::Stdio),
        [project, flag] if flag == "--mcp" => (project, Mode::Mcp),
        _ => return usage(),
    };
    if project.is_empty() || project.starts_with('-') {
        return usage();
    }
    select("service", project, mode)
}

/// `semaprax mcp [root] [--all-tools]`. The current directory is the default
/// because MCP hosts start servers there.
pub(crate) fn parse_mcp(args: &[String]) -> Result<ServiceOptions, u8> {
    let (args, all_tools) = match args {
        [rest @ .., flag] if flag == "--all-tools" => (rest, true),
        _ => (args, false),
    };
    let root = match args {
        [] => ".",
        [root] if !root.is_empty() && !root.starts_with('-') => root,
        _ => {
            eprintln!("mcp accepts only [root] [--all-tools]");
            return Err(2);
        }
    };
    select("mcp", root, Mode::McpOnDemand { all_tools })
}

fn select(command: &str, project: &str, mode: Mode) -> Result<ServiceOptions, u8> {
    let manifest = resolve_positional(PathBuf::from(project));
    if !is_project_manifest(&manifest) {
        eprintln!("{command} requires a Project directory or semaprax.toml");
        return Err(2);
    }
    Ok(ServiceOptions { manifest, mode })
}

pub(crate) fn run(options: ServiceOptions, report: impl Fn(&[Diagnostic]) -> u8) -> Result<(), u8> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let tools = || Box::new(ProjectTools::new(options.manifest.clone()));
    // End the authenticated loader lifetime before stdio starts. The retained
    // revision is fully owned, so no service request or EOF settlement can
    // reopen a startup Project path. Only `check_project`, `test_project` and
    // the opening of an on-demand session read this same manifest again.
    let load =
        || with_authenticated_project(&options.manifest, |snapshot| Ok(snapshot.retain_revision()));
    let result = match options.mode {
        Mode::Stdio => {
            let revision = load().map_err(|errors| report(&errors))?;
            serve_semantic_workspace_stdio(stdin.lock(), stdout.lock(), revision)
        }
        Mode::Mcp => {
            let session = load()
                .and_then(SemanticWorkspaceMcpSession::open)
                .map_err(|errors| report(&errors))?
                .with_host(tools());
            serve_semantic_workspace_mcp(stdin.lock(), stdout.lock(), session)
        }
        Mode::McpOnDemand { all_tools } => {
            let mut session = SemanticWorkspaceMcpSession::on_demand(tools());
            if !all_tools {
                session = session.brief();
            }
            serve_semantic_workspace_mcp(stdin.lock(), stdout.lock(), session)
        }
    };
    result.map_err(|error| {
        report(&[Diagnostic::io(
            "SPX-G548",
            format!("semantic workspace service ended: {error}"),
        )])
    })
}

fn usage<T>() -> Result<T, u8> {
    eprintln!("service requires exactly <project> [--mcp]");
    Err(2)
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn grammar_is_closed() {
        let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|root| {
                root.join("tests/project_scalar_wit_interface_v1/semaprax.toml")
                    .is_file()
            })
            .expect("repository fixture root");
        let project = repository.join("tests/project_scalar_wit_interface_v1");
        assert_eq!(
            parse(&[project.to_string_lossy().into_owned()])
                .unwrap()
                .manifest,
            project.join("semaprax.toml")
        );
        let manifest = repository.join("fixtures/semaprax.toml");
        assert_eq!(
            parse(&[manifest.to_string_lossy().into_owned()])
                .unwrap()
                .manifest,
            manifest
        );
        assert_eq!(
            parse(&strings(&["fixtures/semaprax.toml", "--mcp"]))
                .unwrap()
                .mode,
            Mode::Mcp
        );
        for malformed in [
            &[][..],
            &[""][..],
            &["--stdio"][..],
            &["module.spx"][..],
            &["--mcp", "fixtures"][..],
            &["fixtures", "--mcp", "extra"][..],
            &["fixtures", "extra"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
        let alias = parse_mcp(&strings(&["fixtures/semaprax.toml"])).unwrap();
        assert_eq!(alias.mode, Mode::McpOnDemand { all_tools: false });
        let all = parse_mcp(&strings(&["fixtures/semaprax.toml", "--all-tools"])).unwrap();
        assert_eq!(all.mode, Mode::McpOnDemand { all_tools: true });
        for malformed in [&["--mcp"][..], &["fixtures", "extra"][..], &[""][..]] {
            assert!(parse_mcp(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
