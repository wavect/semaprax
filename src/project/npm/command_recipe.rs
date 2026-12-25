//! Preserve generic declarations in the source recipe. Re-resolution derives
//! instances in call order, including ones shared by several command modules.
use super::{package_error, quote_source, render_recipe_expr, Diagnostic};
use crate::hir::{FunctionInstanceId, OwnershipMode, ResolvedProgram, ResolvedType};
use std::collections::BTreeMap;

pub(super) fn recipe_type(ty: &crate::hir::ResolvedType) -> Result<String, Diagnostic> {
    match ty {
        crate::hir::ResolvedType::TypeParameter { index, .. } => Ok(format!("P{index}")),
        crate::hir::ResolvedType::I64 => Ok("i64".to_owned()),
        crate::hir::ResolvedType::Bool => Ok("bool".to_owned()),
        crate::hir::ResolvedType::U8 => Ok("u8".to_owned()),
        crate::hir::ResolvedType::Usize => Ok("usize".to_owned()),
        crate::hir::ResolvedType::Str => Ok("str".to_owned()),
        crate::hir::ResolvedType::SliceU8 => Ok("Slice<u8>".to_owned()),
        crate::hir::ResolvedType::Bytes => Ok("Bytes".to_owned()),
        crate::hir::ResolvedType::ArrayU8(length) => Ok(format!("[u8; {length}]")),
        crate::hir::ResolvedType::Nominal {
            declaration,
            arguments,
        } if declaration.as_str() == crate::prelude::OPTION_ID && arguments.len() == 1 => {
            Ok(format!("Option<{}>", recipe_type(&arguments[0])?))
        }
        crate::hir::ResolvedType::Nominal {
            declaration,
            arguments,
        } if declaration.as_str() == crate::prelude::RESULT_ID && arguments.len() == 2 => {
            Ok(format!(
                "Result<{}, {}>",
                recipe_type(&arguments[0])?,
                recipe_type(&arguments[1])?
            ))
        }
        _ => Err(package_error("npm semantic recipe type is unsupported")),
    }
}

pub(super) fn application(
    name: String,
    arguments: &[ResolvedType],
    instance: Option<&FunctionInstanceId>,
) -> Result<String, Diagnostic> {
    if arguments.is_empty() {
        return if instance.is_none() {
            Ok(name)
        } else {
            Err(package_error(
                "npm semantic recipe instance lacks type arguments",
            ))
        };
    }
    let types = arguments
        .iter()
        .map(recipe_type)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("{name}<{}>", types.join(", ")))
}

pub(super) fn templates<'a>(
    program: &'a ResolvedProgram,
    names: &mut BTreeMap<&'a str, String>,
    output: &mut String,
) -> Result<(), Diagnostic> {
    for (index, template) in program.function_templates.iter().enumerate() {
        if names
            .insert(template.id.as_str(), format!("g{index}"))
            .is_some()
        {
            return Err(package_error(
                "npm semantic recipe duplicates a function identity",
            ));
        }
    }
    for template in &program.function_templates {
        if !template.effects.is_empty()
            || !template.requires.is_empty()
            || !template.ensures.is_empty()
        {
            return Err(package_error(
                "npm command templates require pure contract-free functions",
            ));
        }
        let types = template
            .type_parameters
            .iter()
            .map(|ty| format!("P{}", ty.index))
            .collect::<Vec<_>>()
            .join(", ");
        let mut values = BTreeMap::new();
        let mut params = Vec::new();
        for (index, param) in template.params.iter().enumerate() {
            let mode = match param.ownership {
                OwnershipMode::Value => "",
                OwnershipMode::Borrow => "borrow ",
                OwnershipMode::Own => "own ",
                OwnershipMode::Shared => {
                    return Err(package_error(
                        "npm semantic recipe parameter ownership is unsupported",
                    ))
                }
            };
            let name = format!("p{index}");
            params.push(format!("{name}: {mode}{}", recipe_type(&param.ty)?));
            values.insert(param.id.as_str().to_owned(), name);
        }
        let body = render_recipe_expr(&template.body, names, &mut values, &mut 0)?;
        output.push_str(&format!(
            "@id({})\nfn {}<{types}>({}) -> {}\n{body}\n\n",
            quote_source(template.id.as_str()),
            names[template.id.as_str()],
            params.join(", "),
            recipe_type(&template.return_type)?
        ));
        if output.len() > 1024 * 1024 {
            return Err(package_error("npm semantic recipe exceeds its byte limit"));
        }
    }
    Ok(())
}
