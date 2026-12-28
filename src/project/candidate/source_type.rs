//! Reconstruct checked candidate signature types using the operation's source bindings and budget.
use crate::ast::{Program, Type};
use crate::hir::{CompilerDeclaration as Id, DeclarationId, ResolvedType};

pub(super) enum Error {
    WorkOverflow,
    WorkBound,
    Never,
    InventoryOverflow,
    InventoryBound,
    NominalBinding,
}

pub(super) fn resolve(
    program: &Program,
    source: &Type,
    work: &mut usize,
    depth: usize,
    max_work: usize,
    prelude: Prelude,
) -> Result<ResolvedType, Error> {
    *work = work.checked_add(1).ok_or(Error::WorkOverflow)?;
    if *work > max_work || depth > 64 {
        return Err(Error::WorkBound);
    }
    let child =
        |ty: &Type, work: &mut usize| resolve(program, ty, work, depth + 1, max_work, prelude);
    Ok(match source {
        Type::Never => return Err(Error::Never),
        Type::Function { parameters, result } => ResolvedType::Function {
            parameters: parameters
                .iter()
                .map(|ty| child(ty, work))
                .collect::<Result<_, _>>()?,
            result: Box::new(child(result, work)?),
        },
        Type::I64 => ResolvedType::I64,
        Type::U32 => ResolvedType::U32,
        Type::I32 => ResolvedType::I32,
        Type::Char => ResolvedType::Char,
        Type::U8 => ResolvedType::U8,
        Type::Usize => ResolvedType::Usize,
        Type::ArrayU8(length) => ResolvedType::ArrayU8(*length),
        Type::F32 => ResolvedType::F32,
        Type::F64 => ResolvedType::F64,
        Type::Bool => ResolvedType::Bool,
        Type::String => ResolvedType::String,
        Type::OnceFunction => ResolvedType::OnceFunction,
        Type::OnceFunctionI64 => ResolvedType::OnceFunctionI64,
        Type::OnceFunctionI64Pair => ResolvedType::OnceFunctionI64Pair,
        Type::MutFunctionI64 => ResolvedType::MutFunctionI64,
        Type::Bytes => ResolvedType::Bytes,
        Type::Str => ResolvedType::Str,
        Type::SliceU8 => ResolvedType::SliceU8,
        Type::StringMap => ResolvedType::StringMap,
        Type::Named { name, arguments } => {
            *work = work
                .checked_add(program.types.len() + program.module_uses.len())
                .ok_or(Error::InventoryOverflow)?;
            if *work > max_work {
                return Err(Error::InventoryBound);
            }
            let declaration = nominal(program, name, prelude)
                .ok_or(Error::NominalBinding)?
                .into_id();
            let mut resolved = Vec::with_capacity(arguments.len());
            for argument in arguments {
                resolved.push(child(argument, work)?);
            }
            ResolvedType::Nominal {
                declaration,
                arguments: resolved,
            }
        }
    })
}

#[derive(Clone, Copy)]
pub(super) enum Prelude {
    OptionResult,
    Interface,
}

/// A local declaration and imports can agree on the same identity. A source
/// binding always keeps its dynamic backing, even if a prelude ID agrees.
pub(super) fn nominal<'a>(
    program: &'a Program,
    name: &str,
    profile: Prelude,
) -> Option<Binding<'a>> {
    let prelude = match profile {
        Prelude::OptionResult => match name {
            "Option" => Some(crate::prelude::OPTION_ID),
            "Result" => Some(crate::prelude::RESULT_ID),
            _ => None,
        },
        Prelude::Interface => crate::prelude::declarations()
            .iter()
            .find(|ty| ty.name == name)
            .map(|ty| ty.stable_id.as_str()),
    };
    let locals = program
        .types
        .iter()
        .filter(|ty| ty.name == name)
        .map(|ty| ty.stable_id.as_str());
    let imports = program
        .module_uses
        .iter()
        .filter(|binding| binding.kind == crate::ast::ModuleUseKind::Type && binding.alias == name)
        .map(|binding| binding.persistent_id.as_str());
    let mut sources = locals.chain(imports);
    if let Some(first) = sources.next() {
        return sources
            .chain(prelude)
            .all(|id| id == first)
            .then_some(Binding::Source(first));
    }

    prelude.map(Binding::Prelude)
}

/// Field places validate all nested arguments before copying a source ID.
pub(super) enum Binding<'a> {
    Source(&'a str),
    Prelude(&'static str),
}

impl Binding<'_> {
    pub(super) fn into_id(self) -> DeclarationId {
        let text = match self {
            Self::Source(id) => id,
            Self::Prelude(id) => {
                let tags = [
                    Id::Option,
                    Id::Result,
                    Id::Vec,
                    Id::Box,
                    Id::Iter,
                    Id::IterStep,
                    Id::List,
                    Id::ListStep,
                    Id::StdinReader,
                    Id::Map,
                    Id::Set,
                ];
                if let Some(tag) = tags.into_iter().find(|tag| tag.text() == id) {
                    return DeclarationId::compiler(tag);
                }
                id
            }
        };
        // This infallible reconstruction counts work, not backing bytes.
        // Authored IDs stay dynamic even when they spell a prelude identity.
        DeclarationId::new_unfunded_borrowed(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{ModuleUse, ModuleUseKind, Span};

    fn example() -> Program {
        crate::parse("module example; fn main() -> i64 { 0 }", "example.spx").unwrap()
    }

    #[test]
    fn prelude_profiles_select_only_their_own_static_bindings() {
        let program = example();
        for ty in crate::prelude::declarations() {
            let id = nominal(&program, &ty.name, Prelude::Interface)
                .unwrap()
                .into_id();
            assert_eq!(id.as_str(), ty.stable_id);
            assert!(id.is_compiler_static());
            let narrow = nominal(&program, &ty.name, Prelude::OptionResult).map(Binding::into_id);
            if matches!(ty.name.as_str(), "Option" | "Result") {
                assert!(narrow.as_ref().unwrap().is_compiler_static());
                assert_eq!(narrow, Some(id));
            } else {
                assert!(narrow.is_none());
            }
        }
    }

    #[test]
    fn agreeing_imports_remain_dynamic_and_conflicts_fail_closed() {
        let mut program = example();
        let binding = ModuleUse {
            kind: ModuleUseKind::Type,
            persistent_id: crate::prelude::OPTION_ID.into(),
            target_module: "other".into(),
            alias: "Option".into(),
            span: Span::default(),
        };
        program.module_uses = vec![binding.clone(), binding];
        for profile in [Prelude::OptionResult, Prelude::Interface] {
            let id = nominal(&program, "Option", profile).unwrap().into_id();
            assert_eq!(id.as_str(), crate::prelude::OPTION_ID);
            assert!(!id.is_compiler_static());
        }
        program.module_uses[1].persistent_id = "different".into();
        assert!(nominal(&program, "Option", Prelude::Interface).is_none());
        program.module_uses.remove(0);
        assert!(nominal(&program, "Option", Prelude::OptionResult).is_none());
    }

    #[test]
    fn dynamic_bindings_allocate_only_the_shared_text_and_release_it_once() {
        use crate::bounded_output::with_limit_usage;
        use crate::test_allocation_observer::measure;

        for binding in [
            Binding::Source(""),
            Binding::Source("app.record"),
            Binding::Source("λ.函数.main"),
            Binding::Source("id\0suffix"),
            Binding::Source(crate::prelude::OPTION_ID),
            Binding::Prelude("future.prelude"),
        ] {
            let text = match &binding {
                Binding::Source(id) | Binding::Prelude(id) => *id,
            };
            let expected = DeclarationId::new(text);
            let backing = DeclarationId::shared_backing_bytes(text.len()).unwrap();
            let (((), observed), overflow, used) = with_limit_usage(0, || {
                measure(|| {
                    let id = binding.into_id();
                    assert_eq!(id, expected);
                    assert!(!id.is_compiler_static());
                    let retained = id.clone();
                    drop(id);
                    assert_eq!(retained.as_str(), text);
                })
            });
            assert!(!overflow && !observed.invalid);
            assert_eq!(used, 0);
            assert_eq!((observed.allocations, observed.reallocations), (1, 0));
            assert_eq!((observed.allocated, observed.highwater), (backing, backing));
            assert_eq!((observed.freed, observed.live), (backing, 0));
        }
    }
}
