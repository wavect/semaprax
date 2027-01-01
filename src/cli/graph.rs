use std::path::{Path, PathBuf};

use semaprax::diagnostic::Diagnostic;

/// A read-only execution graph including tests. It has no workspace handles.
pub(crate) fn joined(project: &str) -> Result<String, Vec<Diagnostic>> {
    use semaprax::diagnostic::quote_json;
    let manifest = super::project::resolve_positional(project.into());
    let checked = semaprax::project::ProjectProgram::load(&manifest)?;
    let graph = semaprax::graph::to_json(checked.joined())?;
    // Embed the checked bytes directly. Parsing into a generic JSON tree here
    // would impose a second, smaller recursion bound on legal expressions.
    let mut report = format!(
        r#"{{"schema":"semaprax.joined-project-graph.v1","project":{},"revision":{},"scope":"all_joined_modules","source_authority":false,"target_execution":false,"graph":"#,
        quote_json(checked.name()),
        quote_json(checked.revision()),
    );
    if report.len().saturating_add(graph.len()) > (16 << 20) - 2 {
        return Err(vec![Diagnostic::io(
            "SPX-G228",
            "joined project graph exceeds 16 MiB",
        )]);
    }
    report.push_str(&graph);
    report.push('}');
    Ok(report)
}

pub(crate) fn project_output(path: &Path) -> Result<Option<String>, Vec<Diagnostic>> {
    if !super::project::is_project_manifest(path) {
        return Ok(None);
    }
    semaprax::project::with_authenticated_project(path, |snapshot| {
        Ok(Some(snapshot.semantic_graph().to_owned()))
    })
}

pub(crate) fn parse(args: &[String]) -> Result<PathBuf, u8> {
    match args {
        [path] if !path.starts_with('-') => Ok(PathBuf::from(path)),
        [option, ..] if option.starts_with('-') => {
            eprintln!("unknown graph option `{option}`");
            Err(2)
        }
        _ => {
            eprintln!("graph requires exactly <file>");
            Err(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::project::strings;
    use super::*;

    #[test]
    fn graph_grammar_is_closed() {
        assert_eq!(
            parse(&strings(&["source.spx"])).unwrap(),
            PathBuf::from("source.spx")
        );
        for malformed in [
            &[][..],
            &["--unknown"][..],
            &["source.spx", "extra"][..],
            &["source.spx", "--unknown"][..],
        ] {
            assert!(parse(&strings(malformed)).is_err(), "{malformed:?}");
        }
    }
}
