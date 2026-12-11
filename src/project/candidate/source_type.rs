//! Reconstruct checked candidate signature types using the operation's source bindings and budget.
use crate::ast::{Program, Type};
use crate::hir::{DeclarationId, ResolvedType};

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
    prelude_id: fn(&str) -> Option<&'static str>,
) -> Result<ResolvedType, Error> {
    *work = work.checked_add(1).ok_or(Error::WorkOverflow)?;
    if *work > max_work || depth > 64 {
        return Err(Error::WorkBound);
    }
    let child =
        |ty: &Type, work: &mut usize| resolve(program, ty, work, depth + 1, max_work, prelude_id);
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
            let id = super::unique_nominal_id(program, name, prelude_id(name))
                .ok_or(Error::NominalBinding)?;
            let declaration = DeclarationId::new(id);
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
