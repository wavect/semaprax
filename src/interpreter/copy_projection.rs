//! Projections of bounded Copy temporaries and freshly constructed text records.
use super::*;
use crate::hir::{OwnershipMode, ResolvedProgram};

pub(super) fn admitted(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Project { base, field } = &expression.kind else {
        return false;
    };
    let index = &program.declarations;
    let fresh_text = matches!(&base.kind, ResolvedExprKind::ConstructRecord { .. })
        && base.ownership == OwnershipMode::Own
        && hir::owned_text_record::admitted(&base.ty, index);
    let result_mode = if expression.ty == ResolvedType::String {
        OwnershipMode::Own
    } else {
        OwnershipMode::Value
    };
    (base.ownership == OwnershipMode::Value || fresh_text)
        && expression.ownership == result_mode
        && projection_fields(index, &base.ty, fresh_text).is_some_and(|fields| {
            fields
                .iter()
                .any(|item| item.id == *field && item.ty == expression.ty)
        })
}

/// An upcast of a Copy class. It reads the inherited members and leaves the
/// source as it is.
pub(super) fn upcast_admitted(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Upcast { source } = &expression.kind else {
        return false;
    };
    source.ownership == OwnershipMode::Value
        && expression.ownership == OwnershipMode::Value
        && program
            .declarations
            .type_facts(&source.ty)
            .is_some_and(|facts| facts.copy && !facts.needs_drop)
}

// Keep this admission local to a field read; the collection profile accepts
// only identified records. Identities are internal to one evaluation, so a
// record or class written without `@id` reads like any other (#2909).
fn projection_fields<'a>(
    index: &'a hir::DeclarationIndex,
    ty: &ResolvedType,
    fresh_text: bool,
) -> Option<&'a [hir::ResolvedFieldDeclaration]> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    let owner = index.declaration(declaration)?;
    if !matches!(
        owner.kind,
        hir::DeclarationKind::Record | hir::DeclarationKind::Class
    ) || owner.identity_origin == hir::IdentityOrigin::CompilerOwned
        || !arguments.is_empty()
        || !index.type_parameters(declaration)?.is_empty()
    {
        return None;
    }
    let fields = index.record_fields(declaration)?;
    // A nested Copy record is already a bounded interpreter carrier.
    // Keep classes, owned text temporaries and collection elements on their
    // existing profiles. The caller still authenticates the selected field.
    if !fresh_text
        && owner.kind == hir::DeclarationKind::Record
        && (1..=hir::copy_record_collection::MAX_FIELDS).contains(&fields.len())
        && fields
            .iter()
            .any(|field| matches!(field.ty, ResolvedType::Nominal { .. }))
        && index
            .type_facts(ty)
            .is_some_and(|facts| facts.copy && !facts.needs_drop)
        && super::record_construction_is_admitted(index, ty)
    {
        return Some(fields);
    }
    ((1..=hir::copy_record_collection::MAX_FIELDS).contains(&fields.len())
        && fields.iter().all(|item| {
            crate::vec_ops::resolved_element_is_admitted(&item.ty)
                || (fresh_text && item.ty == ResolvedType::String)
        }))
    .then_some(fields)
}

impl Evaluator<'_> {
    pub(super) fn evaluate_copy_projection(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ResolvedExprKind::Project { base, field } = &expression.kind else {
            return Err(Flow::Guard("Copy projection shape"));
        };
        let Value::Record(record) = self.evaluate(base, environment, depth)? else {
            return Err(Flow::Guard("Copy projection carrier"));
        };
        // A constructor produces a fresh carrier. Move its selected value,
        // dropping the remaining strings without charging for a second copy.
        if base.ownership == OwnershipMode::Own {
            return Arc::try_unwrap(record)
                .map_err(|_| Flow::Guard("shared temporary record"))?
                .fields
                .remove(field)
                .ok_or(Flow::Guard("missing temporary field"));
        }
        let value = record
            .fields
            .iter()
            .find(|(id, _)| *id == field)
            .map(|(_, value)| value)
            .ok_or(Flow::Guard("Copy projection field"))?;
        self.clone_value(value)
    }
    pub(super) fn evaluate_copy_upcast(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ResolvedExprKind::Upcast { source } = &expression.kind else {
            return Err(Flow::Guard("Copy upcast shape"));
        };
        let ResolvedType::Nominal { declaration, .. } = &expression.ty else {
            return Err(Flow::Guard("Copy upcast type"));
        };
        let Value::Record(record) = self.evaluate(source, environment, depth)? else {
            return Err(Flow::Guard("Copy upcast carrier"));
        };
        let declarations = self.declarations;
        let members = declarations
            .record_fields(declaration)
            .ok_or(Flow::Guard("Copy upcast ancestor"))?;
        let mut fields = FieldMap::with_capacity(members.len());
        for member in members {
            let value = record
                .fields
                .get(&member.id)
                .ok_or(Flow::Guard("Copy upcast member"))?;
            fields.insert(member.id.clone(), self.clone_value(value)?);
        }
        Ok(Value::Record(Arc::new(OwnedRecordValue {
            record: declaration.clone(),
            fields,
        })))
    }
}
