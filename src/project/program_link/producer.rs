//! Projection of an authenticated scalar Project into a package producer.
//!
//! This only transforms the sources supplied by the caller. Authentication,
//! publication, and holding the inputs across publication belong to the caller.
use super::*;

pub(crate) fn producer_projection(
    manifest: &ProjectManifest,
    sources: &[SemanticWorkspaceSource],
) -> Result<(String, String), Vec<Diagnostic>> {
    let refuse = |message: &str| vec![Diagnostic::io("SPX-G172", message)];
    if !joinable(manifest)
        || !manifest.capabilities().is_empty()
        || !manifest.interface_bindings().is_empty()
        || !manifest.rust_dependencies().is_empty()
        || manifest.sources().len() != 2
        || manifest.entry() != manifest.name()
        || manifest.web_exports().is_empty()
    {
        return Err(refuse(
            "package producer requires one pure scalar entry module and one test module",
        ));
    }
    let mut paths = BTreeSet::new();
    let mut own = Vec::new();
    let mut dependencies = BTreeMap::new();
    for source in sources {
        if !paths.insert(source.path.as_str()) {
            return Err(refuse("package producer received duplicate source paths"));
        }
        let program = crate::parse(&source.source, &source.path).map_err(|error| vec![error])?;
        if crate::format::canonical(&program) != source.source {
            return Err(refuse("package producer requires canonical sources"));
        }
        if !program.permits.is_empty()
            || program
                .functions
                .iter()
                .any(|function| !function.effects.is_empty())
            || !program.interfaces.is_empty()
            || !program.agents.is_empty()
        {
            return Err(refuse(
                "package producer requires pure sources without interfaces or agents",
            ));
        }
        if manifest.sources().contains(&source.path) {
            own.push((source, program));
        } else {
            // Only synthetic source paths produced by the authenticated dependency loader.
            let Some(rest) = source.path.strip_prefix("dependencies/") else {
                return Err(refuse("package producer received an unknown source"));
            };
            let valid = rest.split_once('/').is_some_and(|(first, second)| {
                first.len() == 32
                    && second.len() == 36
                    && second.ends_with(".spx")
                    && first
                        .bytes()
                        .chain(second.bytes().take(32))
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            });
            if !valid
                || dependencies
                    .insert(program.module.clone(), program)
                    .is_some()
            {
                return Err(refuse(
                    "package producer received malformed or duplicate dependencies",
                ));
            }
        }
    }
    if own.len() != 2
        || manifest
            .sources()
            .iter()
            .any(|path| !paths.contains(path.as_str()))
    {
        return Err(refuse(
            "package producer requires exactly the declared sources",
        ));
    }
    let Some((entry_source, entry)) = own
        .iter()
        .find(|(_, program)| program.module == manifest.entry())
    else {
        return Err(refuse("package producer entry module is missing"));
    };
    if own
        .iter()
        .filter(|(_, program)| program.module == manifest.test_module())
        .count()
        != 1
        || manifest.entry() == manifest.test_module()
    {
        return Err(refuse("package producer test module is missing"));
    }
    let Some(exports) = &entry.exports else {
        return Err(refuse("package producer requires explicit source exports"));
    };
    if exports.functions.is_empty()
        || !exports.effects.is_empty()
        || !exports.types.is_empty()
        || !exports.protocols.is_empty()
        || exports.functions != manifest.web_exports()
    {
        return Err(refuse(
            "package producer source exports must match the web exports",
        ));
    }
    let declared: BTreeSet<&str> = manifest
        .dependencies()
        .iter()
        .map(|dependency| dependency.name())
        .collect();
    let supplied: BTreeSet<&str> = dependencies.keys().map(String::as_str).collect();
    if !declared.is_subset(&supplied) || supplied.iter().any(|name| name.starts_with("std.")) {
        return Err(refuse(
            "package producer dependencies must be ordinary published packages",
        ));
    }
    // A producer imports its direct requirements. A supplied module outside
    // that set must be reachable through the imports of those requirements.
    // The checked linker below enforces export visibility and rejects cycles.
    let mut reachable = BTreeSet::new();
    let mut pending = declared.iter().copied().collect::<Vec<_>>();
    while let Some(name) = pending.pop() {
        if !reachable.insert(name) {
            continue;
        }
        let Some(program) = dependencies.get(name) else {
            return Err(refuse("package producer is missing an imported dependency"));
        };
        pending.extend(
            program
                .module_uses
                .iter()
                .map(|item| item.target_module.as_str()),
        );
    }
    if reachable != supplied {
        return Err(refuse("package producer received an unused dependency"));
    }
    let names = entry
        .functions
        .iter()
        .flat_map(names::mentioned_by)
        .collect::<BTreeSet<_>>();
    let imported: BTreeSet<&str> = entry
        .module_uses
        .iter()
        .filter(|item| names.contains(&item.alias))
        .map(|item| item.target_module.as_str())
        .collect();
    if imported != declared
        || entry
            .module_uses
            .iter()
            .any(|item| !declared.contains(item.target_module.as_str()))
    {
        return Err(refuse(
            "package producer must import every declared dependency",
        ));
    }
    let linked = link_sources(manifest, sources, PathBuf::new()).map_err(|errors| {
        if errors.is_empty() {
            refuse("package producer cannot link these sources")
        } else {
            errors
        }
    })?;
    let mut standalone = linked.program().clone();
    standalone.exports = Some(exports.clone());
    Ok((
        entry_source.source.clone(),
        crate::format::canonical(&standalone),
    ))
}
