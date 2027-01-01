//! Bounded non-executable import prototype defaults and their preflight costs.
use super::super::{
    active_builder_limit, graph_error, limit_error, reserve_builder_structure, resolve_type_id,
    AuthoredDeclaration,
};
use super::{checked_builder_sum, ExpandedDefaultCost, StructuralCost};
use crate::ast::{
    Expr, ExprKind, FieldInitializer, ModuleUseKind, Program, Span, Type, TypeDeclaration,
    TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;
use std::collections::{BTreeMap, BTreeSet};

#[allow(clippy::too_many_arguments)]
pub(super) fn default_expr_expanded_cost(
    ty: &Type,
    module: &str,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    memo: &mut [BTreeMap<String, ExpandedDefaultCost>; 2],
    visiting: &mut BTreeSet<String>,
    allow_owned: bool,
) -> Result<ExpandedDefaultCost, Vec<Diagnostic>> {
    default_expr_expanded_cost_with_layout(
        ty,
        module,
        caller,
        authored,
        programs,
        memo,
        visiting,
        allow_owned,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn default_expr_expanded_cost_with_layout(
    ty: &Type,
    module: &str,
    caller: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    memo: &mut [BTreeMap<String, ExpandedDefaultCost>; 2],
    visiting: &mut BTreeSet<String>,
    allow_owned: bool,
    layout: Option<&super::private_layout::LayoutClosure<'_>>,
) -> Result<ExpandedDefaultCost, Vec<Diagnostic>> {
    match ty {
        Type::Never => Err(vec![graph_error(
            "SPX-G172",
            "compiler-only completion marker has no default value",
        )]),
        ty if allow_owned
            && super::type_rewrite::vector_element_with_layout(
                ty, module, caller, programs, layout,
            )
            .is_some() =>
        {
            let mut rewritten = ty.clone();
            super::type_rewrite::rewrite_with_layout(
                &mut rewritten,
                module,
                caller,
                programs,
                layout,
            )?;
            let Type::Named { arguments, .. } = rewritten else {
                unreachable!()
            };
            let [element] = arguments.as_slice() else {
                unreachable!()
            };
            let mut cost = StructuralCost::structure(2 * std::mem::size_of::<Expr>());
            cost.string(crate::vec_ops::WITH_CAPACITY_NAME)?;
            super::declaration_cost::ast_type_cost(element, &mut cost)?;
            Ok(ExpandedDefaultCost {
                bytes: cost.total,
                string_bytes: cost.string_bytes,
                identity_slots: checked_builder_sum(
                    9,
                    super::identity_slots::ast_type_identity_slots(element)?,
                )?,
                identity_carriers: 6,
            })
        }
        ty if allow_owned && crate::map_ops::ast_collection(ty) => {
            let (name, arguments) = collection_constructor(ty);
            Ok(ExpandedDefaultCost {
                bytes: 2 * std::mem::size_of::<Expr>()
                    + name.len()
                    + std::mem::size_of_val(arguments),
                string_bytes: name.len(),
                identity_slots: 9 + arguments.len(),
                identity_carriers: 6,
            })
        }
        ty if outcome_has_default(ty, allow_owned) => copy_outcome_cost(ty),
        Type::I64
        | Type::I32
        | Type::Char
        | Type::U8
        | Type::Usize
        | Type::F32
        | Type::F64
        | Type::Bool
        | Type::String
        | Type::Str => Ok(ExpandedDefaultCost {
            bytes: std::mem::size_of::<Expr>(),
            string_bytes: 0,
            identity_slots: 0,
            identity_carriers: 3,
        }),
        Type::SliceU8 | Type::StringMap => Err(vec![graph_error(
            "SPX-G173",
            "borrowed `Slice<u8>` has no synthesizable workspace default",
        )]),
        Type::Bytes if allow_owned => Ok(ExpandedDefaultCost {
            bytes: 2 * std::mem::size_of::<Expr>() + crate::byte_ops::ZEROED_NAME.len(),
            string_bytes: crate::byte_ops::ZEROED_NAME.len(),
            identity_slots: 7,
            identity_carriers: 6,
        }),
        Type::U32 => Err(vec![graph_error(
            "SPX-G173",
            "u32 has no synthesizable workspace default",
        )]),
        Type::ArrayU8(_)
        | Type::Bytes
        | Type::OnceFunction
        | Type::OnceFunctionI64
        | Type::OnceFunctionI64Pair
        | Type::MutFunctionI64
        | Type::Function { .. } => Err(vec![graph_error(
            "SPX-G173",
            "internal byte-data types have no synthesizable workspace default",
        )]),
        Type::Named { name, arguments } if arguments.is_empty() => {
            let target_id = resolve_type_id(module, name, programs).ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "default-expression type identity cost lookup disagrees",
                )]
            })?;
            if let Some(cost) = memo[usize::from(allow_owned)].get(&target_id) {
                return Ok(*cost);
            }
            if !visiting.insert(crate::bounded_output::budgeted_clone(&target_id)) {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "default-expression type cost contains a recursive cycle",
                )]);
            }
            let target = authored.get(target_id.as_str()).ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "default-expression type authority is absent",
                )]
            })?;
            let declaration = target.ty.ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "default-expression type authority has the wrong kind",
                )]
            })?;
            let alias = caller
                .module_uses
                .iter()
                .find(|item| item.kind == ModuleUseKind::Type && item.persistent_id == target_id)
                .map(|item| item.alias.as_str())
                .or_else(|| layout.and_then(|l| l.alias(caller, &target_id)))
                .ok_or_else(|| {
                    vec![graph_error(
                        "SPX-G173",
                        "default-expression type lacks direct caller alias authority",
                    )]
                })?;
            let mut cost = StructuralCost::structure(std::mem::size_of::<Expr>());
            cost.add_identity_carriers(3)?;
            let mut identity_slots = 1usize;
            cost.string(alias)?;
            match &declaration.kind {
                TypeDeclarationKind::Record { fields } => {
                    for field in fields {
                        cost.add(std::mem::size_of::<FieldInitializer>())?;
                        cost.string(&field.name)?;
                        let nested = default_expr_expanded_cost_with_layout(
                            &field.ty,
                            target.module,
                            caller,
                            authored,
                            programs,
                            memo,
                            visiting,
                            allow_owned,
                            layout,
                        )?;
                        cost.add_split(nested.bytes, nested.string_bytes)?;
                        cost.add_identity_carriers(nested.identity_carriers)?;
                        identity_slots = checked_builder_sum(
                            identity_slots,
                            nested.identity_slots.checked_add(1).ok_or_else(|| {
                                vec![limit_error("builder_bytes", active_builder_limit())]
                            })?,
                        )?;
                    }
                }
                TypeDeclarationKind::Class { fields, .. } => {
                    for field in fields {
                        cost.add(std::mem::size_of::<FieldInitializer>())?;
                        cost.string(&field.name)?;
                        let nested = default_expr_expanded_cost_with_layout(
                            &field.ty,
                            target.module,
                            caller,
                            authored,
                            programs,
                            memo,
                            visiting,
                            allow_owned,
                            layout,
                        )?;
                        cost.add_split(nested.bytes, nested.string_bytes)?;
                        cost.add_identity_carriers(nested.identity_carriers)?;
                        identity_slots = checked_builder_sum(
                            identity_slots,
                            nested.identity_slots.checked_add(1).ok_or_else(|| {
                                vec![limit_error("builder_bytes", active_builder_limit())]
                            })?,
                        )?;
                    }
                }
                TypeDeclarationKind::Variant { cases } => {
                    let case = cases.first().ok_or_else(|| {
                        vec![graph_error("SPX-G172", "imported Copy variant has no case")]
                    })?;
                    cost.string(&case.name)?;
                    identity_slots = checked_builder_sum(identity_slots, 1)?;
                    for field in &case.fields {
                        cost.add(std::mem::size_of::<FieldInitializer>())?;
                        cost.string(&field.name)?;
                        let nested = default_expr_expanded_cost_with_layout(
                            &field.ty,
                            target.module,
                            caller,
                            authored,
                            programs,
                            memo,
                            visiting,
                            allow_owned,
                            layout,
                        )?;
                        cost.add_split(nested.bytes, nested.string_bytes)?;
                        cost.add_identity_carriers(nested.identity_carriers)?;
                        identity_slots = checked_builder_sum(
                            identity_slots,
                            nested.identity_slots.checked_add(1).ok_or_else(|| {
                                vec![limit_error("builder_bytes", active_builder_limit())]
                            })?,
                        )?;
                    }
                }
                TypeDeclarationKind::Resource { .. } => {
                    return Err(vec![graph_error(
                        "SPX-G172",
                        "resource return is not admitted",
                    )]);
                }
            }
            visiting.remove(&target_id);
            let expanded = ExpandedDefaultCost {
                bytes: cost.total,
                string_bytes: cost.string_bytes,
                identity_slots,
                identity_carriers: cost.identity_carriers,
            };
            memo[usize::from(allow_owned)].insert(target_id, expanded);
            Ok(expanded)
        }
        Type::Named { .. } => Err(vec![graph_error(
            "SPX-G172",
            "generic return is not admitted",
        )]),
    }
}

pub(super) fn default_expr(
    ty: &Type,
    declarations: &[(&str, &TypeDeclaration)],
    allow_owned: bool,
) -> Result<Expr, Vec<Diagnostic>> {
    reserve_builder_structure(std::mem::size_of::<Expr>())?;
    let span = Span::default();
    let kind = match ty {
        Type::Never => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G172",
                "compiler-only completion marker has no default value",
            )])
        }
        ty if allow_owned
            && super::type_rewrite::default_vector_element(ty, declarations).is_some() =>
        {
            let element = super::type_rewrite::default_vector_element(ty, declarations)
                .expect("closed vector default");
            let mut cost = StructuralCost::new();
            super::declaration_cost::ast_type_cost(element, &mut cost)?;
            reserve_builder_structure(checked_builder_sum(
                cost.total,
                std::mem::size_of::<Expr>() + crate::vec_ops::WITH_CAPACITY_NAME.len(),
            )?)?;
            ExprKind::Call {
                name: crate::bounded_output::budgeted_clone(crate::vec_ops::WITH_CAPACITY_NAME),
                type_arguments: vec![element.clone()],
                args: vec![Expr {
                    kind: ExprKind::Usize(0),
                    span,
                }],
            }
        }
        ty if allow_owned && crate::map_ops::ast_collection(ty) => {
            let (name, arguments) = collection_constructor(ty);
            reserve_builder_structure(
                std::mem::size_of::<Expr>() + std::mem::size_of_val(arguments),
            )?;
            ExprKind::Call {
                name: crate::bounded_output::budgeted_clone(name),
                type_arguments: arguments.to_vec(),
                args: vec![Expr {
                    kind: ExprKind::Usize(0),
                    span,
                }],
            }
        }
        ty if outcome_has_default(ty, allow_owned) => {
            let (name, arguments, case, payload) = copy_outcome_constructor(ty);
            reserve_builder_structure(copy_outcome_bytes(arguments, payload))?;
            let mut text = |text: &str| -> Result<String, Vec<Diagnostic>> {
                Ok(crate::bounded_output::budgeted_clone(text))
            };
            copy_outcome_default(name, arguments, case, payload, &mut text)?
        }
        Type::I64 => ExprKind::Int(0),
        Type::I32 => ExprKind::Int32(0),
        Type::Char => ExprKind::Char(0),
        Type::U8 => ExprKind::Uint8(0),
        Type::Usize => ExprKind::Usize(0),
        Type::F32 => ExprKind::Float32(0),
        Type::F64 => ExprKind::Float64(0),
        Type::Bool => ExprKind::Bool(false),
        Type::String => ExprKind::String(String::new()),
        Type::Str => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G173",
                "borrowed `str` has no synthesizable workspace default",
            )]);
        }
        Type::SliceU8 | Type::StringMap => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G173",
                "borrowed `Slice<u8>` has no synthesizable workspace default",
            )]);
        }
        Type::Bytes if allow_owned => {
            reserve_builder_structure(std::mem::size_of::<Expr>())?;
            ExprKind::Call {
                name: crate::bounded_output::budgeted_clone(crate::byte_ops::ZEROED_NAME),
                type_arguments: Vec::new(),
                args: vec![Expr {
                    kind: ExprKind::Usize(0),
                    span,
                }],
            }
        }
        Type::U32 => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G173",
                "u32 has no synthesizable workspace default",
            )]);
        }
        Type::ArrayU8(_)
        | Type::Bytes
        | Type::OnceFunction
        | Type::OnceFunctionI64
        | Type::OnceFunctionI64Pair
        | Type::MutFunctionI64
        | Type::Function { .. } => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G173",
                "internal byte-data types have no synthesizable workspace default",
            )]);
        }
        Type::Named { name, arguments } if arguments.is_empty() => {
            let declaration = declarations
                .binary_search_by_key(&name.as_str(), |(name, _)| *name)
                .map(|index| declarations[index].1)
                .map_err(|_| {
                    vec![Diagnostic::io_static(
                        "SPX-G173",
                        "default imported type lookup disagrees",
                    )]
                })?;
            match &declaration.kind {
                TypeDeclarationKind::Record { fields }
                | TypeDeclarationKind::Class { fields, .. } => ExprKind::ConstructRecord {
                    type_name: crate::bounded_output::budgeted_clone(name),
                    type_span: span,
                    type_arguments: Vec::new(),
                    fields: field_directory::build(fields, declarations, allow_owned)?,
                },
                TypeDeclarationKind::Variant { cases } => {
                    let case = cases.first().ok_or_else(|| {
                        vec![Diagnostic::io_static(
                            "SPX-G172",
                            "imported Copy variant has no case",
                        )]
                    })?;
                    ExprKind::ConstructVariant {
                        type_name: crate::bounded_output::budgeted_clone(name),
                        type_span: span,
                        type_arguments: Vec::new(),
                        case_name: crate::bounded_output::budgeted_clone(&case.name),
                        case_span: span,
                        fields: field_directory::build(&case.fields, declarations, allow_owned)?,
                    }
                }
                TypeDeclarationKind::Resource { .. } => {
                    return Err(vec![Diagnostic::io_static(
                        "SPX-G172",
                        "resource return is not admitted",
                    )])
                }
            }
        }
        Type::Named { .. } => {
            return Err(vec![Diagnostic::io_static(
                "SPX-G172",
                "generic return is not admitted",
            )])
        }
    };
    Ok(Expr { kind, span })
}

// Closed atoms require no type-name rewriting or aggregate default construction.
fn collection_constructor(ty: &Type) -> (&'static str, &[Type]) {
    match ty {
        Type::StringMap => ("map_new", &[]),
        Type::Named { name, arguments } => {
            (if name == "Set" { "set_new" } else { "map_new" }, arguments)
        }
        _ => unreachable!("admitted collection default"),
    }
}

type CopyOutcome<'a> = (&'a str, &'a [Type], &'static str, Option<&'a Type>);

/// Copy outcomes always have a default; one that owns `Bytes` has it only for
/// an import that the owned signature route admitted.
fn outcome_has_default(ty: &Type, allow_owned: bool) -> bool {
    crate::prelude::ast_copy_outcome(ty)
        || (allow_owned && crate::workspace_graph::owned_function_import::owned_byte_outcome(ty))
}

/// The first case of `Option` or `Result`, as for an authored variant, with the
/// type of its payload. `outcome_has_default` has admitted the type. A `Result`
/// that owns `Bytes` uses `Err`, so that no prototype allocates: an allocation
/// here would be refused in a caller loop that the real provider permits.
fn copy_outcome_constructor(ty: &Type) -> CopyOutcome<'_> {
    match ty {
        Type::Named { name, arguments } if name == "Option" => (name, arguments, "None", None),
        Type::Named { name, arguments } if arguments.first() == Some(&Type::Bytes) => {
            (name, arguments, "Err", arguments.get(1))
        }
        Type::Named { name, arguments } => (name, arguments, "Ok", arguments.first()),
        _ => unreachable!("admitted copy outcome default"),
    }
}

fn copy_outcome_field(case: &str) -> &'static str {
    if case == "Err" {
        "error"
    } else {
        "value"
    }
}

fn copy_outcome_bytes(arguments: &[Type], payload: Option<&Type>) -> usize {
    std::mem::size_of_val(arguments)
        + payload.map_or(0, |_| std::mem::size_of::<FieldInitializer>())
}

fn copy_outcome_default<E>(
    name: &str,
    arguments: &[Type],
    case: &str,
    payload: Option<&Type>,
    text: &mut dyn FnMut(&str) -> Result<String, E>,
) -> Result<ExprKind, E> {
    let span = Span::default();
    let mut fields = Vec::new();
    if let Some(payload) = payload {
        let kind = match payload {
            Type::Bool => ExprKind::Bool(false),
            Type::I32 => ExprKind::Int32(0),
            Type::Char => ExprKind::Char(0),
            Type::U8 => ExprKind::Uint8(0),
            Type::Usize => ExprKind::Usize(0),
            Type::F32 => ExprKind::Float32(0),
            Type::F64 => ExprKind::Float64(0),
            _ => ExprKind::Int(0),
        };
        fields = vec![FieldInitializer {
            name: text(copy_outcome_field(case))?,
            name_span: span,
            value: Expr { kind, span },
            span,
        }];
    }
    Ok(ExprKind::ConstructVariant {
        type_name: text(name)?,
        type_span: span,
        type_arguments: arguments.to_vec(),
        case_name: text(case)?,
        case_span: span,
        fields,
    })
}

fn copy_outcome_cost(ty: &Type) -> Result<ExpandedDefaultCost, Vec<Diagnostic>> {
    let (name, arguments, case, payload) = copy_outcome_constructor(ty);
    let mut cost = StructuralCost::structure(std::mem::size_of::<Expr>());
    cost.add_identity_carriers(3)?;
    cost.string(name)?;
    cost.string(case)?;
    for argument in arguments {
        super::declaration_cost::ast_type_cost(argument, &mut cost)?;
    }
    // The expression, its type, its variant and its case.
    let mut identity_slots = 6;
    if payload.is_some() {
        cost.add(std::mem::size_of::<FieldInitializer>() + std::mem::size_of::<Expr>())?;
        cost.string(copy_outcome_field(case))?;
        cost.add_identity_carriers(3)?;
        identity_slots += 4;
    }
    Ok(ExpandedDefaultCost {
        bytes: cost.total,
        string_bytes: cost.string_bytes,
        identity_slots,
        identity_carriers: cost.identity_carriers,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        default_expr, default_expr_expanded_cost, BTreeMap, BTreeSet, Expr, ExprKind, Type,
    };

    const PROVIDER: &str = r#"module defaults.provider;
@id("row") record Row { @id("row.n") n:i64, }
@id("make") fn make()->Vec<Row> { vec_with_capacity<Row>(0usize) }
"#;
    const CALLER: &str = r#"module defaults.caller;
use type @id("row") from defaults.provider as ImportedRow;
@id("main") fn main()->i64 {0}
"#;

    #[test]
    fn staged_u32_cannot_supply_a_workspace_signature_or_default() {
        use crate::workspace_graph::{
            constructor_failure::{receiving::Receiver, typed::Failure},
            signature_type_is_admitted,
        };
        let caller = crate::parse(CALLER, "caller.spx").unwrap();
        let authored = BTreeMap::new();
        let admitted = |ty| {
            signature_type_is_admitted(
                "defaults.provider",
                ty,
                &caller,
                &authored,
                &[],
                &mut BTreeSet::new(),
            )
        };
        assert!(admitted(&Type::I32));
        assert!(!admitted(&Type::U32));
        for owned in [false, true] {
            let cost = default_expr_expanded_cost(
                &Type::U32,
                "defaults.provider",
                &caller,
                &authored,
                &[],
                &mut [BTreeMap::new(), BTreeMap::new()],
                &mut BTreeSet::new(),
                owned,
            );
            assert_eq!(cost.err().unwrap()[0].code, "SPX-G173");
            let expected = default_expr(&Type::U32, &[], owned).unwrap_err();
            assert_eq!(expected[0].code, "SPX-G173");
            let ((), refused, _, first) =
                crate::bounded_output::with_limit_usage_refusal(8 * 1024 * 1024, || {
                    let inline = super::inline::default_expr(&Type::U32, &[], owned).unwrap_err();
                    assert_eq!(inline.diagnostics(), expected.as_slice());
                    let mut owner = Receiver::acquire().unwrap();
                    let error =
                        super::typed::default_expr(&Type::U32, &[], owned, &mut owner).unwrap_err();
                    assert!(matches!(error, Failure::One(d) if d == expected[0]));
                });
            assert!(!refused && first.is_none());
        }
    }

    #[test]
    fn concrete_record_vector_default_and_cost_preserve_the_exact_imported_alias() {
        let programs = [
            crate::parse(PROVIDER, "provider.spx").unwrap(),
            crate::parse(CALLER, "caller.spx").unwrap(),
        ];
        let authored = super::super::super::index_authored(&programs).unwrap();
        let ty = &programs[0].functions[0].return_type;
        let cost = default_expr_expanded_cost(
            ty,
            "defaults.provider",
            &programs[1],
            &authored,
            &programs,
            &mut [BTreeMap::new(), BTreeMap::new()],
            &mut BTreeSet::new(),
            true,
        )
        .unwrap();
        assert!(cost.string_bytes >= "vec_with_capacity".len() + "ImportedRow".len());
        let mut rewritten = ty.clone();
        super::super::type_rewrite::rewrite(
            &mut rewritten,
            "defaults.provider",
            &programs[1],
            &programs,
        )
        .unwrap();
        let mut declaration = programs[0].types[0].clone();
        declaration.name = "ImportedRow".to_owned();
        let expression = default_expr(&rewritten, &[("ImportedRow", &declaration)], true).unwrap();
        let ExprKind::Call {
            name,
            type_arguments,
            args,
        } = expression.kind
        else {
            panic!("vector constructor");
        };
        assert_eq!(name, crate::vec_ops::WITH_CAPACITY_NAME);
        assert_eq!(
            type_arguments,
            vec![Type::Named {
                name: "ImportedRow".to_owned(),
                arguments: Vec::new()
            }]
        );
        assert!(matches!(
            args.as_slice(),
            [Expr {
                kind: ExprKind::Usize(0),
                ..
            }]
        ));
        assert!(default_expr(&rewritten, &[("ImportedRow", &declaration)], false).is_err());
    }

    #[test]
    fn vector_default_refuses_nested_borrowed_generic_and_missing_element_authority() {
        for provider in [
            PROVIDER.replace("n:i64", "n:Vec<i64>"),
            PROVIDER.replace("n:i64", "n:str"),
            PROVIDER.replace("record Row", "record Row<T>"),
            PROVIDER.replace("@id(\"row.n\") ", ""),
        ] {
            let parsed = crate::parse(&provider, "provider.spx").unwrap();
            let mut declaration = parsed.types[0].clone();
            declaration.name = "ImportedRow".to_owned();
            let ty = Type::Named {
                name: "Vec".to_owned(),
                arguments: vec![Type::Named {
                    name: "ImportedRow".to_owned(),
                    arguments: Vec::new(),
                }],
            };
            assert!(default_expr(&ty, &[("ImportedRow", &declaration)], true).is_err());
            assert!(default_expr(&ty, &[], true).is_err());
        }
        let parsed = crate::parse(PROVIDER, "provider.spx").unwrap();
        let shadow = Type::Named {
            name: "Vec".to_owned(),
            arguments: vec![Type::I64],
        };
        assert!(default_expr(&shadow, &[("Vec", &parsed.types[0])], true).is_err());
    }
}

#[path = "defaults/field_directory.rs"]
mod field_directory;
#[cfg(test)]
#[path = "defaults/original.rs"]
pub(in crate::workspace_graph::expected_projection) mod original;

#[cfg(test)]
pub(in crate::workspace_graph::expected_projection) use field_directory::project_original_receiver;

#[cfg(test)]
#[path = "defaults/error_custody_tests.rs"]
mod error_custody_tests;

#[cfg(test)]
#[path = "defaults/inline.rs"]
pub(in crate::workspace_graph) mod inline;
#[cfg(test)]
#[path = "defaults/inline_fields.rs"]
mod inline_fields;

#[cfg(test)]
#[path = "defaults/inline_tests.rs"]
mod inline_tests;

#[path = "defaults/typed.rs"]
pub(in crate::workspace_graph) mod typed;
#[path = "defaults/typed_fields.rs"]
mod typed_fields;
