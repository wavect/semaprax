//! Materialize requested scalar specializations through the ordinary compiler.
use crate::ast::{ParamMode, Program, Type};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedType};
use std::collections::BTreeSet;

fn refused() -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-I207",
        "invalid generic property instance request",
    )]
}

fn scalar(text: &str) -> Option<ResolvedType> {
    Some(match text {
        "i64" => ResolvedType::I64,
        "bool" => ResolvedType::Bool,
        "i32" => ResolvedType::I32,
        "u8" => ResolvedType::U8,
        "usize" => ResolvedType::Usize,
        "char" => ResolvedType::Char,
        "f32" => ResolvedType::F32,
        "f64" => ResolvedType::F64,
        _ => return None,
    })
}

fn concrete(ty: &Type, names: &[String], args: &[&str]) -> Option<String> {
    let value = match ty {
        Type::I64 => "i64",
        Type::Bool => "bool",
        Type::I32 => "i32",
        Type::U8 => "u8",
        Type::Usize => "usize",
        Type::Char => "char",
        Type::F32 => "f32",
        Type::F64 => "f64",
        Type::Named { name, arguments } if arguments.is_empty() => {
            let index = names.iter().position(|item| item == name)?;
            *args.get(index)?
        }
        _ => return None,
    };
    Some(value.to_owned())
}

pub(super) fn resolve(
    program: &Program,
    source: &str,
    requests: &[(String, String)],
) -> Result<(Program, hir::ResolvedProgram, Vec<String>), Vec<Diagnostic>> {
    let digest = crate::digest_hex::sha256_hex(source.as_bytes());
    let prefix = format!("property_instance_{}", &digest[..16]);
    if source.contains(&prefix) {
        return Err(refused());
    }
    let mut input = source.to_owned();
    let mut seen = BTreeSet::new();
    let mut wrappers = Vec::new();
    for (number, (id, vector)) in requests.iter().enumerate() {
        if !seen.insert((id, vector)) {
            return Err(refused());
        }
        let mut matches = program
            .functions
            .iter()
            .filter(|f| f.explicit_id && f.stable_id == *id);
        let function = matches.next().ok_or_else(refused)?;
        if matches.next().is_some()
            || function.type_parameters.is_empty()
            || !function.effects.is_empty()
            || function.yields.is_some()
            || function.params.iter().any(|p| p.mode != ParamMode::Value)
        {
            return Err(refused());
        }
        let args: Vec<_> = vector.split(',').collect();
        let types: Vec<_> = args
            .iter()
            .map(|arg| scalar(arg))
            .collect::<Option<_>>()
            .ok_or_else(refused)?;
        if args.len() != function.type_parameters.len() {
            return Err(refused());
        }
        let names: Vec<_> = function
            .type_parameters
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let params: Vec<_> = function
            .params
            .iter()
            .map(|p| concrete(&p.ty, &names, &args))
            .collect::<Option<_>>()
            .ok_or_else(refused)?;
        let result = concrete(&function.return_type, &names, &args).ok_or_else(refused)?;
        let wrapper = format!("{prefix}_{number}");
        let identity = format!("property.{wrapper}");
        let parameters = params
            .iter()
            .enumerate()
            .map(|(i, ty)| format!("{prefix}_arg_{i}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        let arguments = (0..params.len())
            .map(|i| format!("{prefix}_arg_{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        // Append after the original bytes, preserving every authored span.
        // Only a checked identifier and validated scalar tokens enter the call.
        input.push_str(&format!("\n@id(\"{identity}\") fn {wrapper}({parameters}) -> {result} {{ {}<{vector}>({arguments}) }}\n", function.name));
        wrappers.push((identity, id.clone(), types));
    }
    let augmented = crate::check(&input, "property-instance.spx")?;
    let resolved = hir::resolve(&augmented).map_err(|_| refused())?;
    let mut instances = Vec::new();
    for (identity, target, types) in wrappers {
        let wrapper = resolved
            .functions
            .iter()
            .find(|f| f.id.as_str() == identity)
            .ok_or_else(refused)?;
        let mut calls = Vec::new();
        hir::visit_resolved_calls(&wrapper.body, &mut |callee, instance, arguments| {
            calls.push((callee.clone(), instance.cloned(), arguments.to_vec()));
        });
        if calls.len() != 1 || calls[0].0.as_str() != target || calls[0].2 != types {
            return Err(refused());
        }
        let instance = calls[0].1.as_ref().ok_or_else(refused)?;
        if !resolved.function_instances.iter().any(|item| {
            item.id == *instance && item.template.as_str() == target && item.type_arguments == types
        }) {
            return Err(refused());
        }
        instances.push(instance.as_str().to_owned());
    }
    Ok((augmented, resolved, instances))
}
