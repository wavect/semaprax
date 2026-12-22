//! Read a single canonical module on stdin. Never write the original file.
//! Distribute a restricted record constructor over mutually exclusive arms.
//! Only reads of Copy inputs, literal values and total comparisons can repeat.
use semaprax::ast::{
    BinaryOp as Op, Expr, ExprKind as E, MatchMode, ParamMode, Type, TypeDeclarationKind as Kind,
};
use semaprax::{check, format, graph, hir, parse, verify};
use std::io::{self, Read};

fn scalar(ty: &Type) -> bool {
    matches!(ty, Type::Bool | Type::I64)
}

fn named(ty: &Type) -> Option<&str> {
    match ty {
        Type::Named { name, arguments } if arguments.is_empty() => Some(name),
        _ => None,
    }
}

fn leaf(expr: &Expr) -> bool {
    matches!(expr.kind, E::Var(_) | E::Bool(_) | E::Int(_))
}

fn total(expr: &Expr) -> bool {
    leaf(expr)
        || matches!(&expr.kind, E::Binary {
        op: Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge, left, right
    } if leaf(left) && leaf(right))
}

fn convert(source: &str, id: &str) -> Option<String> {
    let path = "input.spx";
    let mut program = parse(source, path).ok()?;
    // Refuse to drop comments or normalize unrelated source.
    if format::canonical(&program) != source {
        return None;
    }
    // The compiler now admits this profile directly. Only project a
    // verified input and continue to validate the candidate independently.
    if !verify::verify(&program).is_empty() {
        return None;
    }
    hir::validate(&hir::resolve(&program).ok()?).ok()?;
    let function = program
        .functions
        .iter_mut()
        .find(|f| f.stable_id == id && f.explicit_id)?;
    if !function.type_parameters.is_empty()
        || !function.effects.is_empty()
        || function.yields.is_some()
        || function.follows.is_some()
        || !function.requires.is_empty()
        || !function.ensures.is_empty()
        || function.params.iter().any(|p| p.mode != ParamMode::Value)
    {
        return None;
    }
    let declaration = |name: &str| {
        program.types.iter().find(|d| {
            d.name == name
                && d.explicit_id
                && d.type_parameters.is_empty()
                && d.invariants().is_empty()
        })
    };
    let record = named(&function.return_type)?;
    let Kind::Record { fields } = &declaration(record)?.kind else {
        return None;
    };
    if !(1..=8).contains(&fields.len()) || fields.iter().any(|f| !f.explicit_id || !scalar(&f.ty)) {
        return None;
    }
    let E::Block { statements, tail } = &mut function.body.kind else {
        return None;
    };
    let E::Match {
        mode: MatchMode::Value,
        scrutinee,
        arms,
    } = &tail.kind
    else {
        return None;
    };
    let E::Var(input) = &scrutinee.kind else {
        return None;
    };
    let param = function.params.iter().find(|p| p.name == *input)?;
    let Kind::Variant { cases } = &declaration(named(&param.ty)?)?.kind else {
        return None;
    };
    if !statements.is_empty()
        || function
            .params
            .iter()
            .any(|p| p.name != *input && !scalar(&p.ty))
        || !(2..=8).contains(&cases.len())
        || cases
            .iter()
            .any(|c| !c.explicit_id || c.fields.iter().any(|f| !f.explicit_id || !scalar(&f.ty)))
        || !(2..=8).contains(&arms.len())
    {
        return None;
    }
    for arm in arms {
        if arm.guard.as_deref().is_some_and(|g| !total(g)) {
            return None;
        }
        let E::ConstructRecord {
            type_name,
            type_arguments,
            fields: values,
            ..
        } = &arm.value.kind
        else {
            return None;
        };
        if type_name != record
            || !type_arguments.is_empty()
            || values.len() != fields.len()
            || values
                .iter()
                .zip(fields)
                .any(|(v, f)| v.name != f.name || !leaf(&v.value))
        {
            return None;
        }
    }
    let mut constructor = arms.first()?.value.clone();
    let E::ConstructRecord { fields, .. } = &mut constructor.kind else {
        return None;
    };
    for (index, field) in fields.iter_mut().enumerate() {
        let mut projection = tail.as_ref().clone();
        let E::Match { arms, .. } = &mut projection.kind else {
            return None;
        };
        for arm in arms {
            let E::ConstructRecord { fields, .. } = &arm.value.kind else {
                return None;
            };
            arm.value = fields.get(index)?.value.clone();
        }
        field.value = projection;
    }
    **tail = constructor;
    let output = format::canonical(&program);
    let checked = check(&output, path).ok()?;
    if format::canonical(&checked) != output {
        return None;
    }
    hir::validate(&hir::resolve(&checked).ok()?).ok()?;
    graph::to_json(&checked).ok()?;
    Some(output)
}

fn run() -> Option<String> {
    let mut args = std::env::args_os().skip(1);
    let id = args.next()?.into_string().ok()?;
    let mut source = String::new();
    io::stdin().take(65537).read_to_string(&mut source).ok()?;
    if source.len() > 65536 || args.next().is_some() {
        return None;
    }
    convert(&source, &id)
}

fn main() {
    match run() {
        Some(output) => print!("{output}"),
        None => {
            eprintln!("record-match: unsupported input");
            std::process::exit(2);
        }
    }
}
