//! Patch receipts of one generation. A receipt reads the checked revision and
//! nothing that a later refresh needs, so one command asks a snapshot, and the
//! service passes each request on to a snapshot of its active generation.
use super::*;

impl SemanticWorkspaceSnapshot {
    /// Reconstruct one v1 candidate from this exact generation for the
    /// patch-receipt adapters.  Unlike transaction validation this performs no
    /// history mutation: receipt rendering, verification, comparison, and
    /// retained-evidence paging are read-only projections.
    fn with_patch_receipt_candidate<T>(
        &self,
        transaction_bytes: &[u8],
        operation: impl FnOnce(&ProjectCandidate) -> Result<T>,
    ) -> Result<T> {
        let artifacts = self.patch_receipt_artifacts(transaction_bytes)?;
        operation(artifacts.candidate())
    }

    fn patch_receipt_artifacts(
        &self,
        transaction_bytes: &[u8],
    ) -> Result<SemanticTransactionArtifacts> {
        let transaction = SemanticTransaction::from_json(transaction_bytes)?;
        if transaction.expected_workspace_revision() != self.generation.workspace_revision() {
            return Err(stale(
                "semantic workspace service patch receipt transaction revision is stale",
            ));
        }
        transaction.validate(Arc::clone(&self.generation.revision))
    }

    /// Render a compact compiler-owned receipt for a candidate reconstructed
    /// from the retained active generation.
    pub fn patch_receipt(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
    ) -> Result<String> {
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.patch_receipt(expected_candidate)
        })
    }

    /// Independently replay the selected candidate before verifying exact
    /// receipt bytes.  Caller bytes never become candidate authority.
    pub fn verify_patch_receipt(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
        receipt_bytes: &[u8],
    ) -> Result<String> {
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.verify_patch_receipt(expected_candidate, receipt_bytes)
        })
    }

    /// Render the explicit stale-selector receipt without admitting a
    /// candidate under the caller's mismatched selector.
    pub fn patch_receipt_refusal(
        &self,
        transaction_bytes: &[u8],
        requested_candidate: &str,
    ) -> Result<String> {
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.patch_receipt_refusal(requested_candidate)
        })
    }

    pub fn verify_patch_receipt_refusal(
        &self,
        transaction_bytes: &[u8],
        requested_candidate: &str,
        receipt_bytes: &[u8],
    ) -> Result<String> {
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.verify_patch_receipt_refusal(requested_candidate, receipt_bytes)
        })
    }

    /// List closed evidence families derived from a reconstructed immutable
    /// candidate.  There is no path, URL, or caller document retrieval route.
    pub fn patch_receipt_evidence_summary(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
    ) -> Result<String> {
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.patch_receipt_evidence_summary(expected_candidate)
        })
    }

    pub fn patch_receipt_evidence_page(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
        evidence_id: &str,
        expected_handle: &str,
        cursor: Option<&str>,
        page_size: usize,
        max_bytes: usize,
    ) -> Result<String> {
        let options = ProjectPatchReceiptEvidencePageOptions::new(page_size, max_bytes)?;
        self.with_patch_receipt_candidate(transaction_bytes, |candidate| {
            candidate.patch_receipt_evidence_page(
                expected_candidate,
                evidence_id,
                expected_handle,
                cursor,
                options,
            )
        })
    }

    /// Verify both supplied receipts independently before rendering their
    /// descriptive comparison. Both transaction inputs are replayed against
    /// this same retained active generation.
    pub fn compare_patch_receipts(
        &self,
        left_transaction_bytes: &[u8],
        left_expected_candidate: &str,
        left_receipt_bytes: &[u8],
        right_transaction_bytes: &[u8],
        right_expected_candidate: &str,
        right_receipt_bytes: &[u8],
    ) -> Result<String> {
        self.with_patch_receipt_candidate(left_transaction_bytes, |left| {
            self.with_patch_receipt_candidate(right_transaction_bytes, |right| {
                left.compare_patch_receipts(
                    left_expected_candidate,
                    left_receipt_bytes,
                    right,
                    right_expected_candidate,
                    right_receipt_bytes,
                )
            })
        })
    }

    /// Replay and verify an ordered bounded receipt set from this immutable
    /// generation before rendering a read-only comparison. The legacy pairwise
    /// operation remains available with its frozen schema and operands.
    pub fn compare_patch_receipt_set(&self, inputs: &[(&[u8], &str, &[u8])]) -> Result<String> {
        if inputs.len() < 2 {
            return Err(invalid(
                "patch receipt comparison requires at least two receipts",
            ));
        }
        if inputs.len() > MAX_SEMANTIC_WORKSPACE_SERVICE_PATCH_RECEIPT_COMPARISON_INPUTS {
            return Err(capacity("patch receipt comparison has too many receipts"));
        }
        let total_bytes =
            inputs
                .iter()
                .try_fold(0usize, |total, (transaction, candidate, receipt)| {
                    total
                        .checked_add(transaction.len())
                        .and_then(|value| value.checked_add(candidate.len()))
                        .and_then(|value| value.checked_add(receipt.len()))
                        .ok_or_else(|| capacity("patch receipt comparison input bytes overflow"))
                })?;
        if total_bytes > MAX_PROJECT_PATCH_RECEIPT_COMPARISON_BYTES {
            return Err(capacity("patch receipt comparison inputs exceed 128 KiB"));
        }
        let artifacts = inputs
            .iter()
            .map(|(transaction, _, _)| self.patch_receipt_artifacts(transaction))
            .collect::<Result<Vec<_>>>()?;
        let comparisons = artifacts
            .iter()
            .zip(inputs)
            .map(
                |(artifacts, (_, candidate, receipt))| ProjectPatchReceiptComparisonInput {
                    candidate: artifacts.candidate(),
                    expected_candidate: candidate,
                    receipt_bytes: receipt,
                },
            )
            .collect::<Vec<_>>();
        ProjectCandidate::compare_patch_receipt_set(&comparisons)
    }
}

/// The same requests against the generation that is active now.
impl SemanticWorkspaceService {
    fn receipts(&self) -> SemanticWorkspaceSnapshot {
        SemanticWorkspaceSnapshot {
            generation: Arc::clone(&self.active),
            exact_context_v2: None,
        }
    }

    pub fn patch_receipt(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
    ) -> Result<String> {
        self.receipts()
            .patch_receipt(transaction_bytes, expected_candidate)
    }

    pub fn verify_patch_receipt(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
        receipt_bytes: &[u8],
    ) -> Result<String> {
        self.receipts()
            .verify_patch_receipt(transaction_bytes, expected_candidate, receipt_bytes)
    }

    pub fn patch_receipt_refusal(
        &self,
        transaction_bytes: &[u8],
        requested_candidate: &str,
    ) -> Result<String> {
        self.receipts()
            .patch_receipt_refusal(transaction_bytes, requested_candidate)
    }

    pub fn verify_patch_receipt_refusal(
        &self,
        transaction_bytes: &[u8],
        requested_candidate: &str,
        receipt_bytes: &[u8],
    ) -> Result<String> {
        self.receipts().verify_patch_receipt_refusal(
            transaction_bytes,
            requested_candidate,
            receipt_bytes,
        )
    }

    pub fn patch_receipt_evidence_summary(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
    ) -> Result<String> {
        self.receipts()
            .patch_receipt_evidence_summary(transaction_bytes, expected_candidate)
    }

    pub fn patch_receipt_evidence_page(
        &self,
        transaction_bytes: &[u8],
        expected_candidate: &str,
        evidence_id: &str,
        expected_handle: &str,
        cursor: Option<&str>,
        page_size: usize,
        max_bytes: usize,
    ) -> Result<String> {
        self.receipts().patch_receipt_evidence_page(
            transaction_bytes,
            expected_candidate,
            evidence_id,
            expected_handle,
            cursor,
            page_size,
            max_bytes,
        )
    }

    pub fn compare_patch_receipts(
        &self,
        left_transaction_bytes: &[u8],
        left_expected_candidate: &str,
        left_receipt_bytes: &[u8],
        right_transaction_bytes: &[u8],
        right_expected_candidate: &str,
        right_receipt_bytes: &[u8],
    ) -> Result<String> {
        self.receipts().compare_patch_receipts(
            left_transaction_bytes,
            left_expected_candidate,
            left_receipt_bytes,
            right_transaction_bytes,
            right_expected_candidate,
            right_receipt_bytes,
        )
    }

    pub fn compare_patch_receipt_set(&self, inputs: &[(&[u8], &str, &[u8])]) -> Result<String> {
        self.receipts().compare_patch_receipt_set(inputs)
    }
}
