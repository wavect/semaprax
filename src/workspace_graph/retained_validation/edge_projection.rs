//! Borrow immutable edge bytes for exact transient validation projections.
use crate::diagnostic::Diagnostic;
use crate::workspace_graph::{
    limit_error, reserve_builder_structure, WorkspaceEdge, MAX_CROSS_FILE_EDGES,
};

impl super::AuthenticatedCall<'_> {
    pub(super) fn expression(&self) -> String {
        crate::workspace_graph::edge_expression_text(self.caller, self.path)
    }
}

pub(super) fn call_projection_mismatch() -> Vec<Diagnostic> {
    vec![crate::workspace_graph::graph_error(
        "SPX-G173",
        "emitted workspace call edges disagree with authenticated AST/HIR occurrences",
    )]
}

pub(super) fn push_edge_reference<'a>(
    edges: &mut Vec<&'a WorkspaceEdge>,
    edge: &'a WorkspaceEdge,
) -> Result<(), Vec<Diagnostic>> {
    if edges.len() == MAX_CROSS_FILE_EDGES {
        return Err(vec![limit_error(
            "resolved_cross_file_edges",
            MAX_CROSS_FILE_EDGES,
        )]);
    }
    reserve_builder_structure(std::mem::size_of::<&WorkspaceEdge>())?;
    edges.push(edge);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::workspace_graph::{build_owned, retained_validation, WorkspaceSource};
    use std::path::Path;

    #[test]
    fn replay_keeps_canonical_bytes_and_the_original_refusal_boundary() {
        use crate::bounded_output::{budgeted_format, with_limit_usage_refusal};
        use crate::hir;
        use crate::test_allocation_observer::measure;

        // Freeze the original write boundaries independently of the shared
        // encoder. Joining two adjacent writes changes partial refusal debits.
        fn previous(owner: &hir::DeclarationId, kind: &str, path: &str) -> String {
            let text = budgeted_format(format_args!(
                "declaration:{}:{}:{kind}:{}:{path}",
                owner.as_str().len(),
                owner,
                path.len()
            ));
            hir::ExpressionId::from_owned(text).as_str().to_owned()
        }

        for (caller, path) in [("app.main", "body.tail"), ("é:命", "requires.0:β")] {
            let owner = hir::DeclarationId::new(caller);
            let original = || previous(&owner, "expression", path);
            let replay = || crate::workspace_graph::edge_expression_identity(caller, path);
            let (expected, old) = measure(original);
            let (actual, new) = measure(replay);
            assert_eq!(expected, actual);
            assert_eq!(actual.capacity(), actual.len());
            assert!(!old.invalid && !new.invalid);
            assert!(new.allocations < old.allocations);
            let (_, overflow, debit, _) = with_limit_usage_refusal(usize::MAX, original);
            assert!(!overflow);
            for limit in 0..=debit + 1 {
                let reference = with_limit_usage_refusal(limit, original);
                assert_eq!(reference.1, limit < debit);
                assert_eq!(
                    with_limit_usage_refusal(limit, replay),
                    reference,
                    "limit {limit}"
                );
                assert_eq!(
                    with_limit_usage_refusal(limit, || hir::workspace_expression_identity(
                        &owner, path
                    )),
                    reference,
                    "canonical identity at limit {limit}"
                );
            }
        }
    }

    #[test]
    fn borrowed_call_projection_checks_the_complete_occurrence_multiset() {
        check_occurrences(false);
    }

    #[test]
    fn compact_call_replay_checks_the_complete_occurrence_multiset() {
        check_occurrences(true);
    }

    fn check_occurrences(compact: bool) {
        let sources = vec![
            WorkspaceSource {
                path: "app/main.spx".to_owned(),
                source: "module app.main;\nuse function @id(\"lib.answer\") from lib.core as answer;\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    answer() + answer()\n}\n".to_owned(),
            },
            WorkspaceSource {
                path: "lib/core.spx".to_owned(),
                source: "module lib.core;\n\n@id(\"lib.answer\")\nfn answer() -> i64\n{\n    42\n}\n".to_owned(),
            },
        ];
        let programs = sources
            .iter()
            .map(|source| crate::parse(&source.source, Path::new(&source.path)).unwrap())
            .collect::<Vec<_>>();
        let built = build_owned(sources).unwrap();
        let validate = |edges: &[crate::workspace_graph::WorkspaceEdge]| {
            retained_validation::validate_core_facts(&programs, &built.hir.modules, edges, compact)
        };
        validate(&built.edges).unwrap();
        let mut missing = built.edges.clone();
        missing.remove(missing.iter().position(|edge| edge.kind == "call").unwrap());
        assert_eq!(validate(&missing).unwrap_err()[0].code, "SPX-G173");
        let mut extra = built.edges.clone();
        let mut forged = extra
            .iter()
            .find(|edge| edge.kind == "call")
            .unwrap()
            .clone();
        forged.ast_path.push_str(".extra");
        forged.expression.push_str(".extra");
        forged.ordinal += 99;
        extra.push(forged);
        assert_eq!(validate(&extra).unwrap_err()[0].code, "SPX-G173");

        assert_eq!(
            built
                .edges
                .iter()
                .filter(|edge| edge.kind == "call")
                .count(),
            2
        );
        for field in [
            "caller_path",
            "caller",
            "target_path",
            "target",
            "kind",
            "site",
            "expression",
            "ast_path",
            "alias",
            "ordinal",
            "duplicate",
        ] {
            let mut edges = built.edges.clone();
            let index = edges.iter().position(|edge| edge.kind == "call").unwrap();
            let edge = &mut edges[index];
            match field {
                "caller_path" => edge.caller_path.push_str(".forged"),
                "caller" => edge.caller.push_str(".forged"),
                "target_path" => edge.target_path.push_str(".forged"),
                "target" => edge.target.push_str(".forged"),
                "kind" => edge.kind = "type_reference",
                "site" => edge.site = "requires",
                "expression" => edge.expression.push_str(".forged"),
                "ast_path" => edge.ast_path.push_str(".forged"),
                "alias" => edge.alias.push_str(".forged"),
                "ordinal" => edge.ordinal += 1,
                "duplicate" => {
                    let duplicate = edge.clone();
                    edges.push(duplicate);
                }
                _ => unreachable!(),
            }
            let errors = validate(&edges).expect_err(field);
            assert_eq!(errors[0].code, "SPX-G173", "{field}");
        }
    }
}
