//! Source-level verification: ownership, borrow, and type checking over the
//! parsed AST, ahead of HIR resolution.
//!
//! - [`declaration`] runs the program-level passes reached from `verify`, with
//!   the declaration-level checks in [`declared_type`].
//! - [`type_table`] resolves declared types, [`binding`] holds per-variable
//!   ownership state, and [`place`] the projection paths it is keyed by.
//! - [`scope`] declares the verifier's scope and frame state; [`iterative`]
//!   drives the frame loop that checks expressions.
//! - [`loans`], [`arguments`], and [`diagnostics`] own invocation-local loans,
//!   call-boundary ownership, and diagnostic construction; [`hints`] holds the
//!   fix hints both verifiers attach to the same diagnostics; [`private_names`]
//!   presents Workspace Graph private layout declarations by provenance.
//! - [`capacity`] projects storage capacity; [`oracle`] is the test-only
//!   recursive cross-check of the frame loop.

use crate::ast::program_source::{FunctionRef, ProgramSource};
#[cfg(test)]
use std::collections::HashSet;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ast::{
    BinaryOp, Expr, ExprKind, Function, MatchPattern, RecordMatchFieldPattern, Span, Statement,
    Type, TypeDeclarationKind,
};
#[cfg(test)]
use crate::ast::{Param, ParamMode};
use crate::diagnostic::Diagnostic;

mod arguments;
mod binding;
pub(crate) mod borrowed_closure;
mod byte_traversal;
mod capacity;
pub(crate) mod closure;
mod contract_owners;
mod declaration;
mod function_map;
pub(crate) mod funding;
pub(crate) mod provider_mode;
pub(crate) use capacity::source_capacity_functions as function_cells;
#[cfg(test)]
pub(crate) use declaration::verify_presenting_with_cells;
pub(crate) use declaration::verify_presenting_with_cells_funded;
mod declared_type;
pub(crate) use declared_type::copy_record_collection::declaration_admitted as copy_record_declaration_admitted;
pub(crate) use declared_type::owned_leaf_collection::declaration_admitted as owned_leaf_declaration_admitted;
pub(crate) use declared_type::owned_leaf_collection::{
    legacy_source_element as owned_leaf_legacy_source_element,
    resolved_source_admitted as owned_leaf_resolved_source_admitted,
    source_admitted as owned_leaf_source_admitted,
};
pub(crate) use declared_type::sealed_outcome::import_help as sealed_import_help;
mod diagnostics;
mod expression_statement;
mod field_unique;
mod field_update;
pub(crate) mod function_value_inventory;
pub(crate) mod fused_construction;
mod generic_inference;
mod hints;
pub(crate) use hints::edit_distance;
pub(crate) use hints::has_unique_library_function;
use hints::is_foreign_function;
pub(crate) use hints::path_help as foreign_path_help;
mod iterative;
mod lexical_exit;
pub(crate) use lexical_exit::guard_completion;
mod loans;
mod loop_invariants;
mod mutable_closure;
mod owned_buffer;
mod owning_closure;
mod place;
mod plain_match;
pub(crate) mod private_names;
mod record_invariants;
mod record_traversal;
mod recovery;
#[cfg(test)]
mod recovery_legacy;
mod scope;
mod sort_keys;
pub(crate) mod static_text;
mod stdin_stream;
mod string_slot;
mod type_table;
pub(crate) use type_table::owned_string_prelude_instance_is_admitted as text_outcome_admitted;
mod variant_guards;
mod variant_or;
mod vec_field;

#[cfg(test)]
mod high_water;
#[cfg(test)]
mod oracle;

use binding::{Binding, CheckedValue};
use scope::{VariantMatchState, VerifierFrame, VerifierScope};
use type_table::{resolve_class_method, TypeTable};

pub(crate) use declaration::{verify, verify_partition, verify_presenting};
pub(crate) use declared_type::copy_record_collection::{
    resolved_source_element as copy_record_resolved_source_element,
    source_admitted as copy_record_source_admitted, source_element as copy_record_source_element,
};
pub(crate) use declared_type::{
    missing_ownership_mode, substitute_function_type, validation_specialize_function,
};
pub(crate) use diagnostics::is_scalar_source_type;

pub(crate) fn valid_local_name(name: &str) -> bool {
    diagnostics::source_identifier(name)
}

/// A bounded template is replaced by private instances before the ordinary
/// declaration pass. Its authored name still cannot shadow a built-in.
pub(crate) fn check_bound_name(
    program: &dyn ProgramSource,
    function: &Function,
) -> Result<(), Diagnostic> {
    let name = &function.name;
    if !diagnostics::source_identifier(name)
        || function
            .type_parameters
            .iter()
            .any(|p| !diagnostics::source_identifier(&p.name))
    {
        return Err(diagnostics::error(
            program,
            "SPX-S104",
            "invalid bounded function or type parameter name",
            function.name_span,
        ));
    }
    if name == crate::literal_format::NAME
        || crate::string_ops::reserves(function)
        || crate::map_ops::by_name(name).is_some()
        || crate::str_ops::by_name(name).is_some()
        || crate::byte_ops::by_name(name).is_some()
        || vec_field::reserved_function_ref(&FunctionRef::ordinary(function))
        || crate::box_ops::by_name(name).is_some()
        || crate::iterator_ops::by_name(name).is_some()
        || crate::list_ops::by_name(name).is_some()
        || crate::host_io_ops::by_name(name).is_some()
        || crate::command_io_ops::by_name(name).is_some()
        || crate::stdin_stream_ops::pure_by_name(name).is_some()
    {
        return Err(diagnostics::error(
            program,
            "SPX-S113",
            format!("function name `{name}` is reserved"),
            function.name_span,
        ));
    }
    let mut errors = Vec::new();
    diagnostics::reject_reserved_host_id(
        program,
        &function.stable_id,
        "function",
        function.span,
        &mut errors,
    );
    errors.pop().map_or(Ok(()), Err)
}

pub(crate) use generic_inference::operation_result as inferred_operation_result;
pub(crate) use record_traversal::row_loan::field_reader_proof as row_loan_field_reader_proof;

pub(crate) fn program_uses_record_iterator(program: &dyn ProgramSource) -> bool {
    fn type_uses(program: &dyn ProgramSource, ty: &Type) -> bool {
        match ty {
            Type::Named { name, arguments } => {
                (matches!(name.as_str(), "Iter" | "IterStep")
                    && matches!(arguments.as_slice(), [element]
                        if declared_type::owned_record_collection::
                            is_admitted_authored_record_collection_element(program, element)))
                    || arguments
                        .iter()
                        .any(|argument| type_uses(program, argument))
            }
            Type::Function { parameters, result } => {
                parameters
                    .iter()
                    .any(|parameter| type_uses(program, parameter))
                    || type_uses(program, result)
            }
            _ => false,
        }
    }
    let record_element = |ty: &Type| {
        declared_type::owned_record_collection::is_admitted_authored_record_collection_element(
            program, ty,
        )
    };
    let function_uses = |function: &Function| {
        if type_uses(program, &function.return_type)
            || function.params.iter().any(|p| type_uses(program, &p.ty))
        {
            return true;
        }
        let mut pending = function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .collect::<Vec<_>>();
        while let Some(expression) = pending.pop() {
            if let ExprKind::Call {
                name,
                type_arguments,
                ..
            } = &expression.kind
            {
                if crate::iterator_ops::by_name(name).is_some()
                    && matches!(type_arguments.as_slice(), [element] if record_element(element))
                {
                    return true;
                }
            }
            if let ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } = &expression.kind
            {
                if type_name == "IterStep"
                    && matches!(type_arguments.as_slice(), [element] if record_element(element))
                {
                    return true;
                }
            }
            expression.for_each_child(|child| pending.push(child));
        }
        false
    };
    program
        .function_refs()
        .iter()
        .any(|function| match function.classifier_payload() {
            Some(payload) => function_uses(payload),
            None => false,
        })
        || program.types().iter().any(|declaration| {
            matches!(&declaration.kind, TypeDeclarationKind::Class { methods, .. }
                if methods.iter().any(function_uses))
        })
}

#[cfg(test)]
use binding::Availability;
#[cfg(test)]
use high_water::ast_type_owned_capacity;
#[cfg(test)]
pub(crate) use high_water::{capacity_high_water, reset_capacity_high_water};
#[cfg(test)]
use oracle::check_expr;

#[cfg(test)]
use capacity::{
    reset_source_capacity_scope_peak, reset_source_transcript_scope_peak,
    source_capacity_expr_type, source_capacity_functions, source_capacity_match_next_scratch_peak,
    source_capacity_scope_live, source_capacity_scope_peak, source_transcript_frame_scratch_peak,
    source_transcript_owned_map_allocations, source_transcript_scope_live,
    source_transcript_scope_peak, source_transcript_source_from_roots,
    source_type_scope_copy_totals, verify_byte_data_capacity, SourceCapacityContext,
};

struct IterativeVerifier<'a, 'v, 'p> {
    program: &'p dyn ProgramSource,
    current: &'v FunctionRef<'p>,
    constructor_hygiene: Option<bool>,
    byte_helpers: Option<&'a dyn crate::loop_calls::byte_writer::SourceHelpers>,
    /// Nothing in the checked expression reads a hidden name of a discarded value.
    hidden_unread: bool,
    functions: &'p crate::source_verify::function_map::FunctionMap<'p>,
    types: &'p TypeTable<'p>,
    result_type: Option<&'p Type>,
    allow_moves: bool,
    diagnostics: &'a mut Vec<Diagnostic>,
    scopes: Vec<VerifierScope>,
    recovery: recovery::Recovery<'p>,
    #[cfg(test)]
    recovery_legacy: bool,
    #[cfg(test)]
    operators_before_799: bool,
    #[cfg(test)]
    extended_before_799: bool,
    frames: Vec<VerifierFrame<'p>>,
    values: Vec<Option<CheckedValue>>,
    /// Byte spans of the `bytes_set` calls this function admits as a
    /// same-owner re-open, `buffer = bytes_set(buffer, index, value)`. Every
    /// other `bytes_set` buffer operand must still be the enclosing write-once
    /// chain's previous link. Statement scheduling records a site before the
    /// right-hand side is entered, so the call's own admission rule reads it in
    /// the ordinary order.
    buffer_reopen_sites: std::collections::BTreeSet<(usize, usize)>,
    /// How many `while`/`for` conditions or bodies enclose the frame being
    /// checked; Owned String Loops v2 narrows `match` scrutinees there.
    loop_depth: usize,
    /// Exact owned `for own` item bindings whose record payload may be matched
    /// inside the active loop body.
    owned_iterator_items: Vec<String>,
    /// The held selection's exact producer call, set only by the private
    /// `FusedConstructionV1` candidate route. `None` on every default path.
    fused_producer: Option<&'p Expr>,
    /// Byte spans of traversal-row arguments admitted as Row Loan v1 by
    /// their exact enclosing ordinary call before that argument is entered.
    row_loan_sites: std::collections::BTreeSet<(usize, usize)>,
    /// Where each `let mut` name was declared. Shadowing is refused, so the
    /// latest declaration of a visible name is the one it refers to.
    mutable_sites: HashMap<&'p str, Span>,
}

/// Declared in the module root, rather than beside the frame loop, because the
/// interop builder pins the verifier frame and variant match state layouts to
/// this file.
impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    fn new(
        program: &'p dyn ProgramSource,
        current: &'v FunctionRef<'p>,
        variables: HashMap<String, Binding>,
        functions: &'p crate::source_verify::function_map::FunctionMap<'p>,
        types: &'p TypeTable<'p>,
        result_type: Option<&'p Type>,
        allow_moves: bool,
        diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Self {
        Self::new_ref(
            program,
            current,
            variables,
            functions,
            types,
            result_type,
            allow_moves,
            diagnostics,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_ref(
        program: &'p dyn ProgramSource,
        current: &'v FunctionRef<'p>,
        variables: HashMap<String, Binding>,
        functions: &'p crate::source_verify::function_map::FunctionMap<'p>,
        types: &'p TypeTable<'p>,
        result_type: Option<&'p Type>,
        allow_moves: bool,
        diagnostics: &'a mut Vec<Diagnostic>,
    ) -> Self {
        #[cfg(target_pointer_width = "64")]
        const {
            assert!(std::mem::size_of::<VerifierFrame<'static>>() == 320)
        };
        #[cfg(target_pointer_width = "64")]
        const {
            assert!(std::mem::size_of::<VariantMatchState<'static>>() == 312)
        };
        let local_borrow_count = variables
            .values()
            .filter(|binding| binding.borrow_origin.is_some())
            .count();
        let mut recovery = recovery::Recovery::signature(
            program,
            current.payload(),
            &variables,
            types,
            diagnostics,
        );
        declaration::record_shape::seed(
            &mut recovery,
            program,
            current.payload(),
            &variables,
            types,
            diagnostics,
        );
        Self {
            program,
            current,
            constructor_hygiene: None,
            byte_helpers: None,
            hidden_unread: false,
            functions,
            types,
            result_type,
            allow_moves,
            diagnostics,
            scopes: vec![VerifierScope {
                bindings: variables,
                local_borrow_count,
            }],
            recovery,
            #[cfg(test)]
            recovery_legacy: false,
            #[cfg(test)]
            operators_before_799: false,
            #[cfg(test)]
            extended_before_799: false,
            frames: Vec::new(),
            values: Vec::new(),
            buffer_reopen_sites: std::collections::BTreeSet::new(),
            loop_depth: 0,
            owned_iterator_items: Vec::new(),
            fused_producer: None,
            row_loan_sites: std::collections::BTreeSet::new(),
            mutable_sites: HashMap::new(),
        }
    }

    /// Record one admitted same-owner byte-buffer re-open before its
    /// right-hand side is entered.
    fn note_owned_buffer_reopen(&mut self, statement: &Statement) {
        if let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        {
            if crate::byte_ops::is_same_owner_set_shape(value, name) {
                self.buffer_reopen_sites
                    .insert((value.span.start, value.span.end));
            }
        }
    }
}

#[cfg(test)]
#[path = "source_verify/iterative_verifier_tests.rs"]
mod iterative_verifier_tests;

pub(crate) use declared_type::generic_collection::{
    body_takes_collections as generic_body_takes_collections,
    profile as generic_collection_profile, vector_signature as generic_vector_signature,
};
pub(crate) use declared_type::generic_plain::profile as generic_plain_profile;

pub(crate) fn generic_variant_profile(program: &dyn ProgramSource, function: &Function) -> bool {
    declared_type::generic_variant::profile(function, &type_table::TypeTable::new(program))
}

/// Physical shared source-verifier frame layout, without executing a verifier.
#[doc(hidden)]
pub const VERIFIER_FRAME_BYTES: usize = std::mem::size_of::<scope::VerifierFrame<'static>>();

pub(crate) use declaration::fusion::{
    finite_allocation as finite_row_allocation, finite_loop as finite_row_loop,
};

pub(crate) use declaration::fusion::inventory as construction_fusion_candidate;

#[cfg(test)]
mod constructor_tests;

#[cfg(test)]
#[path = "source_verify/recovery_tests.rs"]
mod recovery_tests;

#[cfg(test)]
mod checked_u32;
