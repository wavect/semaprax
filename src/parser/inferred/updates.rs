//! `a with { balance: a.balance - n }` on a record that owns data (#3054).
//!
//! ```text
//! { let _if1 = a.balance - n; a with { balance: _if1 } }
//! ```
//!
//! `with` takes `a` before it reads the fields, so a field that reads `a` was
//! refused (`SPX-O101`). The fields are read first, in their order. A record
//! of scalars is copied and stays as written.

use std::collections::BTreeSet;

use crate::ast::{Expr, ExprKind, Program, Type, TypeDeclarationKind};

use super::{settled, take, Pass};

/// The records and classes of the file without type parameters that own data.
pub(super) fn owning_records(program: &Program) -> BTreeSet<String> {
    fn owns(ty: &Type, known: &BTreeSet<String>) -> bool {
        match ty {
            Type::String | Type::Bytes | Type::StringMap => true,
            Type::Named { name, arguments } => {
                known.contains(name)
                    || matches!(name.as_str(), "Vec" | "Map" | "Set" | "Box")
                    || arguments.iter().any(|ty| owns(ty, known))
            }
            _ => false,
        }
    }
    let mut known = BTreeSet::new();
    loop {
        let before = known.len();
        for declaration in &program.types {
            let (TypeDeclarationKind::Record { fields }
            | TypeDeclarationKind::Class { fields, .. }) = &declaration.kind
            else {
                continue;
            };
            if declaration.type_parameters.is_empty()
                && fields.iter().any(|field| owns(&field.ty, &known))
            {
                known.insert(declaration.name.clone());
            }
        }
        if known.len() == before {
            return known;
        }
    }
}

fn reads(value: &Expr, name: &str) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        found |= matches!(&node.kind, ExprKind::Var(read) if read == name);
    });
    found
}

impl Pass<'_> {
    pub(super) fn updated_reads(&mut self, value: &mut Expr) {
        let ExprKind::UpdateRecord { base, fields } = &mut value.kind else {
            return;
        };
        let ExprKind::Var(name) = &base.kind else {
            return;
        };
        let owning = match self.certain(base) {
            Some(Type::Named { name, .. }) => self.owning.contains(&name),
            _ => false,
        };
        let Some(last) = fields.iter().rposition(|field| reads(&field.value, name)) else {
            return;
        };
        if !owning || !self.scope.body {
            return;
        }
        let mut statements = Vec::new();
        for field in &mut fields[..=last] {
            if !settled(&field.value) || reads(&field.value, name) {
                field.value = self.parser.bind(take(&mut field.value), &mut statements);
            }
        }
        let span = value.span;
        *value = Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(take(value)),
            },
            span,
        };
    }
}
