//! Run the producer projection against exactly the inputs of a verified lock.
use super::{source_install::errors, update::read_bound};
use semaprax::package_lock_v3::{create_project_subject, verify_dependency_subject};
use semaprax::project::with_locked_package_inputs;
use std::io::Write;

fn prepare(directory: &str) -> Result<String, String> {
    let root = std::path::absolute(directory).map_err(|_| "invalid producer directory")?;
    with_locked_package_inputs(&root.join("semaprax.toml"), |manifest, pins| {
        let mut budget = 4 * 1024 * 1024;
        let mut read = |file: &str| {
            let bytes = read_bound(&root, pins, file, budget)?;
            budget -= bytes.len();
            String::from_utf8(bytes).map_err(|_| "invalid library input".to_owned())
        };
        let sources = manifest
            .sources()
            .iter()
            .map(|path| read(path))
            .collect::<Result<Vec<_>, _>>()?;
        let objects = manifest
            .dependency_sources()
            .iter()
            .map(|row| read(row.path()))
            .collect::<Result<Vec<_>, _>>()?;
        let wire = create_project_subject(manifest, sources, objects)
            .map_err(|error| errors(vec![error]))?;
        verify_dependency_subject(&wire).map_err(|error| errors(vec![error]))?;
        Ok(wire)
    })
    .map_err(errors)?
}

pub(crate) fn project_subject(directory: &str) -> Result<(), u8> {
    let bytes = prepare(directory).map_err(|message| {
        eprintln!(
            "SPX-J126: {}",
            semaprax::diagnostic::terminal_field(&message)
        );
        1u8
    })?;
    let mut out = std::io::stdout().lock();
    out.write_all(bytes.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|_| {
            eprintln!("cannot write producer subject to standard output");
            1u8
        })
}
