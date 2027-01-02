//! Diagnostic construction for source verification, plus the shared
//! predicates that decide whether an identifier or scalar type is admitted.

use super::binding::{Availability, Binding, CheckedValue};
use super::iterative::check_expr_with_signature_cell;
use super::type_table::{effective_record_fields, TypeTable};
use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Function, ParamMode, Span, Type};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) fn reject_native_unit_value(
    program: &dyn ProgramSource,
    expression: &Expr,
    value: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.native_unit && !matches!(expression.kind, ExprKind::Var(_)) {
        diagnostics.push(error(
            program,
            "SPX-B107",
            "Native Rust Interop declaration set is unsupported: scalar value signature required",
            expression.span,
        ));
    }
}

/// `if let` is a `match`, so the help names the plain `if` that builds the value.
pub(super) const AGGREGATE_MATCH_RESULT_HELP: &str = "an arm of `match` or `if let` yields a scalar, a `string`, or a Copy record or variant; take the scalars out of the arms first, `let ok = match o { Some(_) => true, None => false, };` and `let n = match o { Some(n) => n, None => 0, };`, then build the value with a plain `if ok { Ok(n) } else { Err(\"bad\") }`";

/// Source twin of `hir::collection_outcome::arm_owner_leaf`: `string`,
/// `Bytes`, a map or set, a `Vec`, a `Box` or an `Iter`. Whether the element
/// of the last three is admitted is the rule of the type itself. Beyond
/// `string` they pass only through a by-value `match` or `if let`, whose
/// scrutinee owns nothing.
fn arm_owner_leaf(ty: &Type) -> bool {
    matches!(ty, Type::String | Type::Bytes)
        || crate::map_ops::ast_collection(ty)
        || matches!(ty, Type::Named { name, arguments }
            if matches!(name.as_str(), "Vec" | "Box" | "Iter") && arguments.len() == 1)
}

pub(super) fn reject_aggregate_match_result(
    program: &dyn ProgramSource,
    expression: &Expr,
    value: &CheckedValue,
    by_value: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.mode == ParamMode::Value && crate::loop_calls::ast_copy_variant(program, &value.ty) {
        return;
    }
    if !matches!(
        value.ty,
        Type::Never
            | Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Char
            | Type::F32
            | Type::F64
            | Type::Bool
    ) && !(value.ty == Type::String || (by_value && arm_owner_leaf(&value.ty)))
    {
        diagnostics.push(
            error(
                program,
                "SPX-T258",
                "a `match` or `if let` arm yields a scalar, a `string`, `Bytes`, a map, a set, a `Vec`, a `Box`, an `Iter`, or a Copy record or variant, not a record or variant that owns other data",
                expression.span,
            )
            .with_help(AGGREGATE_MATCH_RESULT_HELP),
        );
    }
}

/// Owned String Loops v2: a `match` inside a loop condition or body admits a
/// Copy scalar scrutinee or a variant whose every payload is a Copy scalar.
/// HIR validation re-checks the same rule on resolved types.
/// A mutable traversal source is admitted for `for item in values` over a
/// `Vec` that the body never assigns. Views and `for borrow` rows freeze their
/// owner through the binding itself and keep requiring an immutable one.
pub(super) fn mutable_traversal_refusal(
    program: &dyn ProgramSource,
    binding: &Binding,
    source: &str,
    values: &Expr,
    body: &Expr,
) -> Option<Diagnostic> {
    if !binding.mutable {
        return None;
    }
    let vector = matches!(&binding.ty, Type::Named { name, .. } if name == "Vec");
    if !vector {
        return Some(
            error(
                program,
                "SPX-T284",
                "for traversal source must be an immutable Vec binding",
                values.span,
            )
            .with_help(super::hints::IMMUTABLE_TRAVERSAL_HELP),
        );
    }
    crate::loop_calls::body_assigns(body, source).then(|| {
        error(
            program,
            "SPX-T284",
            format!("for traversal source `{source}` is assigned in the loop body"),
            values.span,
        )
        .with_help(super::hints::traversal_source_changed(source))
    })
}

/// `base with { … }` repeats in a loop only for a flat Copy record: an owned
/// base would move its unchanged leaves on every iteration.
pub(super) fn reject_loop_record_update(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    expression: &Expr,
    base: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<()> {
    if effective_record_fields(types, &base.ty).is_none()
        || super::declared_type::copy_record_collection::reassignable(types, &base.ty)
    {
        return Some(());
    }
    diagnostics.push(error(
        program,
        "SPX-T252",
        format!(
            "record update in a loop body needs a record whose every field is a Copy scalar; this one updates `{}`",
            base.ty
        ),
        expression.span,
    ));
    None
}

/// A loop body may match a variant that owns a `string`
/// ([`crate::loop_calls::ast_text_variant`]): `match own` consumes it and a
/// borrowing match reads it. `SPX-O111` refuses a plain match of an owned
/// value with its rewrite.
pub(super) fn reject_loop_match_scrutinee(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    scrutinee: &Expr,
    value: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.native_unit
        || is_scalar_source_type(&value.ty)
        || crate::loop_calls::ast_text_variant(program, &value.ty)
    {
        return;
    }
    if let (Type::Named { name, arguments }, Some(cases)) =
        (&value.ty, types.variant_cases(&value.ty))
    {
        let declaration = types.declaration(name);
        if cases.iter().all(|case| {
            case.fields.iter().all(|field| {
                declaration
                    .and_then(|declaration| {
                        TypeTable::substitute_variant_type(declaration, arguments, &field.ty)
                    })
                    .is_some_and(|ty| {
                        is_scalar_source_type(&ty)
                            || super::declared_type::copy_record_collection::admitted(types, &ty)
                            || types.refers_to_node_store(&ty)
                    })
            })
        }) {
            return;
        }
    }
    diagnostics.push(error(
        program,
        "SPX-T252",
        crate::loop_calls::match_scrutinee_refusal(&value.ty.to_string()),
        scrutinee.span,
    ));
}

pub(super) fn reject_aggregate_equality(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    expression: &Expr,
    value: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if types.admits_equality(&value.ty) {
        return;
    }
    if let (Type::Named { name, .. }, Some(cases)) = (&value.ty, types.variant_cases(&value.ty)) {
        let recursive = types
            .is_recursive_variant(&value.ty)
            .then(|| super::hints::recursive::equality(name));
        let example = cases
            .iter()
            .find(|case| case.fields.is_empty())
            .map(|case| {
                format!(
                    ", e.g. `match value {{ {name}::{} {{}} => true, _ => false, }}`",
                    case.name
                )
            })
            .unwrap_or_default();
        let derive = types
            .declaration(name)
            .filter(|item| item.type_parameters.is_empty() && !item.derives_equality())
            .map(|_| format!("; or declare `variant {name} : Eq` if its payloads are Copy"))
            .unwrap_or_default();
        diagnostics.push(
            error(
                program,
                "SPX-T207",
                format!(
                    "equality on variant `{}` requires a non-generic variant whose cases all \
                     carry no payload or that derives `Eq`",
                    value.ty
                ),
                expression.span,
            )
            .with_help(
                recursive.unwrap_or_else(|| {
                    format!("test the case with `match` instead{example}{derive}")
                }),
            ),
        );
        return;
    }
    if value.ty == Type::SliceU8 {
        // No engine compares two byte slices: the interpreter stopped with
        // SPX-F105 and the native program did not compile.
        diagnostics.push(
            error(
                program,
                "SPX-T207",
                "equality on byte slices is outside the executable comparison profile",
                expression.span,
            )
            .with_help(
                "compare `byte_len` of both slices and then each byte from `byte_get`; two \
                 texts compare as `str`",
            ),
        );
        return;
    }
    if value.ty == Type::StringMap {
        // `Map<string, i64>` is its own type, not a named one, and no engine
        // compares two: the interpreter stopped with SPX-F105, the native
        // program compared addresses and the Wasm module did not compile.
        diagnostics.push(
            error(
                program,
                "SPX-T207",
                "equality on maps is outside the executable comparison profile",
                expression.span,
            )
            .with_help(
                "compare `map_len` of both maps and then each entry from `map_key_at` and \
                 `map_get_or`",
            ),
        );
        return;
    }
    if matches!(
        value.ty,
        Type::OnceFunction
            | Type::OnceFunctionI64
            | Type::OnceFunctionI64Pair
            | Type::MutFunctionI64
            | Type::Function { .. }
            | Type::Named { .. }
            | Type::ArrayU8(_)
            | Type::Bytes
    ) {
        let list = matches!(&value.ty, Type::Named { name, .. } if name == "Vec");
        let help = if list {
            "in a function body `a == b` compares two lists of i64, usize, u8, f64, bool, char or string whose types the source spells; compare any other lists by `len()` and element by element in a loop"
        } else {
            "compare the relevant scalar fields or match the aggregate case explicitly; a \
             non-generic record of Copy fields may opt in with `record Name : Eq`"
        };
        diagnostics.push(
            error(
                program,
                "SPX-T207",
                "aggregate equality is outside the executable comparison profile",
                expression.span,
            )
            .with_help(help),
        );
    }
}

/// `let mine = r;` for a borrowed record or variant that owns a text, bytes
/// or a collection. No engine but the interpreter kept such a second name: the
/// native program stopped as `SPX-B103`, and the Wasm module cleared the
/// owned fields of the caller's value, so later reads gave wrong values.
pub(super) fn reject_borrowed_aggregate_alias(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    name: &str,
    name_span: crate::ast::Span,
    value: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Type::Named { name: declared, .. } = &value.ty else {
        return;
    };
    let aggregate =
        types
            .declaration(declared)
            .is_some_and(|declaration| match &declaration.kind {
                crate::ast::TypeDeclarationKind::Variant { .. } => true,
                crate::ast::TypeDeclarationKind::Record { .. } => {
                    !declaration.stable_id.starts_with("core.")
                }
                _ => false,
            });
    if value.mode != crate::ast::ParamMode::Borrow || !aggregate || !types.needs_drop(&value.ty) {
        return;
    }
    diagnostics.push(
        error(
            program,
            "SPX-O118",
            format!(
                "`{name}` would be a second name of a borrowed `{}` that owns data",
                value.ty
            ),
            name_span,
        )
        .with_help("read the borrowed value through the name it already has"),
    );
}

#[allow(clippy::too_many_arguments)]
/// A borrowed owner bound by `let` is a second name of a named place, or of
/// the one that an `if` or a block selects. The native program has no storage
/// for a borrowed owner that a `match` selects, nor for a mutable one, and
/// stopped as `SPX-B103`.
pub(super) fn reject_unnamed_borrowed_owner(
    program: &dyn ProgramSource,
    types: &TypeTable<'_>,
    name: &str,
    name_span: Span,
    mutable: bool,
    source: &Expr,
    value: &CheckedValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.mode != ParamMode::Borrow
        || matches!(value.ty, Type::Str | Type::SliceU8)
        || !types.needs_drop(&value.ty)
    {
        return;
    }
    // A name, a field of it, or an `if` or a block that ends in one.
    let mut pending = vec![source];
    let mut named = true;
    while let Some(mut place) = pending.pop() {
        while let ExprKind::Project { base, .. } = &place.kind {
            place = base;
        }
        match &place.kind {
            ExprKind::Var(_) => {}
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => pending.extend([then_branch.as_ref(), else_branch.as_ref()]),
            ExprKind::Block { tail, .. } => pending.push(tail.as_ref()),
            _ => named = false,
        }
    }
    if named && !mutable {
        return;
    }
    let (message, help) = if named {
        (
            format!(
                "`{name}` is a mutable second name of a borrowed `{}`",
                value.ty
            ),
            "bind it with `let`; a borrowed value is read only",
        )
    } else {
        (
            format!(
                "`{name}` would name a borrowed `{}` that an expression selects",
                value.ty
            ),
            "read the borrowed value where it is selected, inside each branch, or pass the \
             choice to a function that borrows one value",
        )
    };
    diagnostics.push(error(program, "SPX-O118", message, name_span).with_help(help));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn require_bool(
    program: &dyn ProgramSource,
    function: &Function,
    contract: &Expr,
    variables: &HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
    result_type: Option<&Type>,
    diagnostics: &mut Vec<Diagnostic>,
    kind: &str,
) {
    require_bool_with_signature(
        program,
        function,
        contract,
        variables,
        functions,
        types,
        result_type,
        diagnostics,
        kind,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn require_bool_with_signature<'p>(
    program: &'p dyn ProgramSource,
    function: &'p Function,
    contract: &'p Expr,
    variables: &HashMap<String, Binding>,
    functions: &'p crate::source_verify::function_map::FunctionMap<'p>,
    types: &'p TypeTable<'p>,
    result_type: Option<&'p Type>,
    diagnostics: &mut Vec<Diagnostic>,
    kind: &str,
    signature: Option<super::declaration::SignatureOrigin<'p>>,
) {
    require_bool_with_signature_ref(
        program,
        &crate::ast::program_source::FunctionRef::ordinary(function),
        contract,
        variables,
        functions,
        types,
        result_type,
        diagnostics,
        kind,
        signature,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn require_bool_with_signature_ref<'p>(
    program: &'p dyn ProgramSource,
    function: &crate::ast::program_source::FunctionRef<'p>,
    contract: &'p Expr,
    variables: &HashMap<String, Binding>,
    functions: &'p crate::source_verify::function_map::FunctionMap<'p>,
    types: &'p TypeTable<'p>,
    result_type: Option<&'p Type>,
    diagnostics: &mut Vec<Diagnostic>,
    kind: &str,
    signature: Option<super::declaration::SignatureOrigin<'p>>,
) {
    contract.visit_calls(&mut |callee, span| {
        if variables.contains_key(callee) { return; }
        if let Some(target) = functions.get(callee) {
            if !target.payload().effects.is_empty() {
                diagnostics.push(
                    error(
                        program,
                        "SPX-C102",
                        format!(
                            "{kind} on `{}` calls effectful function `{callee}` with effects {{{}}}",
                            function.name(),
                            target.payload().effects.join(", ")
                        ),
                        span,
                    )
                    .with_help("contracts must be deterministic and effect-free"),
                );
            }
        }
    });
    let mut contract_variables = variables.clone();
    // No freshness from a body or previous clause enters this contract domain.
    for binding in contract_variables.values_mut() {
        binding.contract_local = false;
    }
    if let Some(ty) = result_type {
        // A provisional owned result is readable only in this postcondition
        // scope. It stays immutable and contract transfers still select O105.
        if ty == &function.payload().return_type
            && (matches!(ty, Type::Bytes | Type::String)
                || matches!(ty, Type::Named { name, arguments }
                if (name == "Result" && arguments.as_slice() == [Type::Bytes, Type::Bytes])
                    || (name == "Option" && arguments.as_slice() == [Type::String])))
        {
            contract_variables.insert(
                "result".to_owned(),
                Binding {
                    contract_local: false,
                    traversal_row: None,
                    ty: ty.clone(),
                    mode: ParamMode::Own,
                    availability: Availability::Available,
                    moved_places: HashMap::new(),
                    definitely_partial: HashSet::new(),
                    native_unit_discard: false,
                    mutable: false,
                    active_loans: BTreeSet::new(),
                    borrow_origin: None,
                },
            );
        }
    }
    let (contract_value, refusal_view) = match signature {
        Some(signature) => check_expr_with_signature_cell(
            program,
            function,
            contract,
            &mut contract_variables,
            functions,
            types,
            result_type,
            false,
            diagnostics,
            None,
            None,
            Some(signature),
        ),
        None => check_expr_with_signature_cell(
            program,
            function,
            contract,
            &mut contract_variables,
            functions,
            types,
            result_type,
            false,
            diagnostics,
            None,
            None,
            None,
        ),
    };
    if let Some(value) = contract_value {
        if value.native_unit {
            reject_native_unit_value(program, contract, &value, diagnostics);
        } else if value.ty != Type::Bool
            && !refusal_view.is_some_and(|view| view.declared == &Type::Bool)
        {
            diagnostics.push(error(
                program,
                "SPX-C101",
                format!("{kind} on `{}` must be bool", function.name()),
                contract.span,
            ));
        }
    }
}

pub(super) fn error(
    program: &dyn ProgramSource,
    code: &'static str,
    message: impl Into<String>,
    span: Span,
) -> Diagnostic {
    let diagnostic = Diagnostic::error(code, message, span).at_path(program.path());
    super::hints::with_authoring_repair_help(diagnostic)
}

pub(super) fn invalid_stable_id(
    program: &dyn ProgramSource,
    code: &'static str,
    subject: impl Into<String>,
    span: Span,
) -> Diagnostic {
    error(
        program,
        code,
        format!(
            "{} has an invalid stable id; persistent identities forbid NUL",
            subject.into()
        ),
        span,
    )
}

pub(super) fn reject_reserved_host_id(
    program: &dyn ProgramSource,
    stable_id: &str,
    kind: &str,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if crate::vec_ops::by_id(stable_id).is_some() || stable_id == crate::vec_field::ID {
        diagnostics.push(error(
            program,
            "SPX-S113",
            format!(
                "authored {kind} uses stable ID `{stable_id}`, which is reserved by the compiler-owned vector operations"
            ),
            span,
        ));
    } else if stable_id == crate::literal_format::ID
        || crate::string_ops::by_id(stable_id).is_some()
    {
        diagnostics.push(error(
            program,
            "SPX-S113",
            format!(
                "authored {kind} uses stable ID `{stable_id}`, which is reserved by the compiler-owned string operations"
            ),
            span,
        ));
    } else if crate::host_io_ops::by_id(stable_id).is_some()
        || crate::command_io_ops::by_id(stable_id).is_some()
    {
        diagnostics.push(error(
            program,
            "SPX-S113",
            format!(
                "authored {kind} uses stable ID `{stable_id}`, which is reserved by the compiler-owned host I/O operations"
            ),
            span,
        ));
    }
}

pub(super) fn source_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let plain = matches!(chars.next(), Some(first) if first == '_' || first.is_ascii_alphabetic())
        && chars.all(|character| character == '_' || character.is_ascii_alphanumeric());
    plain && !reserved_identifier(value)
}

pub(super) fn reserved_identifier(value: &str) -> bool {
    matches!(
        value,
        "module"
            | "vec_of"
            | "permit"
            | "resource"
            | "fn"
            | "own"
            | "borrow"
            | "shared"
            | "uses"
            | "requires"
            | "ensures"
            | "let"
            | "if"
            | "else"
            | "true"
            | "false"
            | "result"
    )
}

/// Explicit Mutation v1 admits exactly the checked Copy scalar value types.
pub(crate) fn is_scalar_source_type(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Char
            | Type::F32
            | Type::F64
            | Type::Bool
    )
}

/// A call of a native import whose arguments do not fit its signature. A
/// selected import takes that signature from the Rust API index, so without one
/// there is none to fit.
pub(super) fn native_signature(
    program: &dyn ProgramSource,
    import: &crate::ast::ImportDeclaration,
    span: Span,
) -> Diagnostic {
    if import.index_selected && import.selected_index_digest.is_none() {
        let name = &import.name;
        return error(
            program,
            "SPX-B107",
            format!("the authenticated Rust API index of `import rust selected fn {name}` is missing, so its signature is unknown"),
            span,
        )
        .with_help("plain `check`, `run` and `build` read no Rust API index; the indexed Project SDK of `semaprax-native-rust-interop` supplies it, as in `cargo run --locked --manifest-path examples/ri13-m1-regex-url/prepare/Cargo.toml`");
    }
    error(
        program,
        "SPX-B107",
        "Native Rust Interop declaration set is unsupported: scalar value signature required",
        span,
    )
}
