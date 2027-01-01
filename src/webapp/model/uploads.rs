//! Stored `Bytes` fields. Every one needs an explicit compile-time bound, and
//! only rules and computed fields may borrow its contents.
use super::{shape_error, translate::Bound, Entity, Function, Kind, Program, Translator, Ty};
use crate::ast::{ExprKind, Param, ParamMode, Type};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeMap;

pub(super) const HELP: &str = "use a pure zero-argument <entity>_uploads returning a direct <RecordName>Uploads literal with one i64 byte bound from 1 to 1048576 per stored Bytes field, and at most 4 such fields";

const MAX_BYTES: i64 = 1 << 20;
const MAX_FIELDS: usize = 4;

/// The declared bounds by field name.
pub(super) fn bounds(
    function: &Function,
    owner: &Entity,
) -> Result<BTreeMap<String, u32>, Vec<Diagnostic>> {
    let invalid = |reason: &str| {
        vec![shape_error(
            format!("invalid uploads `{}`: {reason}", function.name),
            function.name_span,
            HELP,
        )]
    };
    if !function.params.is_empty() {
        return Err(invalid("expected no parameters"));
    }
    let stored = owner
        .fields
        .iter()
        .filter(|field| matches!(field.ty, Ty::Upload(_)))
        .count();
    if stored == 0 || stored > MAX_FIELDS {
        return Err(invalid("expected one to four stored Bytes fields"));
    }
    let mut bounds = BTreeMap::new();
    for field in Translator::constructor(function, "uploads")? {
        let ExprKind::Int(bound) = field.value.kind else {
            return Err(invalid("a bound must be an i64 literal"));
        };
        if !(1..=MAX_BYTES).contains(&bound) {
            return Err(invalid("a bound must be from 1 to 1048576 bytes"));
        }
        if !owner
            .fields
            .iter()
            .any(|f| f.name == field.name && matches!(f.ty, Ty::Upload(_)))
        {
            return Err(invalid("a bound must name a stored Bytes field"));
        }
        if bounds.insert(field.name.clone(), bound as u32).is_some() {
            return Err(invalid("repeated field"));
        }
    }
    if bounds.len() != stored {
        return Err(invalid("a stored Bytes field has no bound"));
    }
    Ok(bounds)
}

/// An undeclared bound is an error, never a default.
pub(super) fn require_bounds(
    program: &Program,
    entities: &[Entity],
) -> Result<(), Vec<Diagnostic>> {
    let errors: Vec<_> = entities
        .iter()
        .filter(|entity| entity.fields.iter().any(|f| f.ty == Ty::Upload(0)))
        .map(|entity| {
            let span = program
                .types
                .iter()
                .find(|declaration| declaration.name == entity.name)
                .map(|declaration| declaration.name_span)
                .unwrap_or_default();
            shape_error(
                format!("record `{}` has a Bytes field without a bound", entity.name),
                span,
                HELP,
            )
        })
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// A rule or computed field reads an upload as `<field>: borrow Slice<u8>`.
pub(super) fn bind(param: &Param, kind: &Kind, entity: &Entity) -> Option<Bound> {
    if !matches!(kind, Kind::Valid | Kind::Computed)
        || param.mode != ParamMode::Borrow
        || param.ty != Type::SliceU8
        || !entity
            .fields
            .iter()
            .any(|f| f.name == param.name && matches!(f.ty, Ty::Upload(_)))
    {
        return None;
    }
    Some(Bound {
        name: param.name.clone(),
        js: format!("rt.uploadView(r.{})", param.name),
        ty: Ty::ByteView,
        field: true,
    })
}
