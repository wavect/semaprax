//! Compiler-owned operations for the internal Owned Bounded Vec v1 profile.

use crate::ast::program_source::ProgramSource;
use crate::ast::{Expr, ExprKind, Param, ParamMode, Span, Type};
use crate::hir::{
    DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedParam, ResolvedType,
    ValueId,
};

mod by_id_metered;
pub(crate) mod field_unique;
pub(crate) mod field_update;
pub(crate) mod nested;
pub(crate) mod pop;
mod sort;
pub(crate) mod sort_keys;
pub(crate) mod string_slot;
mod wrappers;
pub(crate) use by_id_metered::by_id_with_work;
pub(crate) use sort::{program_uses_sort, resolved_program_uses_sort};
pub(crate) use wrappers::*;
#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod owned_payload_tests;

pub(crate) const WITH_CAPACITY_NAME: &str = "vec_with_capacity";
pub(crate) const PUSH_NAME: &str = "vec_push";
pub(crate) const LEN_NAME: &str = "vec_len";
pub(crate) const CAPACITY_NAME: &str = "vec_capacity";
pub(crate) const GET_NAME: &str = "vec_get";
pub(crate) const RESERVE_EXACT_NAME: &str = "vec_reserve_exact";
pub(crate) const SET_NAME: &str = "vec_set";
pub(crate) const CLEAR_NAME: &str = "vec_clear";
pub(crate) const SORT_NAME: &str = "vec_sort";
pub(crate) const WITH_CAPACITY_ID: &str = "core.vec.with-capacity";
pub(crate) const PUSH_ID: &str = "core.vec.push";
pub(crate) const LEN_ID: &str = "core.vec.len";
pub(crate) const CAPACITY_ID: &str = "core.vec.capacity";
pub(crate) const GET_ID: &str = "core.vec.get";
pub(crate) const RESERVE_EXACT_ID: &str = "core.vec.reserve-exact";
pub(crate) const SET_ID: &str = "core.vec.set";
pub(crate) const CLEAR_ID: &str = "core.vec.clear";
pub(crate) const SORT_ID: &str = "core.vec.sort";
pub(crate) const CLONE_AT_NAME: &str = "vec_clone_at";
pub(crate) const REPLACE_NAME: &str = "vec_replace";
pub(crate) const RESERVE_OWNED_NAME: &str = "vec_reserve_owned";
pub(crate) const SORT_OWNED_NAME: &str = "vec_sort_owned";
pub(crate) const CLONE_AT_ID: &str = "core.vec.clone-at";
pub(crate) const REPLACE_ID: &str = "core.vec.replace";
pub(crate) const RESERVE_OWNED_ID: &str = "core.vec.reserve-owned";
pub(crate) const SORT_OWNED_ID: &str = "core.vec.sort-owned";
/// The elements of a `Vec<Bytes>` or `Vec<Vec<S>>`, the items of a list literal
/// and the rows of the bounded profiles (construction fusion, byte partition).
/// The prelude contract and the layout identities name this bound, so it is
/// also what every host has to hold. [`SCALAR_LIMIT`] and [`TEXT_LIMIT`] are
/// the limits of the other vectors on every engine.
pub(crate) const MAX_CAPACITY: u64 = 8_192;
/// The scalars one vector holds: elements of a `Vec<S>`, fields of all rows of
/// a vector of records.
pub(crate) const SCALAR_LIMIT: u64 = 16_777_216;
/// The texts one vector holds: elements of a `Vec<string>`, `string` fields of
/// all rows of a vector of records.
pub(crate) const TEXT_LIMIT: u64 = 1_048_576;
pub(crate) const OWNED_PAYLOAD_BYTES_PER_ELEMENT: u64 = 16;
pub(crate) const MAX_OWNED_PAYLOAD_BYTES: u64 = 131_072;
pub(crate) const STATUS_DOMAIN: &str = "semaprax.vec.v1";
pub(crate) const PUSH_FULL_CODE: u32 = 1;
pub(crate) const GET_OUT_OF_BOUNDS_CODE: u32 = 2;
pub(crate) const ALLOCATION_FAILURE_CODE: u32 = 3;

/// The elements of a vector whose element has `scalars` scalars and `texts`
/// texts and owns nothing else.
pub(crate) const fn element_limit(scalars: u64, texts: u64) -> u64 {
    let by_scalars = match SCALAR_LIMIT.checked_div(scalars) {
        Some(limit) => limit,
        None => SCALAR_LIMIT,
    };
    let by_texts = match TEXT_LIMIT.checked_div(texts) {
        Some(limit) => limit,
        None => SCALAR_LIMIT,
    };
    if by_scalars < by_texts {
        by_scalars
    } else {
        by_texts
    }
}

/// The largest literal capacity of a vector of `element`. A record has a
/// smaller limit for its fields, which the operation applies when it runs.
pub(crate) fn literal_limit(element: Option<&crate::ast::Type>) -> u64 {
    use crate::ast::Type;
    match element {
        Some(Type::Bytes) => MAX_CAPACITY,
        Some(Type::Named { name, .. }) if name == "Vec" => MAX_CAPACITY,
        Some(Type::String) => TEXT_LIMIT,
        _ => SCALAR_LIMIT,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VecOp {
    WithCapacity,
    Push,
    Len,
    Capacity,
    Get,
    ReserveExact,
    Set,
    Clear,
    Sort,
    CloneAt,
    Replace,
    ReserveOwned,
    SortOwned,
    SortBy,
    StrAt,
    UniqueBy,
    UpdateField,
    Cell,
    RowLen,
    /// The vector without its last element, which is dropped.
    Pop,
}

pub(crate) const ALL: [VecOp; 20] = [
    VecOp::WithCapacity,
    VecOp::Push,
    VecOp::Len,
    VecOp::Capacity,
    VecOp::Get,
    VecOp::ReserveExact,
    VecOp::Set,
    VecOp::Clear,
    VecOp::Sort,
    VecOp::CloneAt,
    VecOp::Replace,
    VecOp::ReserveOwned,
    VecOp::SortOwned,
    VecOp::SortBy,
    VecOp::StrAt,
    VecOp::UniqueBy,
    VecOp::UpdateField,
    VecOp::Cell,
    VecOp::RowLen,
    VecOp::Pop,
];

/// Runtime operands after literal selectors have been encoded in the callee.
#[derive(Clone, Copy)]
enum Operand {
    Vector,
    Element,
    Size,
    // Both signature builders use i64 as a placeholder. The descriptor
    // selects the actual scalar, which validation checks separately.
    FieldValue,
}

impl VecOp {
    pub(crate) const fn owned_leaf_only(self) -> bool {
        matches!(
            self,
            Self::CloneAt
                | Self::Replace
                | Self::ReserveOwned
                | Self::SortOwned
                | Self::StrAt
                | Self::UpdateField
                | Self::Cell
                | Self::RowLen
        )
    }

    /// The operations on a vector of a variant (#3055): it is made, grown,
    /// read and written as a vector of flat Copy records is. A variant has no
    /// order and no field to choose by, so it is not sorted, made unique or
    /// updated in one field.
    pub(crate) const fn admits_variant_row(self) -> bool {
        matches!(
            self,
            Self::WithCapacity
                | Self::Push
                | Self::Pop
                | Self::Len
                | Self::Capacity
                | Self::Get
                | Self::ReserveExact
                | Self::Set
                | Self::Clear
        )
    }

    /// Whether an owned-leaf operation applies to an element that is itself a
    /// vector row (`row == true`) or to every other owned leaf.
    pub(crate) const fn admits_row(self, row: bool) -> bool {
        match self {
            Self::Cell | Self::RowLen => row,
            Self::SortOwned | Self::SortBy | Self::UniqueBy | Self::UpdateField | Self::StrAt => {
                !row
            }
            _ => true,
        }
    }

    /// Whether an owned-leaf operation applies to a record of which a field is
    /// a vector (`rows == true`). Vectors have no order to sort such records by
    /// yet, and the operations on one selected field stay with records of texts.
    pub(crate) const fn admits_row_fields(self, rows: bool) -> bool {
        !rows
            || !matches!(
                self,
                Self::SortOwned | Self::SortBy | Self::UniqueBy | Self::UpdateField
            )
    }

    pub(crate) const fn admits_owned_leaf(self) -> bool {
        matches!(
            self,
            Self::WithCapacity | Self::Push | Self::Pop | Self::Len | Self::Capacity | Self::Clear
        ) || self.owned_leaf_only()
            || matches!(self, Self::SortBy | Self::UniqueBy)
    }

    pub(crate) const fn reopens_same_owner(self) -> bool {
        matches!(
            self,
            Self::Push
                | Self::ReserveExact
                | Self::Set
                | Self::Clear
                | Self::Pop
                | Self::Sort
                | Self::Replace
                | Self::UpdateField
                | Self::ReserveOwned
                | Self::SortOwned
                | Self::SortBy
        )
    }

    pub(crate) const fn returns_owner(self) -> bool {
        matches!(
            self,
            Self::WithCapacity
                | Self::Push
                | Self::ReserveExact
                | Self::Set
                | Self::Clear
                | Self::Pop
                | Self::Sort
                | Self::CloneAt
                | Self::Replace
                | Self::UpdateField
                | Self::ReserveOwned
                | Self::SortOwned
                | Self::SortBy
        )
    }

    /// A loop body may create a vector: `let row: Vec<i64> = [i, i + 1];`.
    /// The new owner belongs to the iteration and settles at its end and at
    /// every exit, as a vector that a called function returns there does.
    pub(crate) const fn admitted_in_while(self) -> bool {
        matches!(
            self,
            Self::WithCapacity
                | Self::Push
                | Self::Len
                | Self::Capacity
                | Self::Get
                | Self::StrAt
                | Self::Cell
                | Self::RowLen
                | Self::Set
                | Self::Clear
                | Self::Pop
                | Self::Sort
                | Self::ReserveExact
                | Self::CloneAt
                | Self::Replace
                | Self::UpdateField
                | Self::ReserveOwned
                | Self::SortOwned
                | Self::SortBy
        )
    }

    pub(crate) const fn capacity_argument(self) -> Option<usize> {
        match self {
            Self::WithCapacity => Some(0),
            Self::ReserveExact | Self::ReserveOwned => Some(1),
            _ => None,
        }
    }
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::WithCapacity => WITH_CAPACITY_NAME,
            Self::Push => PUSH_NAME,
            Self::Len => LEN_NAME,
            Self::Capacity => CAPACITY_NAME,
            Self::Get => GET_NAME,
            Self::ReserveExact => RESERVE_EXACT_NAME,
            Self::Set => SET_NAME,
            Self::Clear => CLEAR_NAME,
            Self::Sort => SORT_NAME,
            Self::CloneAt => CLONE_AT_NAME,
            Self::Replace => REPLACE_NAME,
            Self::ReserveOwned => RESERVE_OWNED_NAME,
            Self::SortOwned => SORT_OWNED_NAME,
            Self::SortBy => sort_keys::NAME,
            Self::StrAt => string_slot::NAME,
            Self::UniqueBy => field_unique::NAME,
            Self::UpdateField => field_update::NAME,
            Self::Cell => nested::CELL_NAME,
            Self::RowLen => nested::ROW_LEN_NAME,
            Self::Pop => pop::NAME,
        }
    }
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::WithCapacity => WITH_CAPACITY_ID,
            Self::Push => PUSH_ID,
            Self::Len => LEN_ID,
            Self::Capacity => CAPACITY_ID,
            Self::Get => GET_ID,
            Self::ReserveExact => RESERVE_EXACT_ID,
            Self::Set => SET_ID,
            Self::Clear => CLEAR_ID,
            Self::Sort => SORT_ID,
            Self::CloneAt => CLONE_AT_ID,
            Self::Replace => REPLACE_ID,
            Self::ReserveOwned => RESERVE_OWNED_ID,
            Self::SortOwned => SORT_OWNED_ID,
            Self::SortBy => sort_keys::PREFIX,
            Self::StrAt => string_slot::ID,
            Self::UniqueBy => field_unique::PREFIX,
            Self::UpdateField => field_update::PREFIX,
            Self::Cell => nested::CELL_ID,
            Self::RowLen => nested::ROW_LEN_ID,
            Self::Pop => pop::ID,
        }
    }
    const fn operands(self) -> &'static [Operand] {
        use Operand::*;
        match self {
            Self::WithCapacity => &[Size],
            Self::Push => &[Vector, Element],
            Self::Len
            | Self::Capacity
            | Self::UniqueBy
            | Self::Clear
            | Self::Pop
            | Self::Sort
            | Self::SortOwned
            | Self::SortBy => &[Vector],
            Self::Get
            | Self::CloneAt
            | Self::StrAt
            | Self::RowLen
            | Self::ReserveExact
            | Self::ReserveOwned => &[Vector, Size],
            Self::Cell => &[Vector, Size, Size],
            Self::Set | Self::Replace => &[Vector, Size, Element],
            Self::UpdateField => &[Vector, Size, FieldValue],
        }
    }

    pub(crate) const fn arity(self) -> usize {
        self.operands().len()
    }
    pub(crate) const fn param_ownership(self, index: usize) -> OwnershipMode {
        if index != 0 || matches!(self, Self::WithCapacity) {
            OwnershipMode::Value
        } else if self.reopens_same_owner() {
            OwnershipMode::Own
        } else {
            OwnershipMode::Borrow
        }
    }

    const fn parameter_mode(self, index: usize, owned_element: bool) -> OwnershipMode {
        if owned_element
            && index < self.arity()
            && matches!(self.operands()[index], Operand::Element)
        {
            OwnershipMode::Own
        } else {
            self.param_ownership(index)
        }
    }

    /// The element slot's ownership mode.
    ///
    /// An owned element transfers into the collection at the call's commit
    /// boundary instead of being copied. `Bytes` does, and so does the one
    /// admitted owned-record collection element (SPX-AI-019), which is the
    /// only `ResolvedType::Nominal` any admission path lets reach here:
    /// Copy scalars are primitive variants and a generic collection's element
    /// is a `ResolvedType::TypeParameter`, so neither is matched. An element
    /// outside every admitted profile is refused with a stable diagnostic in
    /// source and HIR before this function is consulted.
    pub(crate) const fn param_ownership_for(
        self,
        index: usize,
        element: &ResolvedType,
    ) -> OwnershipMode {
        self.parameter_mode(
            index,
            matches!(
                element,
                ResolvedType::Bytes | ResolvedType::String | ResolvedType::Nominal { .. }
            ),
        )
    }
    pub(crate) fn resolved_return_type(self, element: &ResolvedType) -> ResolvedType {
        match self {
            Self::WithCapacity
            | Self::Push
            | Self::ReserveExact
            | Self::Set
            | Self::Clear
            | Self::Pop
            | Self::Sort
            | Self::Replace
            | Self::UpdateField
            | Self::ReserveOwned
            | Self::SortOwned
            | Self::SortBy => resolved_vec(element.clone()),
            Self::Len | Self::Capacity | Self::RowLen => ResolvedType::Usize,
            Self::Cell => nested::resolved_cell(element),
            Self::Get | Self::CloneAt => element.clone(),
            Self::StrAt => ResolvedType::Str,
            Self::UniqueBy => ResolvedType::Bool,
        }
    }
    pub(crate) fn ast_return_type(self, element: &Type) -> Type {
        match self {
            Self::WithCapacity
            | Self::Push
            | Self::ReserveExact
            | Self::Set
            | Self::Clear
            | Self::Pop
            | Self::Sort
            | Self::Replace
            | Self::UpdateField
            | Self::ReserveOwned
            | Self::SortOwned
            | Self::SortBy => ast_vec(element.clone()),
            Self::Len | Self::Capacity | Self::RowLen => Type::Usize,
            Self::Cell => nested::ast_cell(element),
            Self::Get | Self::CloneAt => element.clone(),
            Self::StrAt => Type::Str,
            Self::UniqueBy => Type::Bool,
        }
    }
    pub(crate) fn accepts_resolved(
        self,
        index: usize,
        ty: &ResolvedType,
        element: &ResolvedType,
    ) -> bool {
        if self == Self::StrAt && *element != ResolvedType::String {
            return false;
        }
        match self.operands().get(index) {
            Some(Operand::Vector) => resolved_vec_matches(ty, element),
            Some(Operand::Element) => ty == element,
            Some(Operand::Size) => *ty == ResolvedType::Usize,
            Some(Operand::FieldValue) => resolved_element_is_admitted(ty),
            None => false,
        }
    }
}

/// Exact equality to resolved_vec without constructing its temporary owners.
pub(crate) fn resolved_vec_matches(ty: &ResolvedType, element: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
            && arguments.as_slice() == std::slice::from_ref(element))
}

pub(crate) fn by_name(name: &str) -> Option<VecOp> {
    match name {
        WITH_CAPACITY_NAME => Some(VecOp::WithCapacity),
        PUSH_NAME => Some(VecOp::Push),
        LEN_NAME => Some(VecOp::Len),
        CAPACITY_NAME => Some(VecOp::Capacity),
        GET_NAME => Some(VecOp::Get),
        RESERVE_EXACT_NAME => Some(VecOp::ReserveExact),
        SET_NAME => Some(VecOp::Set),
        CLEAR_NAME => Some(VecOp::Clear),
        SORT_NAME => Some(VecOp::Sort),
        CLONE_AT_NAME => Some(VecOp::CloneAt),
        REPLACE_NAME => Some(VecOp::Replace),
        RESERVE_OWNED_NAME => Some(VecOp::ReserveOwned),
        SORT_OWNED_NAME => Some(VecOp::SortOwned),
        sort_keys::NAME => Some(VecOp::SortBy),
        string_slot::NAME => Some(VecOp::StrAt),
        field_unique::NAME => Some(VecOp::UniqueBy),
        field_update::NAME => Some(VecOp::UpdateField),
        nested::CELL_NAME => Some(VecOp::Cell),
        nested::ROW_LEN_NAME => Some(VecOp::RowLen),
        pop::NAME => Some(VecOp::Pop),
        _ => None,
    }
}
pub(crate) fn by_id(id: &str) -> Option<VecOp> {
    if id.starts_with(sort_keys::PREFIX) {
        return Some(VecOp::SortBy);
    }
    if id.starts_with(field_unique::PREFIX) {
        return Some(VecOp::UniqueBy);
    }
    if id.starts_with(field_update::PREFIX) {
        return Some(VecOp::UpdateField);
    }
    match id {
        string_slot::ID | string_slot::BYTES_ID => Some(VecOp::StrAt),
        WITH_CAPACITY_ID => Some(VecOp::WithCapacity),
        PUSH_ID => Some(VecOp::Push),
        LEN_ID => Some(VecOp::Len),
        CAPACITY_ID => Some(VecOp::Capacity),
        GET_ID => Some(VecOp::Get),
        RESERVE_EXACT_ID => Some(VecOp::ReserveExact),
        SET_ID => Some(VecOp::Set),
        CLEAR_ID => Some(VecOp::Clear),
        SORT_ID => Some(VecOp::Sort),
        CLONE_AT_ID => Some(VecOp::CloneAt),
        REPLACE_ID => Some(VecOp::Replace),
        RESERVE_OWNED_ID => Some(VecOp::ReserveOwned),
        SORT_OWNED_ID => Some(VecOp::SortOwned),
        nested::CELL_ID => Some(VecOp::Cell),
        nested::ROW_LEN_ID => Some(VecOp::RowLen),
        pop::ID => Some(VecOp::Pop),
        _ => None,
    }
}
pub(crate) fn ast_element_is_admitted(ty: &Type) -> bool {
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
/// Exact compiler-owned Copy-scalar Vec spelling before HIR identity resolution.
pub(crate) fn ast_copy_vec(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if name == "Vec" && matches!(arguments.as_slice(), [element] if ast_element_is_admitted(element)))
}
pub(crate) fn resolved_element_is_admitted(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Char
            | ResolvedType::F32
            | ResolvedType::F64
            | ResolvedType::Bool
    )
}
/// Exact compiler-owned Copy-scalar Vec identity after HIR resolution.
pub(crate) fn resolved_copy_vec(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::VEC_ID
            && matches!(arguments.as_slice(), [element] if resolved_element_is_admitted(element)))
}
/// Scalar admission remains frozen for generic wrappers. Bytes is admitted only
/// by the owning intrinsic Vec boundary.
pub(crate) fn ast_vec_element_is_admitted(ty: &Type) -> bool {
    ast_element_is_admitted(ty) || *ty == Type::Bytes
}
pub(crate) fn resolved_vec_element_is_admitted(ty: &ResolvedType) -> bool {
    resolved_element_is_admitted(ty) || *ty == ResolvedType::Bytes
}
pub(crate) fn ast_operation_element_is_admitted(op: VecOp, ty: &Type) -> bool {
    !op.owned_leaf_only()
        && !matches!(op, VecOp::SortBy | VecOp::UniqueBy)
        && (ast_element_is_admitted(ty)
            || (*ty == Type::Bytes && !matches!(op, VecOp::Get | VecOp::Sort | VecOp::Pop)))
}
pub(crate) fn resolved_operation_element_is_admitted(op: VecOp, ty: &ResolvedType) -> bool {
    !op.owned_leaf_only()
        && !matches!(op, VecOp::SortBy | VecOp::UniqueBy)
        && (resolved_element_is_admitted(ty)
            || (*ty == ResolvedType::Bytes && !matches!(op, VecOp::Get | VecOp::Sort | VecOp::Pop)))
}
pub(crate) fn ast_vec(element: Type) -> Type {
    Type::Named {
        name: "Vec".to_owned(),
        arguments: vec![element],
    }
}
pub(crate) fn resolved_vec(element: ResolvedType) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::compiler(crate::hir::CompilerDeclaration::Vec),
        arguments: vec![element],
    }
}
#[cfg(test)]
pub(crate) fn ast_params(op: VecOp, element: &Type) -> Vec<Param> {
    ast_params_with_owned_element(op, element, matches!(element, Type::Bytes | Type::String))
}

/// `ast_params`, with the element slot's transfer mode supplied by the caller.
///
/// The source verifier cannot decide from the spelling alone whether a
/// `Type::Named` element is the admitted owned-record collection element or a
/// generic wrapper's type parameter — both are `Named` with no arguments — so
/// the classifier's answer is threaded in rather than guessed here. Passing
/// `false` reproduces the pre-SPX-AI-019 Copy-element signature exactly.
pub(crate) fn ast_params_with_owned_element(
    op: VecOp,
    element: &Type,
    owned_element: bool,
) -> Vec<Param> {
    op.operands()
        .iter()
        .enumerate()
        .map(|(index, operand)| Param {
            name: format!("arg{index}"),
            mode: match op.parameter_mode(index, owned_element) {
                OwnershipMode::Own => ParamMode::Own,
                OwnershipMode::Borrow => ParamMode::Borrow,
                _ => ParamMode::Value,
            },
            ty: match operand {
                Operand::Vector => ast_vec(element.clone()),
                Operand::Element => element.clone(),
                Operand::Size => Type::Usize,
                Operand::FieldValue => Type::I64,
            },
            span: Span::default(),
        })
        .collect()
}
pub(crate) fn resolved_params(op: VecOp, element: &ResolvedType) -> Vec<ResolvedParam> {
    op.operands()
        .iter()
        .enumerate()
        .map(|(index, operand)| ResolvedParam {
            id: ValueId::intrinsic_parameter(op.id(), index),
            name: format!("arg{index}"),
            ownership: op.param_ownership_for(index, element),
            ty: match operand {
                Operand::Vector => resolved_vec(element.clone()),
                Operand::Element => element.clone(),
                Operand::Size => ResolvedType::Usize,
                Operand::FieldValue => ResolvedType::I64,
            },
            span: Span::default(),
        })
        .collect()
}

/// Resolve the nominal element mode from authenticated declaration facts.
pub(crate) fn resolved_params_in(
    declarations: &crate::hir::DeclarationIndex,
    op: VecOp,
    element: &ResolvedType,
) -> Vec<ResolvedParam> {
    let mut params = resolved_params(op, element);
    if crate::hir::copy_record_collection::element(declarations, element) {
        for (index, parameter) in params.iter_mut().enumerate() {
            parameter.ownership = op.param_ownership(index);
        }
    }
    params
}

/// Any requested descriptor-prefixed call; selection never proves validity.
fn uses_descriptor(program: &crate::hir::ResolvedProgram, prefix: &str) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| {
            function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(function.ensures.iter())
                .any(|root| {
                    let mut found = false;
                    crate::hir::visit_resolved_calls(root, &mut |callee, _, _| {
                        found |= callee.as_str().starts_with(prefix)
                    });
                    found
                })
        })
}

/// Source-level selection for the additive prelude contract.
fn source_calls(program: &dyn ProgramSource, operation: &str) -> bool {
    let uses = |function: &crate::ast::Function| {
        function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(|root| {
                let mut found = false;
                // Reuse the exhaustive AST visitor and its existing overflow
                // route. Within its fixed-depth contour the query has no heap
                // frontier; this is presence only, never admission authority.
                root.visit_calls(&mut |name, _| found |= name == operation);
                found
            })
    };
    program.functions().profile_iter().any(uses)
        || program.types().iter().any(|ty| {
            matches!(&ty.kind, crate::ast::TypeDeclarationKind::Class { methods, .. }
                if methods.iter().any(uses))
        })
}

/// True when the source requests the owning Bytes Vec profile. An authored
/// `Vec` declaration remains ordinary source meaning.
pub(crate) fn program_uses_owned_payload(program: &dyn ProgramSource) -> bool {
    crate::prelude::owned_payload::VEC.source(
        program,
        || program.functions().profile_iter(),
        |text| matches!(by_name(text), Some(op) if !matches!(op, VecOp::Get | VecOp::Sort | VecOp::Pop)),
    )
}

pub(crate) fn resolved_program_uses_owned_payload(program: &crate::hir::ResolvedProgram) -> bool {
    if crate::iterator_ops::resolved_program_uses_owned_iterator(program) {
        return true;
    }

    crate::prelude::owned_payload::VEC.resolved_functions(
        program,
        |text| matches!(by_id(text), Some(op) if !matches!(op, VecOp::Get | VecOp::Sort | VecOp::Pop)),
    ) || program
        .types
        .iter()
        .any(|declaration| match &declaration.kind {
            crate::hir::ResolvedTypeDeclarationKind::Record { fields }
            | crate::hir::ResolvedTypeDeclarationKind::Class { fields, .. } => fields
                .iter()
                .any(|field| crate::prelude::owned_payload::VEC.resolved_type(&field.ty)),
            crate::hir::ResolvedTypeDeclarationKind::Variant { cases } => cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| crate::prelude::owned_payload::VEC.resolved_type(&field.ty)),
            crate::hir::ResolvedTypeDeclarationKind::Resource { .. } => false,
        })
}

pub(crate) fn is_same_owner_reassignment_source(
    program: &dyn ProgramSource,
    value: &Expr,
    name: &str,
    ty: &Type,
) -> bool {
    let ExprKind::Call {
        name: callee,
        type_arguments,
        args,
    } = &value.kind
    else {
        return false;
    };
    let direct = by_name(callee).filter(|op| op.reopens_same_owner());
    let wrapper = program
        .functions()
        .profile_iter()
        .find(|function| function.name == *callee)
        .and_then(|function| source_wrapper(program, function))
        .filter(|op| op.reopens_same_owner());
    let op = direct.or(wrapper);
    let owner_type_matches = match type_arguments.as_slice() {
        [element] => matches!(ty, Type::Named { name, arguments }
            if name == "Vec" && arguments.as_slice() == std::slice::from_ref(element)),
        [] if direct.is_none() && wrapper.is_some() => matches!(
            ty,
            Type::Named { name, arguments }
                if name == "Vec"
                    && matches!(arguments.as_slice(), [element] if ast_element_is_admitted(element))
        ),
        _ => false,
    };
    // The literal policy is an authored source operand. Resolution encodes it
    // into the authenticated callee descriptor, leaving only the owning Vec.
    op.is_some_and(|op| {
        args.len()
            == op.arity() + usize::from(matches!(direct, Some(VecOp::SortBy | VecOp::UpdateField)))
    }) && owner_type_matches
        && matches!(&args[0].kind, ExprKind::Var(source) if source == name)
}

pub(crate) fn is_same_owner_reassignment_hir(
    program: &crate::hir::ResolvedProgram,
    value: &ResolvedExpr,
    owner: &ValueId,
) -> bool {
    same_owner_call(
        value,
        owner,
        |callee| {
            program
                .function_templates
                .iter()
                .find(|template| template.id == *callee)
                .and_then(|template| hir_wrapper_in_program(program, template))
        },
        |argument| {
            crate::hir::owned_leaf_collection::vec_element_admitted(&program.declarations, argument)
        },
    )
}

pub(crate) fn is_same_owner_reassignment_hir_source(
    program: &dyn ProgramSource,
    value: &ResolvedExpr,
    owner: &ValueId,
) -> bool {
    same_owner_call(
        value,
        owner,
        |callee| {
            program
                .functions()
                .iter()
                .find(|function| function.stable_id == callee.as_str())
                .and_then(|function| source_wrapper(program, function))
        },
        |argument| {
            crate::source_verify::copy_record_resolved_source_element(program, argument)
                || crate::source_verify::owned_leaf_resolved_source_admitted(program, argument)
        },
    )
}

/// Resolution and replay consult different declaration stores. Both require
/// the exact same instance, arity and unprojected first argument.
fn same_owner_call(
    value: &ResolvedExpr,
    owner: &ValueId,
    wrapper: impl FnOnce(&DeclarationId) -> Option<VecOp>,
    record_admitted: impl FnOnce(&ResolvedType) -> bool,
) -> bool {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance,
        args,
    } = &value.kind
    else {
        return false;
    };
    let op = match instance {
        None => by_id(callee.as_str()),
        Some(id) if crate::hir::FunctionInstanceId::derive(callee, type_arguments) == *id => {
            wrapper(callee)
        }
        Some(_) => return false,
    };
    op.is_some_and(|op| op.reopens_same_owner() && args.len() == op.arity())
        && matches!(type_arguments.as_slice(), [argument] if resolved_vec_element_is_admitted(argument) || record_admitted(argument))
        && matches!(&args[0].kind, ResolvedExprKind::Place(place)
            if &place.root == owner && place.projections.is_empty())
}

// Closed ABI census for the additional cfg(test) trailing-active preparation.
// No reservation or identity authority is introduced by this numeric constant.
impl VecOp {
    pub(crate) const ID_CALL_CONTROLS: usize = 2 * std::mem::size_of::<Self>() // by-value actual/formal
        + 2 * std::mem::size_of::<Self>() // match scrutinee/receiving sum
        + 2 * std::mem::size_of::<&'static str>(); // return/caller receiver
}
