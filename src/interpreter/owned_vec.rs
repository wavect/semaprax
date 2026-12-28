//! Reference-interpreter carrier and evaluation for compiler-owned bounded Vec.

mod field_unique;
mod field_update;
#[cfg(test)]
mod float_order_probe;
mod owned_leaf;

use std::sync::Arc;

use crate::conformance::{NormalizedStatus, Retryability, StatusClass};
use crate::hir::{FunctionInstanceId, ResolvedExpr, ResolvedExprKind, ResolvedType};

use super::{Environment, Evaluator, Flow, OwnedRecordValue, Value};

pub(super) fn is_collection_type(ty: &ResolvedType) -> bool {
    crate::iterator_ops::is_iter(ty)
        || crate::cleanup::is_owned_bounded_vec_type(ty)
        || crate::cleanup::is_owned_bounded_box_type(ty)
}

pub(super) fn instance_is_admitted(
    program: &crate::hir::ResolvedProgram,
    instance: &crate::hir::ResolvedFunctionInstance,
) -> bool {
    super::resolved_signature_is_admitted(&instance.function, &program.declarations)
        || (instance.id == FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
            && instance.function.id == instance.template
            && program
                .function_templates
                .iter()
                .find(|template| template.id == instance.template)
                .is_some_and(|template| {
                    crate::vec_ops::hir_wrapper_in_program(program, template).is_some()
                        && crate::vec_ops::hir_arguments_are_admitted(
                            program,
                            template,
                            &instance.type_arguments,
                        )
                        && crate::hir::is_exact_materialized_function_instance(template, instance)
                }))
}

#[derive(Debug, PartialEq)]
pub(super) struct OwnedVecValue {
    pub(super) element: ResolvedType,
    pub(super) values: Vec<Value>,
    pub(super) capacity: usize,
    pub(super) generation: u64,
}

/// The value that the list literal `[a, b, …]` of `i64` items builds.
pub(super) fn i64_list(items: &[i64]) -> Value {
    Value::Vec(Arc::new(OwnedVecValue {
        element: ResolvedType::I64,
        values: items.iter().copied().map(Value::Int).collect(),
        capacity: items.len(),
        generation: items.len() as u64,
    }))
}

pub(super) fn scalar_value_matches_type(value: &Value, ty: &ResolvedType) -> bool {
    matches!(
        (value, ty),
        (Value::Int(_), ResolvedType::I64)
            | (Value::Int32(_), ResolvedType::I32)
            | (Value::Uint8(_), ResolvedType::U8)
            | (Value::Usize(_), ResolvedType::Usize)
            | (Value::Char(_), ResolvedType::Char)
            | (Value::Float32(_), ResolvedType::F32)
            | (Value::Float64(_), ResolvedType::F64)
            | (Value::Bool(_), ResolvedType::Bool)
            | (Value::Bytes(_), ResolvedType::Bytes)
            | (Value::String(_), ResolvedType::String)
    )
}

/// A payload of the variant `element` that is a node of that variant itself.
fn node_matches_type(value: &Value, element: &ResolvedType, payload: &ResolvedType) -> bool {
    crate::hir::copy_record_collection::node_word(element, payload)
        && matches!(value, Value::Variant(node) if node.ty == *payload)
}

/// A nested vector's row is a complete Copy-scalar `Vec` value of exactly the
/// declared row type.
fn row_matches_type(value: &Value, ty: &ResolvedType) -> bool {
    let Value::Vec(row) = value else {
        return false;
    };
    crate::vec_ops::resolved_copy_vec(ty)
        && crate::vec_ops::resolved_vec_matches(ty, &row.element)
        && row.values.len() <= row.capacity
        && row
            .values
            .iter()
            .all(|value| scalar_value_matches_type(value, &row.element))
}

/// The same for a vector of flat Copy records, of texts or of records with texts
/// in a field of a stored record.
fn record_rows_match_type(
    declarations: &crate::hir::DeclarationIndex,
    value: &Value,
    ty: &ResolvedType,
) -> bool {
    let Value::Vec(rows) = value else {
        return false;
    };
    use crate::hir::owned_leaf_collection::{owner_rows, record_rows};
    record_rows(declarations, ty).or_else(|| owner_rows(declarations, ty)) == Some(&rows.element)
        && rows.values.len() <= rows.capacity
        && elements_match_type(declarations, &rows.values, &rows.element)
}

/// `true` when one element value is a faithful carrier for `ty` under the
/// element profiles this interpreter stores per element.
///
/// Scalars and `Bytes` keep their existing exact variant check. The
/// SPX-AI-019 owned-record element additionally re-derives its own
/// authenticity from `DeclarationIndex` facts on every push: the runtime
/// record must name the same authored declaration, carry exactly the declared
/// field identities, and hold a value of the declared type in each. A forged
/// or mis-typed record carrier therefore cannot enter the vector, and field
/// selection never consults a display name.
pub(super) fn element_value_matches_type(
    declarations: &crate::hir::DeclarationIndex,
    value: &Value,
    ty: &ResolvedType,
) -> bool {
    if scalar_value_matches_type(value, ty) || row_matches_type(value, ty) {
        return true;
    }
    // A variant of Copy scalars (#3055): its type, one of its cases, and a
    // scalar of the declared type for each payload of that case.
    if let Value::Variant(variant) = value {
        return crate::hir::copy_record_collection::variant_cases(declarations, ty).is_some_and(
            |cases| {
                variant.ty == *ty
                    && cases
                        .iter()
                        .find(|case| case.id == variant.case)
                        .is_some_and(|case| {
                            case.fields.len() == variant.fields.len()
                                && case.fields.iter().all(|field| {
                                    variant.fields.get(&field.id).is_some_and(|value| {
                                        scalar_value_matches_type(value, &field.ty)
                                            || node_matches_type(value, ty, &field.ty)
                                    })
                                })
                        })
            },
        );
    }
    let Value::Record(record) = value else {
        return false;
    };
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    if !arguments.is_empty() || record.record != *declaration {
        return false;
    }
    let Some(fields) = declarations.record_fields(declaration) else {
        return false;
    };
    // Both profiles are asked; the one that a row of scalars has comes first.
    let copy = || crate::hir::copy_record_collection::admitted(declarations, ty);
    let owned = || crate::hir::owned_leaf_collection::runtime_element(declarations, ty);
    let scalars = fields
        .iter()
        .all(|field| crate::vec_ops::resolved_element_is_admitted(&field.ty));
    let admitted = match scalars {
        true => copy() || owned(),
        false => owned() || copy(),
    };
    if !admitted {
        return false;
    }
    record_matches_fields(declarations, record, declaration, fields)
}

/// [`element_value_matches_type`] for many values of one element type. The
/// declarations are asked for the first row, and the others are checked against
/// what they said.
pub(super) struct ElementCheck<'a> {
    declarations: &'a crate::hir::DeclarationIndex,
    element: &'a ResolvedType,
    admitted: bool,
    shape: Option<super::vec_field::RowShape>,
}

impl<'a> ElementCheck<'a> {
    pub(super) fn new(
        declarations: &'a crate::hir::DeclarationIndex,
        element: &'a ResolvedType,
    ) -> Self {
        Self {
            declarations,
            element,
            admitted: false,
            shape: None,
        }
    }

    pub(super) fn admits(&mut self, value: &Value) -> bool {
        let Value::Record(row) = value else {
            return element_value_matches_type(self.declarations, value, self.element);
        };
        // A shape costs copies, so a single row does without one.
        if self.admitted && self.shape.is_none() {
            self.shape = super::vec_field::RowShape::of(self.declarations, self.element);
        }
        if let Some(shape) = &self.shape {
            return shape.holds(row);
        }
        self.admitted = element_value_matches_type(self.declarations, value, self.element);
        self.admitted
    }
}

/// Whether every one of `values` is an element of the type `element`.
pub(super) fn elements_match_type(
    declarations: &crate::hir::DeclarationIndex,
    values: &[Value],
    element: &ResolvedType,
) -> bool {
    let mut check = ElementCheck::new(declarations, element);
    values.iter().all(|value| check.admits(value))
}

/// The part of [`element_value_matches_type`] that a record decides, once its
/// declaration is known to be admitted with exactly `fields`.
pub(super) fn record_matches_fields(
    declarations: &crate::hir::DeclarationIndex,
    record: &OwnedRecordValue,
    declaration: &crate::hir::DeclarationId,
    fields: &[crate::hir::ResolvedFieldDeclaration],
) -> bool {
    record.record == *declaration
        && fields.len() == record.fields.len()
        && fields.iter().all(|field| {
            record.fields.get(&field.id).is_some_and(|value| {
                scalar_value_matches_type(value, &field.ty)
                    || row_matches_type(value, &field.ty)
                    || record_rows_match_type(declarations, value, &field.ty)
            })
        })
}

pub(super) fn normalize_vec(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        crate::vec_ops::STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned bounded Vec status table is valid")
}

impl Evaluator<'_> {
    /// The declarations do not change during an evaluation, so what they admit
    /// is asked once for each record that an operation names.
    fn vec_operation_is_admitted(
        &mut self,
        op: crate::vec_ops::VecOp,
        element: &ResolvedType,
    ) -> bool {
        let address = element as *const ResolvedType as usize;
        let known = &self.frame_facts.vec_operations;
        if known
            .get(&address)
            .is_some_and(|(known, of)| *known == op && of == element)
        {
            return true;
        }
        let admitted = crate::hir::owned_leaf_collection::vec_operation_admitted(
            self.declarations,
            op,
            element,
        );
        if admitted && matches!(element, ResolvedType::Nominal { .. }) {
            self.frame_facts
                .vec_operations
                .insert(address, (op, element.clone()));
        }
        admitted
    }

    /// Whether `value` is an element of the type `element` of the program. The
    /// declarations are asked for the first one at each address, and each row is
    /// checked against them.
    pub(super) fn element_is_authentic(&mut self, element: &ResolvedType, value: &Value) -> bool {
        let address = element as *const ResolvedType as usize;
        if let Value::Record(row) = value {
            let known = self.frame_facts.row_shapes.get(&address);
            if let Some(shape) = known.filter(|shape| shape.is_of(element)) {
                return shape.holds(row);
            }
        }
        let authentic = element_value_matches_type(self.declarations, value, element);
        if authentic && matches!(value, Value::Record(_)) {
            if let Some(shape) = super::vec_field::RowShape::of(self.declarations, element) {
                self.frame_facts.row_shapes.insert(address, shape);
            }
        }
        authentic
    }

    pub(super) fn evaluate_vec_op(
        &mut self,
        expression: &ResolvedExpr,
        op: crate::vec_ops::VecOp,
        identity: &str,
        type_arguments: &[ResolvedType],
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.charge()?;
        let declarations = self.declarations;
        let element = type_arguments
            .first()
            .filter(|element| {
                type_arguments.len() == 1 && self.vec_operation_is_admitted(op, element)
            })
            .ok_or(Flow::Guard("invalid compiler-owned bounded Vec type"))?
            .clone();
        if op == crate::vec_ops::VecOp::SortBy
            && crate::vec_ops::sort_keys::replay(declarations, &element, identity).is_none()
        {
            return Err(Flow::Guard("forged explicit Vec sort descriptor"));
        }
        if op == crate::vec_ops::VecOp::UniqueBy
            && (crate::vec_ops::field_unique::inspect(expression).is_none()
                || !crate::vec_ops::field_unique::arguments(args, &element)
                || crate::vec_ops::field_unique::replay(declarations, &element, identity).is_none())
        {
            return Err(Flow::Guard("forged borrowed field uniqueness descriptor"));
        }
        if op == crate::vec_ops::VecOp::UpdateField {
            let (_, field) =
                crate::vec_ops::field_update::position(declarations, &element, identity)
                    .ok_or(Flow::Guard("forged scalar field update descriptor"))?;
            if !crate::vec_ops::field_update::arguments(args, &element, &field) {
                return Err(Flow::Guard("forged scalar field update operands"));
            }
        }
        let mut values = Vec::with_capacity(args.len());
        for (index, argument) in args.iter().enumerate() {
            if index == 0
                && matches!(
                    op,
                    crate::vec_ops::VecOp::Len
                        | crate::vec_ops::VecOp::Capacity
                        | crate::vec_ops::VecOp::Get
                        | crate::vec_ops::VecOp::CloneAt
                        | crate::vec_ops::VecOp::UniqueBy
                        | crate::vec_ops::VecOp::Cell
                        | crate::vec_ops::VecOp::RowLen
                )
            {
                self.charge()?;
                values.push(self.borrow_nominal_call_argument(environment, argument)?);
            } else {
                values.push(self.evaluate(argument, environment, depth)?);
            }
        }
        match op {
            crate::vec_ops::VecOp::UpdateField => {
                self.update_owned_vec_field(&element, identity, values)
            }
            crate::vec_ops::VecOp::StrAt => Err(Flow::Guard(
                "String-slot operation requires exact borrowed call dispatch",
            )),
            crate::vec_ops::VecOp::CloneAt => {
                self.clone_owned_vec_element(&type_arguments[0], &values)
            }
            crate::vec_ops::VecOp::Cell | crate::vec_ops::VecOp::RowLen => {
                self.read_row(&element, op, &values)
            }
            crate::vec_ops::VecOp::SortOwned => self.sort_owned_vec_elements(&element, values),
            crate::vec_ops::VecOp::SortBy => self.sort_record_vec_by(&element, identity, values),
            crate::vec_ops::VecOp::UniqueBy => {
                self.unique_record_vec_by(&element, identity, values)
            }
            crate::vec_ops::VecOp::WithCapacity => {
                let [Value::Usize(capacity)] = values.as_slice() else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                let capacity = usize::try_from(*capacity).map_err(|_| {
                    Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE))
                })?;
                if capacity
                    > crate::hir::owned_leaf_collection::capacity(declarations, &element) as usize
                {
                    return Err(Flow::Failure(normalize_vec(
                        crate::vec_ops::ALLOCATION_FAILURE_CODE,
                    )));
                }
                let mut elements = Vec::new();
                if elements.try_reserve_exact(capacity).is_err() {
                    return Err(Flow::Failure(normalize_vec(
                        crate::vec_ops::ALLOCATION_FAILURE_CODE,
                    )));
                }
                Ok(Value::Vec(Arc::new(OwnedVecValue {
                    element,
                    values: elements,
                    capacity,
                    generation: 1,
                })))
            }
            crate::vec_ops::VecOp::Push => {
                let mut values = values.into_iter();
                let (Some(Value::Vec(vector)), Some(value), None) =
                    (values.next(), values.next(), values.next())
                else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                if vector.element != element
                    || !self.element_is_authentic(&type_arguments[0], &value)
                {
                    return Err(Flow::Guard("forged bounded Vec element type"));
                }
                let mut vector = Arc::try_unwrap(vector)
                    .map_err(|_| Flow::Guard("aliased owned bounded Vec carrier"))?;
                if vector.values.len() == vector.capacity {
                    self.note_operands(format!(
                        "length {}, capacity {}",
                        vector.values.len(),
                        vector.capacity
                    ));
                    return Err(Flow::Failure(normalize_vec(crate::vec_ops::PUSH_FULL_CODE)));
                }
                self.fused.publish(expression, &value)?;
                vector.values.push(value);
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("bounded Vec generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::ReserveExact | crate::vec_ops::VecOp::ReserveOwned => {
                let mut values = values.into_iter();
                let (Some(Value::Vec(vector)), Some(Value::Usize(additional)), None) =
                    (values.next(), values.next(), values.next())
                else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                if vector.element != element {
                    return Err(Flow::Guard("forged bounded Vec element type"));
                }
                let target = u64::try_from(vector.values.len())
                    .ok()
                    .and_then(|len| len.checked_add(additional))
                    .map(|required| required.max(vector.capacity as u64))
                    .filter(|target| {
                        *target
                            <= crate::hir::owned_leaf_collection::capacity(declarations, &element)
                    })
                    .and_then(|target| usize::try_from(target).ok())
                    .ok_or_else(|| {
                        Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE))
                    })?;
                if element == ResolvedType::Bytes
                    && u64::try_from(target)
                        .ok()
                        .and_then(|capacity| {
                            capacity.checked_mul(crate::vec_ops::OWNED_PAYLOAD_BYTES_PER_ELEMENT)
                        })
                        .is_none_or(|charge| charge > crate::vec_ops::MAX_OWNED_PAYLOAD_BYTES)
                {
                    return Err(Flow::Failure(normalize_vec(
                        crate::vec_ops::ALLOCATION_FAILURE_CODE,
                    )));
                }
                let mut vector = Arc::try_unwrap(vector)
                    .map_err(|_| Flow::Guard("aliased owned bounded Vec carrier"))?;
                if target > vector.values.capacity()
                    && vector
                        .values
                        .try_reserve_exact(target - vector.values.len())
                        .is_err()
                {
                    return Err(Flow::Failure(normalize_vec(
                        crate::vec_ops::ALLOCATION_FAILURE_CODE,
                    )));
                }
                vector.capacity = target;
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("bounded Vec generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::Set | crate::vec_ops::VecOp::Replace => {
                let mut values = values.into_iter();
                let (Some(Value::Vec(vector)), Some(Value::Usize(index)), Some(value), None) =
                    (values.next(), values.next(), values.next(), values.next())
                else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                if vector.element != element
                    || !self.element_is_authentic(&type_arguments[0], &value)
                {
                    return Err(Flow::Guard("forged bounded Vec element type"));
                }
                let index = usize::try_from(index)
                    .ok()
                    .filter(|index| *index < vector.values.len())
                    .ok_or_else(|| self.index_failure(index, vector.values.len()))?;
                let mut vector = Arc::try_unwrap(vector)
                    .map_err(|_| Flow::Guard("aliased owned bounded Vec carrier"))?;
                self.fused.preflight_value(&vector.values[index])?;
                self.fused.settle_value(&mut vector.values[index])?;
                vector.values[index] = value;
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("bounded Vec generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::Sort => {
                let Value::Vec(vector) = values
                    .into_iter()
                    .next()
                    .ok_or(Flow::Guard("missing Vec sort owner"))?
                else {
                    return Err(Flow::Guard("invalid Vec sort carrier"));
                };
                if vector.element != element
                    || !(crate::vec_ops::resolved_element_is_admitted(&element)
                        || crate::hir::copy_record_collection::admitted(declarations, &element))
                    || !elements_match_type(declarations, &vector.values, &element)
                {
                    return Err(Flow::Guard("forged Vec sort element type"));
                }
                let mut vector =
                    Arc::try_unwrap(vector).map_err(|_| Flow::Guard("aliased Vec sort owner"))?;
                if let Some(fields) =
                    crate::hir::copy_record_collection::fields(declarations, &element)
                {
                    vector.values.sort_by(|a, b| {
                        let (Value::Record(a), Value::Record(b)) = (a, b) else {
                            unreachable!("record values authenticated above")
                        };
                        fields
                            .iter()
                            .map(|field| compare_scalar(&a.fields[&field.id], &b.fields[&field.id]))
                            .find(|order| !order.is_eq())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                } else {
                    vector.values.sort_unstable_by(compare_scalar);
                }
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("Vec sort generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::Clear => {
                let [Value::Vec(vector)] = values.as_slice() else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                if vector.element != element {
                    return Err(Flow::Guard("forged bounded Vec element type"));
                }
                // The `as_slice()` match above already proved the sole value
                // is `Value::Vec`; this re-destructures the owned `Value` (an
                // owned `Vec::into_iter().next()` cannot itself change
                // variant). Guarded rather than `unreachable!()` per
                // `docs/OWNED-RECORD-COLLECTION-ELEMENT-V1.md` (backend
                // hazard): a clean diagnostic, never a panic, if a future
                // admission widening or refactor ever invalidates that proof.
                let Value::Vec(vector) = values.into_iter().next().unwrap() else {
                    return Err(Flow::Guard("validated Vec clear carrier changed variant"));
                };
                let mut vector = Arc::try_unwrap(vector)
                    .map_err(|_| Flow::Guard("aliased owned bounded Vec carrier"))?;
                for value in &vector.values {
                    self.fused.preflight_value(value)?;
                }
                for value in &mut vector.values {
                    self.fused.settle_value(value)?;
                }
                vector.values.clear();
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("bounded Vec generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::Pop => {
                let Some(Value::Vec(vector)) = values.into_iter().next() else {
                    return Err(Flow::Guard(
                        "ill-typed compiler-owned bounded Vec operation",
                    ));
                };
                if vector.element != element {
                    return Err(Flow::Guard("forged bounded Vec element type"));
                }
                if vector.values.is_empty() {
                    return Err(self.index_failure(0, 0));
                }
                let mut vector = Arc::try_unwrap(vector)
                    .map_err(|_| Flow::Guard("aliased owned bounded Vec carrier"))?;
                if let Some(last) = vector.values.last_mut() {
                    self.fused.preflight_value(last)?;
                    self.fused.settle_value(last)?;
                }
                vector.values.pop();
                vector.generation = vector
                    .generation
                    .checked_add(1)
                    .ok_or(Flow::Guard("bounded Vec generation overflowed"))?;
                Ok(Value::Vec(Arc::new(vector)))
            }
            crate::vec_ops::VecOp::Len => match values.as_slice() {
                [Value::Vec(vector)] if vector.element == element => {
                    Ok(Value::Usize(vector.values.len() as u64))
                }
                _ => Err(Flow::Guard(
                    "ill-typed compiler-owned bounded Vec operation",
                )),
            },
            crate::vec_ops::VecOp::Capacity => match values.as_slice() {
                [Value::Vec(vector)] if vector.element == element => {
                    Ok(Value::Usize(vector.capacity as u64))
                }
                _ => Err(Flow::Guard(
                    "ill-typed compiler-owned bounded Vec operation",
                )),
            },
            crate::vec_ops::VecOp::Get => match values.as_slice() {
                [Value::Vec(vector), Value::Usize(index)] if vector.element == element => {
                    let value = usize::try_from(*index)
                        .ok()
                        .and_then(|index| vector.values.get(index))
                        .ok_or_else(|| self.index_failure(*index, vector.values.len()))?;
                    self.clone_value(value)
                }
                _ => Err(Flow::Guard(
                    "ill-typed compiler-owned bounded Vec operation",
                )),
            },
        }
    }
}

impl Evaluator<'_> {
    /// `vec_cell` and `vec_row_len`: the row bound is checked before the column.
    fn read_row(
        &mut self,
        element: &ResolvedType,
        op: crate::vec_ops::VecOp,
        values: &[Value],
    ) -> Result<Value, Flow> {
        let [Value::Vec(grid), Value::Usize(row), column @ ..] = values else {
            return Err(Flow::Guard("invalid nested Vec read operands"));
        };
        if grid.element != *element {
            return Err(Flow::Guard("forged nested Vec element type"));
        }
        let row = usize::try_from(*row)
            .ok()
            .and_then(|row| grid.values.get(row))
            .ok_or_else(|| self.index_failure(*row, grid.values.len()))?;
        let Value::Vec(cells) = row else {
            return Err(Flow::Guard("forged nested Vec row"));
        };
        // `push` and `set` checked every cell of the row they stored.
        if !crate::vec_ops::resolved_copy_vec(element)
            || !crate::vec_ops::resolved_vec_matches(element, &cells.element)
        {
            return Err(Flow::Guard("forged nested Vec row"));
        }
        match (op, column) {
            (crate::vec_ops::VecOp::RowLen, []) => Ok(Value::Usize(cells.values.len() as u64)),
            (crate::vec_ops::VecOp::Cell, [Value::Usize(column)]) => usize::try_from(*column)
                .ok()
                .and_then(|column| cells.values.get(column))
                .filter(|cell| scalar_value_matches_type(cell, &cells.element))
                .and_then(copy_scalar)
                .ok_or_else(|| self.index_failure(*column, cells.values.len())),
            _ => Err(Flow::Guard("invalid nested Vec read operands")),
        }
    }
}

/// The exact bits of one Copy scalar; `None` for every other value.
pub(super) fn copy_scalar(value: &Value) -> Option<Value> {
    Some(match value {
        Value::Int(value) => Value::Int(*value),
        Value::Uint32(value) => Value::Uint32(*value),
        Value::Int32(value) => Value::Int32(*value),
        Value::Uint8(value) => Value::Uint8(*value),
        Value::Usize(value) => Value::Usize(*value),
        Value::Char(value) => Value::Char(*value),
        Value::Float32(value) => Value::Float32(*value),
        Value::Float64(value) => Value::Float64(*value),
        Value::Bool(value) => Value::Bool(*value),
        _ => return None,
    })
}

fn compare_scalar(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Int32(a), Value::Int32(b)) => a.cmp(b),
        (Value::Uint8(a), Value::Uint8(b)) => a.cmp(b),
        (Value::Usize(a), Value::Usize(b)) => a.cmp(b),
        (Value::Char(a), Value::Char(b)) => a.cmp(b),
        (Value::Float32(a), Value::Float32(b)) => a.total_cmp(b),
        (Value::Float64(a), Value::Float64(b)) => a.total_cmp(b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => std::cmp::Ordering::Equal, // only authenticated scalar leaves reach this helper
    }
}
