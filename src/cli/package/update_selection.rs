//! Select one explicit root while preserving other locked roots and policy.
use super::source_catalog::digest;
use semaprax::project::ProjectManifest;
use std::collections::{BTreeMap, BTreeSet};

fn parse(text: &str) -> Result<ProjectManifest, String> {
    ProjectManifest::parse(text).map_err(|_| "candidate manifest refused".into())
}

fn blocks(text: &str) -> Vec<String> {
    text.trim_end_matches('\n')
        .split("\n\n")
        .map(str::to_owned)
        .collect()
}

fn render(parts: &[String]) -> String {
    format!("{}\n", parts.join("\n\n"))
}

pub(super) fn select(
    current: &ProjectManifest,
    existing: BTreeMap<(String, String), String>,
    offered: BTreeMap<(String, String), String>,
    name: &str,
    version: &str,
) -> Result<(ProjectManifest, BTreeMap<(String, String), String>), String> {
    let mut old = BTreeMap::new();
    let mut pool = BTreeMap::new();
    for (is_old, rows) in [(true, existing), (false, offered)] {
        for (coordinate, bytes) in rows {
            // The held input reader and the pinned catalog each verified their
            // own bytes. Reject two different subjects at the same coordinate
            // before the resolver independently replays the combined pool.
            if is_old
                && old
                    .insert(coordinate.0.clone(), coordinate.1.clone())
                    .is_some()
            {
                return Err("multiple locked versions".into());
            }
            if let Some(previous) = pool.get(&coordinate) {
                if previous != &bytes {
                    return Err("subject substitution".into());
                }
            } else {
                pool.insert(coordinate, bytes);
            }
        }
    }
    if !pool.contains_key(&(name.to_owned(), version.to_owned())) {
        return Err("selected subject unavailable".into());
    }
    let roots: BTreeSet<String> = current
        .published_dependencies()
        .map(|d| d.name().to_owned())
        .collect();
    for root in &roots {
        if !old.contains_key(root) {
            return Err("locked root unavailable".into());
        }
    }
    // Do not permit a different version of any other direct root to win.
    pool.retain(|(package, v), _| {
        if package == name {
            v == version
        } else if roots.contains(package) {
            old.get(package) == Some(v)
        } else {
            true
        }
    });
    let mut candidate = if let Some(dep) = current.dependencies().iter().find(|d| d.name() == name)
    {
        if dep.range().starts_with('=') {
            let before = format!("{name} = \"{}\"", dep.range());
            let after = format!("{name} = \"={version}\"");
            let mut parts = blocks(&current.to_canonical_toml());
            let block = parts
                .iter_mut()
                .find(|b| b.starts_with("[dependencies]\n"))
                .ok_or("missing dependency table")?;
            let mut replaced = false;
            *block = block
                .lines()
                .map(|line| {
                    if line == before {
                        replaced = true;
                        after.as_str()
                    } else {
                        line
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            if !replaced {
                return Err("missing dependency row".into());
            }
            parse(&render(&parts))?
        } else {
            current.clone()
        }
    } else {
        let text = current
            .with_dependency(name, &format!("={version}"))
            .map_err(|_| "invalid selected dependency")?;
        parse(&text)?
    };
    let chosen = super::source_install::selected(&candidate, &pool)?;
    if chosen.get(name).map(String::as_str) != Some(version)
        || roots
            .iter()
            .filter(|root| root.as_str() != name)
            .any(|root| chosen.get(root) != old.get(root))
    {
        return Err("selection changed another root".into());
    }
    let mut selected = BTreeMap::new();
    let mut entries = Vec::new();
    for (package, v) in chosen {
        let coordinate = (package.clone(), v.clone());
        let bytes = pool
            .remove(&coordinate)
            .ok_or("selected subject unavailable")?;
        let path = if old.get(&package) == Some(&v) {
            current
                .dependency_sources()
                .iter()
                .find(|row| row.name() == package)
                .map(|row| row.path().to_owned())
        } else {
            None
        }
        .unwrap_or_else(|| {
            let hash = digest(bytes.as_bytes());
            format!("vendor/{}/{}.json", &hash[7..23], &hash[23..])
        });
        entries.push(format!("{package} = \"{path}\""));
        selected.insert(coordinate, bytes);
    }
    let mut parts = blocks(&candidate.to_canonical_toml());
    parts.retain(|b| !b.starts_with("[dependency-sources]\n"));
    if !entries.is_empty() {
        let after = parts
            .iter()
            .position(|b| b.starts_with("[dependency-policy]\n"))
            .or_else(|| parts.iter().position(|b| b.starts_with("[dependencies]\n")))
            .ok_or("missing dependency table")?;
        parts.insert(
            after + 1,
            format!("[dependency-sources]\n{}", entries.join("\n")),
        );
    }
    candidate = parse(&render(&parts))?;
    Ok((candidate, selected))
}
