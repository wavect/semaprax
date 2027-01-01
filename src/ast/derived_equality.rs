use super::{Type, TypeDeclaration, TypeDeclarationKind};

impl TypeDeclaration {
    /// The parent that a class names; never the `: Eq` of a record or variant.
    pub fn class_parent(&self) -> Option<&Type> {
        self.extends.as_ref().filter(|_| !self.derives_equality())
    }

    /// Whether a record or variant opts in to `==` and `!=` with `: Eq`.
    pub fn derives_equality(&self) -> bool {
        matches!(
            self.kind,
            TypeDeclarationKind::Record { .. } | TypeDeclarationKind::Variant { .. }
        ) && matches!(&self.extends, Some(Type::Named { name, arguments })
            if name == "Eq" && arguments.is_empty())
    }
}
