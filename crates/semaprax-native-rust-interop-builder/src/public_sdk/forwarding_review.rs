//! Read-only two-hop review. Never constructs or promotes a policy token.
use super::{mismatch, Diagnostic, GuardedForeignCallerEvidence, ProjectRevision};
use semaprax::hir::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedType,
};
use serde_json::{json, Value};

fn tail(mut expr: &ResolvedExpr) -> &ResolvedExpr {
    while let ResolvedExprKind::Block { statements, tail } = &expr.kind {
        if !statements.is_empty() {
            break;
        }
        expr = tail;
    }
    expr
}

fn forwards(f: &ResolvedFunction, args: &[ResolvedExpr]) -> bool {
    f.return_type == ResolvedType::I64 && f.requires.is_empty() && f.ensures.is_empty()
        && f.yields.is_none() && f.params.len() == args.len()
        && f.params.iter().zip(args).all(|(param,arg)| {
            param.ty == ResolvedType::I64 && param.ownership == OwnershipMode::Value &&
            matches!(&arg.kind, ResolvedExprKind::Place(p) if p.root == param.id && p.projections.is_empty())
        })
}

fn export<'a>(revision: &'a ProjectRevision, id: &str) -> Option<&'a ResolvedFunction> {
    if !revision.manifest().web_exports().iter().any(|e| e == id) {
        return None;
    }
    let mut found = revision
        .public_api_program()
        .functions
        .iter()
        .filter(|f| f.id.as_str() == id);
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

impl GuardedForeignCallerEvidence {
    /// Require both exported hops to forward all and only their own i64
    /// parameters, in order. Ordinary direct-route admission is unchanged.
    pub fn forwarding_review(
        &self,
        revision: &ProjectRevision,
        wrapper: &str,
    ) -> Result<String, Vec<Diagnostic>> {
        self.replay(revision)?;
        let caller = self.caller();
        let outer =
            export(revision, wrapper).ok_or_else(|| mismatch("missing exported wrapper"))?;
        let inner = export(revision, caller.caller_id())
            .ok_or_else(|| mismatch("missing guarded forwarder"))?;
        let edge = tail(&outer.body);
        let ResolvedExprKind::Call {
            callee,
            args,
            type_arguments,
            instance,
        } = &edge.kind
        else {
            return Err(mismatch("expected one direct forwarding call"));
        };
        let ResolvedExprKind::NativeRustImportCall(import) = &tail(&inner.body).kind else {
            return Err(mismatch("expected guarded import"));
        };
        if outer.id == inner.id
            || callee != &inner.id
            || instance.is_some()
            || !type_arguments.is_empty()
            || !forwards(outer, args)
            || !forwards(inner, &import.args)
            || outer.effects != inner.effects
            || import.import.as_str() != caller.import_id()
        {
            return Err(mismatch("foreign forwarding route changed"));
        }
        let frontier: Value = serde_json::from_str(&caller.frontier().public_view())
            .map_err(|_| mismatch("invalid guarded frontier"))?;
        let report = json!({
            "schema":"semaprax.guarded-forwarding-review.v1",
            "project_revision":revision.project_revision(),
            "semantic_graph_digest":revision.semantic_graph_digest(),
            "manifest_digest":self.manifest_digest(),
            "path":[wrapper,caller.caller_id(),caller.import_id()],
            "occurrences":[edge.id.as_str(),import.expression.as_str()],
            "conditions":caller.conditions(),
            "frontier":frontier,
            "source_route_proved":true,
            "checked_at_runtime":[],
            "guarded_i64_range":caller.guarded_i64_range(),
            "foreign_internals_proved":false,
            "publication_authority":false,
        });
        Ok(format!("{report}\n"))
    }

    pub fn verify_forwarding_review(
        &self,
        revision: &ProjectRevision,
        wrapper: &str,
        submitted: &str,
    ) -> Result<(), Vec<Diagnostic>> {
        if self.forwarding_review(revision, wrapper)? != submitted {
            return Err(mismatch("changed two-hop forwarding evidence"));
        }
        Ok(())
    }
}
