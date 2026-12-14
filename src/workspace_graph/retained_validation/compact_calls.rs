use super::*;

pub(super) fn reconstruct<'a>(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    edges: &'a [WorkspaceEdge],
) -> Result<Vec<&'a WorkspaceEdge>, Vec<Diagnostic>> {
    let mut calls = Vec::new();
    for edge in edges.iter().filter(|edge| edge.kind == "call") {
        push_edge_reference(&mut calls, edge)?;
    }
    calls.sort();
    if calls.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(mismatch());
    }
    let mut replayed = 0usize;
    visit_authenticated_calls(programs, modules, |call| {
        let expression = call.expression();
        let key = (
            call.caller_path,
            call.caller,
            call.target_path,
            call.target,
            "call",
            call.site,
            expression.as_str(),
            call.path,
            call.alias,
            call.ordinal,
        );
        if calls
            .binary_search_by(|edge| edge_key(edge).cmp(&key))
            .is_err()
        {
            return Err(mismatch());
        }
        replayed = replayed.checked_add(1).ok_or_else(mismatch)?;
        Ok(())
    })?;
    if replayed != calls.len() {
        return Err(mismatch());
    }
    Ok(calls)
}

fn edge_key(edge: &WorkspaceEdge) -> (&str, &str, &str, &str, &str, &str, &str, &str, &str, usize) {
    (
        &edge.caller_path,
        &edge.caller,
        &edge.target_path,
        &edge.target,
        edge.kind,
        edge.site,
        &edge.expression,
        &edge.ast_path,
        &edge.alias,
        edge.ordinal,
    )
}
fn mismatch() -> Vec<Diagnostic> {
    super::edge_projection::call_projection_mismatch()
}
