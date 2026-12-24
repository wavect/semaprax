use super::*;

#[test]
fn typed_public_generation_verification_and_application_keep_full_legacy_bytes() {
    let fixture = Fixture::new("typed-report-parity");
    let old =
        semantic_workspace_operations::generate_evidence(&fixture.root, &fixture.proposal).unwrap();
    let current = semantic_workspace_operations::reporting::generate_evidence(
        &fixture.root,
        &fixture.proposal,
    )
    .unwrap();
    assert_eq!(old.operations_evidence(), current.operations_evidence());
    let evidence = fixture.root.join("typed-evidence.json");
    std::fs::write(&evidence, old.operations_evidence()).unwrap();
    let old_receipt =
        semantic_workspace_operations::verify(&fixture.root, &fixture.proposal, &evidence).unwrap();
    let current_receipt = semantic_workspace_operations::reporting::verify(
        &fixture.root,
        &fixture.proposal,
        &evidence,
    )
    .unwrap();
    assert_eq!(old_receipt, current_receipt);
    let receipt = semantic_workspace_operations::reporting::apply(
        &fixture.root,
        &fixture.proposal,
        &evidence,
    )
    .unwrap();
    let legacy_fixture = Fixture::new("typed-report-legacy-apply");
    let legacy_artifacts = semantic_workspace_operations::generate_evidence(
        &legacy_fixture.root,
        &legacy_fixture.proposal,
    )
    .unwrap();
    let legacy_evidence = legacy_fixture.root.join("typed-evidence.json");
    std::fs::write(&legacy_evidence, legacy_artifacts.operations_evidence()).unwrap();
    let legacy_receipt = semantic_workspace_operations::apply(
        &legacy_fixture.root,
        &legacy_fixture.proposal,
        &legacy_evidence,
    )
    .unwrap();
    assert_eq!(receipt, legacy_receipt);
}

#[test]
fn typed_public_evidence_refusal_keeps_complete_original_diagnostics() {
    let fixture = Fixture::new("typed-report-negative");
    let evidence = fixture.root.join("invalid-evidence.json");
    std::fs::write(&evidence, "{}\n").unwrap();
    let old = semantic_workspace_operations::verify(&fixture.root, &fixture.proposal, &evidence)
        .unwrap_err();
    let current = semantic_workspace_operations::reporting::verify(
        &fixture.root,
        &fixture.proposal,
        &evidence,
    )
    .unwrap_err();
    assert_complete_report_equality(current.reported().unwrap(), old.as_slice());
}

// Complete semantic equality without the library's cfg(test)-only PartialEq.
fn assert_complete_report_equality(
    actual: &[semaprax::diagnostic::Diagnostic],
    expected: &[semaprax::diagnostic::Diagnostic],
) {
    use semaprax::{ast::Span, diagnostic::Diagnostic};
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        // Exhaustive patterns ensure a future field cannot be silently omitted.
        let Diagnostic {
            code,
            severity,
            message,
            path,
            span,
            help,
            related,
        } = actual;
        let Diagnostic {
            code: expected_code,
            severity: expected_severity,
            message: expected_message,
            path: expected_path,
            span: expected_span,
            help: expected_help,
            related: expected_related,
        } = expected;
        assert_eq!(code, expected_code);
        assert_eq!(severity, expected_severity);
        assert_eq!(message.as_ref(), expected_message.as_ref());
        assert_eq!(path.as_deref(), expected_path.as_deref());
        assert_eq!(
            span.map(
                |Span {
                     start,
                     end,
                     line,
                     column,
                 }| (start, end, line, column)
            ),
            expected_span.map(
                |Span {
                     start,
                     end,
                     line,
                     column,
                 }| (start, end, line, column)
            ),
        );
        assert_eq!(help.as_deref(), expected_help.as_deref());
        assert_eq!(related, expected_related);
    }
}
