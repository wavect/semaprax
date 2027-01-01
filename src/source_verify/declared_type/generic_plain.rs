//! Generic functions whose signature holds only values of `T` and direct
//! values: which type arguments they take, and the check of their body for the
//! ones that no template check covers.
use super::*;
use crate::ast::program_source::{FunctionCell, FunctionRef};
use std::cell::{Cell, RefCell};

mod returned_view;

/// The resolver refuses a program with more instances.
const MAX_INSTANCES: usize = 256;

/// Every parameter and the result is `T`, `i64`, `bool` or `string`, by value.
pub(crate) fn profile(function: &Function) -> bool {
    let parameters = function
        .type_parameters
        .iter()
        .map(|parameter| parameter.name.as_str())
        .collect::<HashSet<_>>();
    !parameters.is_empty()
        && function.params.iter().all(|parameter| {
            parameter.mode == ParamMode::Value
                && generic_function_signature_slot(&parameter.ty, &parameters)
        })
        && generic_function_signature_slot(&function.return_type, &parameters)
}

/// Each extra type parameter must be independently inferable from a
/// direct parameter. Other signature profiles keep their original arities.
pub(in crate::source_verify) fn admitted_arity(function: &Function) -> bool {
    let count = function.type_parameters.len();
    (1..=2).contains(&count)
        || ((3..=crate::hir::generic_plain::MAX_PARAMETERS).contains(&count)
            && profile(function)
            && function.type_parameters.iter().all(|slot| {
                function.params.iter().any(|param| {
                    matches!(&param.ty, Type::Named { name, arguments }
                        if name == &slot.name && arguments.is_empty())
                })
            }))
}

/// Every scalar is checked with the template, unless its body has an operator
/// that some scalars lack. `string` and a declared record or variant of plain
/// data are always checked as an instance, which this call requests.
pub(in crate::source_verify) fn arguments(
    function: &Function,
    arguments: &[Type],
    types: &TypeTable<'_>,
) -> bool {
    if arguments.len() != function.type_parameters.len() {
        return false;
    }
    let scalar = crate::vec_ops::ast_element_is_admitted;
    if !arguments
        .iter()
        .all(|ty| scalar(ty) || *ty == Type::String || plain_data(ty, types))
    {
        return false;
    }
    if !arguments.iter().all(scalar) {
        types.instances.request(function, arguments);
    }
    true
}

fn plain_data(ty: &Type, types: &TypeTable<'_>) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    arguments.is_empty()
        && types.declaration(name).is_some_and(|declaration| {
            declaration.type_parameters.is_empty()
                && matches!(
                    declaration.kind,
                    TypeDeclarationKind::Record { .. } | TypeDeclarationKind::Variant { .. }
                )
        })
        && !types.contains_resource(ty)
        && !types.needs_drop(ty)
        && !types.is_recursive_variant(ty)
}

/// Instances that calls have asked for, in the order of the calls.
#[derive(Default)]
pub(in crate::source_verify) struct Instances {
    requests: RefCell<Vec<(String, Vec<Type>)>>,
    /// The body under check stands for every scalar: its calls reach nothing.
    universal: Cell<bool>,
    /// A template is valid for some scalars only, so scalar instances count.
    partial: Cell<bool>,
}

impl Instances {
    pub(in crate::source_verify) fn enter_body(&self, universal: bool) {
        self.universal.set(universal);
    }

    /// The rows of a template, one list per substitution it was checked with.
    /// An operator that some scalars lack (`a > b` for `bool`) is no error: each
    /// requested instance is checked again. `i64` and `i32` lack no arithmetic or
    /// ordering, so a row for one of them means that the operands do not have the
    /// same type (`a > 0`), and then every row stays.
    pub(in crate::source_verify) fn settle(
        &self,
        function: &Function,
        requested: bool,
        types: &TypeTable<'_>,
        mut rows: Vec<Vec<Diagnostic>>,
    ) -> Vec<Diagnostic> {
        let lacks = |rows: &Vec<Diagnostic>| {
            rows.iter()
                .any(|row| matches!(row.code, "SPX-T206" | "SPX-T208"))
        };
        if !requested
            && (profile(function) || generic_collection::profile(function))
            && rows.iter().any(lacks)
        {
            let checked = substitutions(function, None, types);
            let whole = |arguments: &Vec<Type>| {
                arguments
                    .iter()
                    .all(|ty| matches!(ty, Type::I64 | Type::I32))
            };
            if checked.len() == rows.len()
                && !checked
                    .iter()
                    .zip(&rows)
                    .any(|(arguments, rows)| whole(arguments) && lacks(rows))
            {
                self.partial.set(true);
                rows.retain(|rows| !lacks(rows));
            }
        }
        rows.into_iter().flatten().collect()
    }

    pub(in crate::source_verify) fn request(&self, function: &Function, arguments: &[Type]) {
        if self.universal.get()
            && arguments
                .iter()
                .all(crate::vec_ops::ast_element_is_admitted)
        {
            return;
        }
        let function = function.stable_id.as_str();
        let mut requests = self.requests.borrow_mut();
        if requests.len() < MAX_INSTANCES
            && !requests
                .iter()
                .any(|(id, known)| id == function && known == arguments)
        {
            requests.push((function.to_owned(), arguments.to_vec()));
        }
    }
}

/// The next body to check: every declared function, then the requested
/// instances. Checking an instance can request more. An instance is a copy of a
/// body with its own errors, so it waits until the declared ones have none.
pub(in crate::source_verify) fn next<'p>(
    declared: &'p [FunctionCell<'p>],
    at: &mut usize,
    types: &TypeTable<'_>,
    diagnostics: &[Diagnostic],
) -> Option<(&'p FunctionRef<'p>, Option<Vec<Type>>)> {
    if let Some((_, function)) = declared.get(*at) {
        *at += 1;
        return Some((function, None));
    }
    if diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == crate::diagnostic::Severity::Error)
    {
        return None;
    }
    let requests = types.instances.requests.borrow();
    // Without a partial template every scalar instance is already checked.
    let checked = |arguments: &[Type]| {
        !types.instances.partial.get()
            && arguments
                .iter()
                .all(crate::vec_ops::ast_element_is_admitted)
    };
    let (id, arguments) = loop {
        let (id, arguments) = requests.get(*at - declared.len())?;
        *at += 1;
        if !checked(arguments) {
            break (id, arguments);
        }
    };
    let (_, function) = declared
        .iter()
        .find(|(_, function)| function.payload().stable_id == *id)?;
    Some((function, Some(arguments.clone())))
}

/// The substitutions under which the body of a template is checked.
pub(in crate::source_verify) fn substitutions(
    function: &Function,
    requested: Option<&Vec<Type>>,
    types: &TypeTable<'_>,
) -> Vec<Vec<Type>> {
    if let Some(arguments) = requested {
        return vec![arguments.clone()];
    }
    let count = function.type_parameters.len();
    if count > 2 {
        // Do not skip exact scalar requests, including transitive calls from
        // narrower functions. Proof rows never become executable instances.
        types.instances.partial.set(true);
        let mut rows = vec![vec![Type::I64; count]];
        for scalar in owned_record_function_substitutions(1) {
            if scalar[0] == Type::I64 {
                continue;
            }
            for position in 0..count {
                let mut row = vec![Type::I64; count];
                row[position] = scalar[0].clone();
                rows.push(row);
            }
        }
        return rows;
    }
    if generic_result::profile(function) {
        return generic_result::substitutions(function);
    }
    let owned_record = |ty: &Type| generic_function_owned_record_slot(function, ty, types);
    if profile(function)
        || function.params.iter().any(|param| owned_record(&param.ty))
        || owned_record(&function.return_type)
        || generic_result::option_factory(function)
        || generic_result::option_match(function)
        || generic_variant::profile(function, types)
        || generic_collection::profile(function)
    {
        owned_record_function_substitutions(count)
    } else {
        scalar_function_substitutions(count)
    }
}

/// Say for which type arguments a body that is valid for scalars is refused, and
/// what a refused returned view borrows.
pub(in crate::source_verify) fn explain(
    program: &dyn ProgramSource,
    function: &FunctionRef<'_>,
    requested: Option<&Vec<Type>>,
    types: &TypeTable<'_>,
    diagnostics: &mut [Diagnostic],
) {
    returned_view::explain(function.payload(), diagnostics);
    let Some(arguments) = requested else {
        return;
    };
    let arguments = arguments
        .iter()
        .map(|ty| super::super::private_names::type_name(program, types, ty).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    for diagnostic in diagnostics {
        let reason = format!(
            "a call uses `{}<{arguments}>`, so this body has to be valid for those types",
            function.name()
        );
        diagnostic.help = Some(match diagnostic.help.take() {
            Some(help) => format!("{reason}; {help}"),
            None => reason,
        });
    }
}
