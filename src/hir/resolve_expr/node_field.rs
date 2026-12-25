//! Which payload field of a constructor refers to a node or to a text of the
//! node store (`recursive_variants`).
use super::*;

impl Resolver<'_, '_> {
    /// The type of this case field, where it refers to a node or a text.
    pub(in crate::hir) fn referring_field(
        &self,
        case: &DeclarationId,
        field: &DeclarationId,
    ) -> Option<&ResolvedType> {
        self.declarations
            .case_fields(case)?
            .iter()
            .find(|item| item.id == *field)
            .map(|item| &item.ty)
            .filter(|ty| crate::recursive_variants::refers(&self.declarations, ty))
    }

    /// Whether the constructor copies the value of this field into the store,
    /// so that the authored value is the argument of a call. Only a name that
    /// is a `str` gives a field without a copy: the text of another node.
    pub(in crate::hir) fn stores_a_copy<'b>(
        &self,
        case: &DeclarationId,
        field: &DeclarationId,
        value: &Expr,
        known: impl Fn(&str) -> Option<&'b ResolvedType>,
    ) -> bool {
        self.referring_field(case, field).is_some_and(|ty| {
            *ty != ResolvedType::Str
                || !matches!(&value.kind, ExprKind::Var(name)
                    if known(name) == Some(&ResolvedType::Str))
        })
    }
}
