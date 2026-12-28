//! Source-side bounded collection signatures; HIR authenticates nominal identity.
use super::*;

fn parameter(function: &Function, index: usize) -> Option<&str> {
    function
        .type_parameters
        .get(index)
        .map(|parameter| parameter.name.as_str())
}

fn direct_parameter(ty: &Type, parameter: &str) -> bool {
    matches!(ty, Type::Named { name, arguments } if name == parameter && arguments.is_empty())
}

fn carrier(ty: &Type, carrier: &str, parameter: &str) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if name == carrier && matches!(arguments.as_slice(), [element] if direct_parameter(element, parameter)))
}

pub(in crate::source_verify) fn slot(function: &Function, ty: &Type) -> bool {
    if !(1..=2).contains(&function.type_parameters.len()) {
        return false;
    }
    ["Box", "Vec", "Iter", "IterStep"]
        .into_iter()
        .any(|carrier_name| {
            (0..function.type_parameters.len()).any(|index| {
                parameter(function, index)
                    .is_some_and(|parameter| carrier(ty, carrier_name, parameter))
            })
        })
}

/// A vector of a type parameter: the one carrier that a parameter may also
/// borrow. Each instance is checked as a function over that `borrow Vec<…>`.
fn vector(function: &Function, ty: &Type) -> bool {
    slot(function, ty) && matches!(ty, Type::Named { name, .. } if name == "Vec")
}

/// Whether a parameter passes a carrier in a mode of the profile.
pub(in crate::source_verify) fn carrier_parameter(
    function: &Function,
    param: &crate::ast::Param,
) -> bool {
    match param.mode {
        ParamMode::Own => slot(function, &param.ty),
        ParamMode::Borrow => vector(function, &param.ty),
        ParamMode::Value | ParamMode::Shared => false,
    }
}

pub(in crate::source_verify) fn callback(function: &Function, ty: &Type) -> bool {
    if !(1..=2).contains(&function.type_parameters.len()) {
        return false;
    }
    let leaf = |ty: &Type| {
        function_value_scalar_type(ty)
            || (0..function.type_parameters.len()).any(|index| {
                parameter(function, index).is_some_and(|parameter| direct_parameter(ty, parameter))
            })
    };
    matches!(ty, Type::Function { parameters, result }
        if parameters.len() <= 8 && parameters.iter().all(leaf) && leaf(result))
}

fn bounded_profile(function: &Function) -> bool {
    if !(1..=2).contains(&function.type_parameters.len()) {
        return false;
    }
    let copy = |ty: &Type| {
        crate::vec_ops::ast_element_is_admitted(ty)
            || (0..function.type_parameters.len()).any(|index| {
                parameter(function, index).is_some_and(|parameter| direct_parameter(ty, parameter))
            })
    };
    let mut uses = slot(function, &function.return_type)
        || function
            .params
            .iter()
            .any(|parameter| slot(function, &parameter.ty));
    function.body.visit_calls(&mut |name, _| {
        uses |= crate::box_ops::by_name(name).is_some()
            || crate::vec_ops::by_name(name).is_some()
            || crate::iterator_ops::by_name(name).is_some();
    });
    uses && (slot(function, &function.return_type) || copy(&function.return_type))
        && function.params.iter().all(|parameter| {
            carrier_parameter(function, parameter)
                || ((copy(&parameter.ty) || callback(function, &parameter.ty))
                    && parameter.mode == ParamMode::Value)
        })
}

pub(crate) fn profile(function: &Function) -> bool {
    bounded_profile(function)
}

/// Whether the body may use vectors, boxes and iterators of `T`: always beside
/// the carriers of [`profile`], and in a function that passes an owned record,
/// variant or `Result` on when `T` is a scalar there. In a relay of
/// `Result<Bytes, T>` it may be `Bytes`.
pub(crate) fn body_takes_collections(program: &dyn ProgramSource, function: &Function) -> bool {
    if profile(function) {
        return true;
    }
    if !(1..=2).contains(&function.type_parameters.len())
        || !function
            .params
            .iter()
            .any(|param| param.mode == ParamMode::Own)
    {
        return false;
    }
    if generic_result::profile(function) {
        return generic_result::copy_success(function);
    }
    let types = TypeTable::new(program);
    let record = |ty: &Type| generic_function_owned_record_slot(function, ty, &types);
    generic_variant::profile(function, &types)
        || (record(&function.return_type)
            && function
                .params
                .iter()
                .all(|param| param.mode != ParamMode::Own || record(&param.ty)))
}

/// A helper whose signature keeps T inside a vector. Other collection
/// signatures (including callbacks and direct element results) stay scalar.
pub(crate) fn vector_signature(function: &Function) -> bool {
    function.type_parameters.len() == 1
        && !function.params.is_empty()
        && function
            .params
            .iter()
            .all(|param| vector(function, &param.ty))
        && (vector(function, &function.return_type)
            || crate::vec_ops::ast_element_is_admitted(&function.return_type))
}

pub(in crate::source_verify) fn arguments(
    function: &Function,
    arguments: &[Type],
    types: &TypeTable<'_>,
) -> bool {
    if !profile(function) || arguments.len() != function.type_parameters.len() {
        return false;
    }
    if arguments
        .iter()
        .all(crate::vec_ops::ast_element_is_admitted)
    {
        return true;
    }
    // Ask for a concrete body check as well as the eight scalar checks.
    vector_signature(function)
        && matches!(arguments, [ty] if *ty == Type::String || copy_record_collection::element(types, ty))
        && generic_plain::arguments(function, arguments, types)
}
