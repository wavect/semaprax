//! One generation for a caller that asks and leaves, such as one command.
//!
//! [`SemanticWorkspaceService::open`](super::SemanticWorkspaceService::open)
//! checks the whole Project once more to fill the module cache that its later
//! refreshes read. A command never refreshes, so it derives the generation from
//! the revision that it already checked and leaves that build out.
use std::sync::Arc;

use super::*;

impl SemanticWorkspaceSnapshot {
    /// The generation that a service opened from `revision` would hold.
    pub fn derive(revision: Arc<ProjectRevision>) -> Result<Self> {
        Ok(Self {
            generation: Arc::new(derive_generation(revision, None, None)?),
            exact_context_v2: None,
        })
    }

    /// Validate exact canonical transaction bytes against this generation. The
    /// service's `validate_transaction` gives the same artifacts and also
    /// appends to its history, which a snapshot does not have.
    pub fn validate_transaction(
        &self,
        transaction_bytes: &[u8],
    ) -> Result<SemanticTransactionArtifacts> {
        let transaction = SemanticTransaction::from_json(transaction_bytes)?;
        if transaction.expected_workspace_revision() != self.workspace_revision() {
            return Err(stale(
                "semantic workspace service transaction revision is stale",
            ));
        }
        transaction.validate(Arc::clone(&self.generation.revision))
    }

    /// The same for one additive v2 transaction.
    pub fn validate_transaction_v2(
        &self,
        transaction_bytes: &[u8],
    ) -> Result<SemanticTransactionArtifactsV2> {
        let transaction = SemanticTransactionV2::parse(transaction_bytes)?;
        if transaction.expected_workspace_revision() != self.workspace_revision() {
            return Err(stale(
                "semantic workspace service v2 transaction revision is stale",
            ));
        }
        transaction.validate(Arc::clone(&self.generation.revision))
    }
}
