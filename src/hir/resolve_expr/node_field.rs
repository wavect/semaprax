//! Which payload field of a constructor refers to a node (`recursive_variants`).
use super::*;

impl Resolver<'_, '_> {
    /// The recursive variant that this case field names.
    pub(in crate::hir) fn node_field(
        &self,
        case: &DeclarationId,
        field: &DeclarationId,
    ) -> Option<&ResolvedType> {
        self.declarations
            .case_fields(case)?
            .iter()
            .find(|item| item.id == *field)
            .map(|item| &item.ty)
            .filter(|ty| crate::recursive_variants::is_recursive(&self.declarations, ty))
    }
}
