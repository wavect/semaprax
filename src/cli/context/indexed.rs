//! Project context v2 retains the full v1 nodes and changes only edge endpoints.
use super::{invalid_projection, member, Diagnostic, Output, Value};
use std::collections::BTreeMap;
use std::fmt::Write as _;

type Positions<'a> = BTreeMap<(&'a str, &'a str), usize>;

fn endpoint(
    out: &mut Output,
    positions: &Positions<'_>,
    id: &Value,
    path: &Value,
) -> Result<(), Vec<Diagnostic>> {
    let key = (
        id.as_str().ok_or_else(invalid_projection)?,
        path.as_str().ok_or_else(invalid_projection)?,
    );
    match positions.get(&key) {
        Some(position) => write!(out, "{position}"),
        None => write!(out, "[{id},{path}]"),
    }
    .map_err(|_| invalid_projection())
}

pub(super) fn edges(out: &mut Output, nodes: &Value, edges: &Value) -> Result<(), Vec<Diagnostic>> {
    let mut positions = Positions::new();
    for (i, node) in nodes
        .as_array()
        .ok_or_else(invalid_projection)?
        .iter()
        .enumerate()
    {
        let id = member(node, "id")?
            .as_str()
            .ok_or_else(invalid_projection)?;
        // Capability nodes have no path. Edges always carry a path string,
        // so their full pair must survive when only a pathless node exists.
        match member(node, "path")? {
            Value::Null => continue,
            Value::String(path) => {
                positions.entry((id, path.as_str())).or_insert(i);
            }
            _ => return Err(invalid_projection()),
        }
    }
    for (i, edge) in edges
        .as_array()
        .ok_or_else(invalid_projection)?
        .iter()
        .enumerate()
    {
        let separator = if i == 0 { "" } else { "," };
        write!(out, "{separator}[{},", member(edge, "kind")?).map_err(|_| invalid_projection())?;
        endpoint(
            out,
            &positions,
            member(edge, "caller")?,
            member(edge, "caller_path")?,
        )?;
        out.write_char(',').map_err(|_| invalid_projection())?;
        endpoint(
            out,
            &positions,
            member(edge, "target")?,
            member(edge, "target_path")?,
        )?;
        write!(
            out,
            ",{},{}]",
            member(edge, "site")?,
            member(edge, "expression")?
        )
        .map_err(|_| invalid_projection())?;
    }
    Ok(())
}
