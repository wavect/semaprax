//! Closed, declaration-derived flat Step carrier. No caller supplies a transition.
use super::*;
use crate::hir::{DeclarationId, ResolvedType, ResolvedTypeDeclarationKind};

type StepFieldMapping = Vec<(DeclarationId, DeclarationId)>;

struct StepCase {
    id: DeclarationId,
    role: &'static str,
    fields: StepFieldMapping,
}

pub(super) struct StepShape {
    pub id: DeclarationId,
    cases: Vec<StepCase>,
    state: DeclarationId,
    result: DeclarationId,
}

/// Borrowed checked Step metadata. This view grants no transition or owner.
pub(crate) struct OwnedWaitStepMetadataV8<'a> {
    pub(crate) id: &'a DeclarationId,
    pub(crate) state: &'a DeclarationId,
    pub(crate) result: &'a DeclarationId,
    shape: &'a StepShape,
}
pub(crate) struct OwnedWaitStepCaseMetadataV8<'a> {
    pub(crate) id: &'a DeclarationId,
    pub(crate) role: &'static str,
    pub(crate) fields: &'a [(DeclarationId, DeclarationId)],
}
impl<'a> OwnedWaitStepMetadataV8<'a> {
    pub(crate) fn cases(&self) -> impl Iterator<Item = OwnedWaitStepCaseMetadataV8<'a>> + 'a {
        self.shape
            .cases
            .iter()
            .map(|case| OwnedWaitStepCaseMetadataV8 {
                id: &case.id,
                role: case.role,
                fields: &case.fields,
            })
    }
}

impl StepShape {
    pub(super) fn owned_wait_metadata(&self) -> OwnedWaitStepMetadataV8<'_> {
        OwnedWaitStepMetadataV8 {
            id: &self.id,
            state: &self.state,
            result: &self.result,
            shape: self,
        }
    }

    pub(super) fn bind(
        program: &hir::ResolvedProgram,
        id: &str,
        state: &str,
        result: &str,
    ) -> Result<Self, Vec<Diagnostic>> {
        let persistent = |id: &DeclarationId| {
            program
                .declarations
                .declaration(id)
                .is_some_and(|d| d.identity_origin.is_persistent())
        };
        let declared = program
            .types
            .iter()
            .find(|d| d.id.as_str() == id)
            .ok_or_else(|| vec![bad("step.identity")])?;
        if !declared.type_parameters.is_empty()
            || !persistent(&declared.id)
            || id == state
            || id == result
        {
            return Err(vec![bad("step.identity")]);
        }
        let ResolvedTypeDeclarationKind::Variant { cases } = &declared.kind else {
            return Err(vec![bad("step.variant")]);
        };
        if cases.len() != 4 {
            return Err(vec![bad("step.cases")]);
        }
        // Defer missing-record errors until the corresponding case has
        // passed its own identity checks. Suspend reuses Continue's record.
        let lookup = |id: &str| program.types.iter().find(|ty| ty.id.as_str() == id);
        let state = lookup(state);
        let result = lookup(result);
        let missing_record = || vec![bad("step.record")];
        let mut mapped = Vec::with_capacity(cases.len());
        for name in ["Continue", "Complete", "Suspend", "Fail"] {
            let case = cases
                .iter()
                .find(|c| c.name == name)
                .ok_or_else(|| vec![bad("step.case")])?;
            if !persistent(&case.id) || case.fields.iter().any(|f| !persistent(&f.id)) {
                return Err(vec![bad("step.field.identity")]);
            }
            let mut fields = Vec::new();
            if name == "Fail" {
                if case.fields.len() != 1 || case.fields[0].ty != ResolvedType::I64 {
                    return Err(vec![bad("step.fail.code")]);
                }
                fields.push((case.fields[0].id.clone(), case.fields[0].id.clone()));
            } else {
                let record =
                    if name == "Complete" { result } else { state }.ok_or_else(missing_record)?;
                let ResolvedTypeDeclarationKind::Record {
                    fields: target_fields,
                } = &record.kind
                else {
                    return Err(vec![bad("step.record")]);
                };
                if target_fields.len() != case.fields.len() || target_fields.is_empty() {
                    return Err(vec![bad("step.field.count")]);
                }
                for (source, target) in case.fields.iter().zip(target_fields) {
                    if source.ty != target.ty
                        || !matches!(
                            source.ty,
                            ResolvedType::Bytes
                                | ResolvedType::Bool
                                | ResolvedType::I32
                                | ResolvedType::I64
                                | ResolvedType::U8
                                | ResolvedType::Usize
                        )
                    {
                        return Err(vec![bad("step.field.type")]);
                    }
                    fields.push((source.id.clone(), target.id.clone()));
                }
            }
            mapped.push(StepCase {
                id: case.id.clone(),
                role: name,
                fields,
            });
        }
        Ok(Self {
            id: declared.id.clone(),
            cases: mapped,
            state: state.ok_or_else(missing_record)?.id.clone(),
            result: result.ok_or_else(missing_record)?.id.clone(),
        })
    }

    pub(super) fn canonical_json(&self) -> String {
        let cases: Vec<_> = self
            .cases
            .iter()
            .map(|case| {
                let fields: Vec<_> = case
                    .fields
                    .iter()
                    .map(|(source, target)| {
                        format!(
                            "{{\"source\":{},\"target\":{}}}",
                            quote_json(source.as_str()),
                            quote_json(target.as_str())
                        )
                    })
                    .collect();
                format!(
                    "{{\"role\":{},\"case\":{},\"fields\":[{}]}}",
                    quote_json(case.role),
                    quote_json(case.id.as_str()),
                    fields.join(",")
                )
            })
            .collect();
        format!(
            "{{\"type\":{},\"state\":{},\"result\":{},\"cases\":[{}]}}",
            quote_json(self.id.as_str()),
            quote_json(self.state.as_str()),
            quote_json(self.result.as_str()),
            cases.join(",")
        )
    }

    pub(super) fn decode(
        &self,
        value: RetainedValue,
    ) -> Result<(&'static str, RetainedValue), Vec<Diagnostic>> {
        let RetainedValue::Variant(value) = value else {
            return Err(vec![bad("step.value")]);
        };
        if value.variant != self.id {
            return Err(vec![bad("step.value.identity")]);
        }
        let case = self
            .cases
            .iter()
            .find(|case| case.id == value.case)
            .ok_or_else(|| vec![bad("step.value.case")])?;
        if value.fields.len() != case.fields.len() {
            return Err(vec![bad("step.value.fields")]);
        }
        let mut fields = Vec::new();
        for (source, target) in &case.fields {
            let matches: Vec<_> = value.fields.iter().filter(|f| f.field == *source).collect();
            if matches.len() != 1 {
                return Err(vec![bad("step.value.field")]);
            }
            fields.push(RetainedField {
                field: target.clone(),
                value: matches[0].value.clone(),
            });
        }
        if case.role == "Fail" {
            return Ok((case.role, fields.remove(0).value));
        }
        Ok((
            case.role,
            RetainedValue::Record(RetainedRecord {
                record: if case.role == "Complete" {
                    self.result.clone()
                } else {
                    self.state.clone()
                },
                fields,
            }),
        ))
    }
}
