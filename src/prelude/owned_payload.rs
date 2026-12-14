//! Shared presence queries for the owned Bytes prelude profiles.
//! Each operation family supplies its function view and admitted calls.
//! Presence selects a profile and never authorizes a particular operation.
use crate::ast::{program_source::ProgramSource, Function, Type, TypeDeclarationKind};
use crate::hir::{ResolvedProgram, ResolvedType};

pub(crate) struct Container {
    name: &'static str,
    id: &'static str,
}

pub(crate) const BOX: Container = Container {
    name: "Box",
    id: super::BOX_ID,
};
pub(crate) const VEC: Container = Container {
    name: "Vec",
    id: super::VEC_ID,
};

impl Container {
    fn source_type(&self, ty: &Type) -> bool {
        let Type::Named { name, arguments } = ty else {
            return false;
        };
        (name == self.name && matches!(arguments.as_slice(), [Type::Bytes]))
            || arguments.iter().any(|arg| self.source_type(arg))
    }

    pub(crate) fn source<'a, I: Iterator<Item = &'a Function>>(
        &self,
        program: &'a dyn ProgramSource,
        functions: impl FnOnce() -> I,
        operation: impl Fn(&str) -> bool,
    ) -> bool {
        if program
            .types()
            .iter()
            .any(|ty| ty.name == self.name && ty.stable_id != self.id)
        {
            return false;
        }
        functions().any(|function| {
            function
                .params
                .iter()
                .any(|param| self.source_type(&param.ty))
                || self.source_type(&function.return_type)
                || function
                    .requires
                    .iter()
                    .chain(std::iter::once(&function.body))
                    .chain(&function.ensures)
                    .any(|root| {
                        let mut found = false;
                        root.visit_call_instances(&mut |name, arguments, _| {
                            found |= operation(name) && matches!(arguments, [Type::Bytes]);
                        });
                        found
                    })
        }) || program.types().iter().any(|ty| match &ty.kind {
            TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. } => {
                fields.iter().any(|field| self.source_type(&field.ty))
            }
            TypeDeclarationKind::Variant { cases } => cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| self.source_type(&field.ty)),
            TypeDeclarationKind::Resource { .. } => false,
        })
    }

    pub(crate) fn resolved_type(&self, ty: &ResolvedType) -> bool {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return false;
        };
        (declaration.as_str() == self.id && matches!(arguments.as_slice(), [ResolvedType::Bytes]))
            || arguments.iter().any(|arg| self.resolved_type(arg))
    }

    pub(crate) fn resolved_functions(
        &self,
        program: &ResolvedProgram,
        operation: impl Fn(&str) -> bool,
    ) -> bool {
        program
            .functions
            .iter()
            .chain(
                program
                    .function_instances
                    .iter()
                    .map(|instance| &instance.function),
            )
            .any(|function| {
                function
                    .params
                    .iter()
                    .any(|param| self.resolved_type(&param.ty))
                    || self.resolved_type(&function.return_type)
                    || std::iter::once(&function.body)
                        .chain(&function.requires)
                        .chain(&function.ensures)
                        .any(|root| {
                            let mut found = false;
                            crate::hir::visit_resolved_calls(
                                root,
                                &mut |callee, instance, arguments| {
                                    found |= instance.is_none()
                                        && operation(callee.as_str())
                                        && matches!(arguments, [ResolvedType::Bytes]);
                                },
                            );
                            found
                        })
            })
    }
}

#[test]
fn nested_payloads_and_shadowing_select_only_the_matching_container() {
    fn selection(field: &str, declaration: &str) -> (bool, bool) {
        let source = format!(
            r#"module container.probe;
{declaration}
@id("holder") record Holder {{ @id("value") value: {field}, }}
@id("main") fn main() -> i64 {{ 0 }}"#
        );
        let ast = crate::parse(&source, "container.spx").unwrap();
        (
            crate::box_ops::program_uses_owned_payload(&ast),
            crate::vec_ops::program_uses_owned_payload(&ast),
        )
    }
    assert_eq!(selection("Vec<Box<Bytes>>", ""), (true, false));
    assert_eq!(selection("Box<Vec<Bytes>>", ""), (false, true));
    assert_eq!(selection("Vec<Box<i64>>", ""), (false, false));
    let shadow = r#"@id("user.box") record Box<T> { @id("item") item:T, }"#;
    assert_eq!(selection("Box<Bytes>", shadow), (false, false));
    assert_eq!(selection("Box<Vec<Bytes>>", shadow), (false, true));
}
