//! Calls between two functions of one source, for Project Context and Impact.
//! A record is the caller of what its invariant clauses call.
//!
//! The workspace graph has an edge only where a use crosses a source. Without
//! the calls inside a source, a traversal also loses each caller that another
//! source reaches through them. The edges here come from the checked modules
//! the analysis retains; they are no edges of the graph and have no graph
//! ordinal. Their indexes follow those of the graph's edges.

use super::*;
use crate::hir;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct LocalCalls {
    /// Index of the first edge: the number of graph edges.
    first: usize,
    edges: Vec<WorkspaceEdge>,
    typed: Vec<WorkspaceAnalysisTypedEdge>,
    forward: BTreeMap<WorkspaceAnalysisNode, Vec<usize>>,
    reverse: BTreeMap<WorkspaceAnalysisNode, Vec<usize>>,
}

impl LocalCalls {
    /// One edge for each caller and callee, or none unless `included`.
    pub(super) fn build(
        analysis: &WorkspaceAnalysis,
        included: bool,
    ) -> Result<Self, Vec<Diagnostic>> {
        let mut local = Self {
            first: analysis.edges().len(),
            ..Self::default()
        };
        if !included {
            return Ok(local);
        }
        for module in analysis.modules() {
            for function in module.functions().iter() {
                local.collect(
                    analysis,
                    module.path(),
                    function.id.as_str(),
                    &function.requires,
                    &function.body,
                    &function.ensures,
                )?;
            }
            for template in module.function_templates().iter() {
                local.collect(
                    analysis,
                    module.path(),
                    template.id.as_str(),
                    &template.requires,
                    &template.body,
                    &template.ensures,
                )?;
            }
            for (record, clauses) in module.record_invariants() {
                local.collect(
                    analysis,
                    module.path(),
                    record,
                    &clauses.requires,
                    &clauses.body,
                    &[],
                )?;
            }
        }
        Ok(local)
    }

    fn collect(
        &mut self,
        analysis: &WorkspaceAnalysis,
        path: &str,
        caller: &str,
        requires: &[hir::ResolvedExpr],
        body: &hir::ResolvedExpr,
        ensures: &[hir::ResolvedExpr],
    ) -> Result<(), Vec<Diagnostic>> {
        let own = |id: &str| {
            analysis.declarations.get(id).is_some_and(|fact| {
                fact.origin != IdentityOrigin::CompilerOwned && fact.path.as_deref() == Some(path)
            })
        };
        if !own(caller) {
            return Ok(());
        }
        let roots = requires
            .iter()
            .map(|root| (root, "requires"))
            .chain(std::iter::once((body, "body")))
            .chain(ensures.iter().map(|root| (root, "ensures")));
        let mut seen = BTreeSet::new();
        for (root, site) in roots {
            let mut pending = vec![root];
            while let Some(expression) = pending.pop() {
                match &expression.kind {
                    hir::ResolvedExprKind::Call { callee, .. }
                    | hir::ResolvedExprKind::FunctionReference { target: callee }
                        if own(callee.as_str()) && seen.insert(callee.as_str()) =>
                    {
                        self.push(WorkspaceEdge::local_call(
                            path,
                            caller,
                            callee.as_str(),
                            site,
                            expression.id.as_str(),
                            seen.len() - 1,
                        ))?;
                    }
                    // The children of a closure are its captures only.
                    hir::ResolvedExprKind::Closure { body, .. } => pending.push(body),
                    _ => {}
                }
                hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
            }
        }
        Ok(())
    }

    fn push(&mut self, edge: WorkspaceEdge) -> Result<(), Vec<Diagnostic>> {
        reserve_entry::<(WorkspaceEdge, WorkspaceAnalysisTypedEdge)>()?;
        let index = self.first + self.edges.len();
        let typed = typed_edge(&edge)?;
        push_index(&mut self.forward, clone_node(&typed.source), index)?;
        push_index(&mut self.reverse, clone_node(&typed.target), index)?;
        self.typed.push(typed);
        self.edges.push(edge);
        Ok(())
    }

    pub(super) fn adjacent(
        &self,
        node: &WorkspaceAnalysisNode,
        reached_by: WorkspaceAnalysisReachedBy,
    ) -> &[usize] {
        match reached_by {
            WorkspaceAnalysisReachedBy::Forward => self.forward.get(node),
            WorkspaceAnalysisReachedBy::Reverse => self.reverse.get(node),
            WorkspaceAnalysisReachedBy::Root => None,
        }
        .map_or(&[], Vec::as_slice)
    }

    pub(super) fn typed<'a>(
        &'a self,
        analysis: &'a WorkspaceAnalysis,
        index: usize,
    ) -> &'a WorkspaceAnalysisTypedEdge {
        match analysis.typed_edges.get(index) {
            Some(edge) => edge,
            None => &self.typed[index - self.first],
        }
    }

    pub(super) fn typed_edges(&self) -> &[WorkspaceAnalysisTypedEdge] {
        &self.typed
    }
}

impl WorkspaceAnalysis {
    /// The edge of a path in facts that may hold calls inside one source.
    pub(super) fn edge<'a>(
        &'a self,
        local: &'a LocalCalls,
        path_edge: &WorkspaceAnalysisPathEdge,
    ) -> &'a WorkspaceEdge {
        match self.edges().get(path_edge.edge_index) {
            Some(edge) => edge,
            None => &local.edges[path_edge.edge_index - local.first],
        }
    }

    pub(super) fn typed_edge<'a>(
        &'a self,
        local: &'a LocalCalls,
        path_edge: &WorkspaceAnalysisPathEdge,
    ) -> &'a WorkspaceAnalysisTypedEdge {
        local.typed(self, path_edge.edge_index)
    }
}
