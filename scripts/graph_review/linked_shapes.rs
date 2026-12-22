//! Opt-in projection of bounded, explicitly identified Copy data.
use super::{hir, json, ty, IdentityOrigin, ResolvedExpr, ResolvedProgram, Value, E, T};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Shapes {
    pub(super) types: BTreeMap<String, Value>,
    field_ids: BTreeSet<String>,
}

impl Shapes {
    pub(super) fn shape<'a>(&'a self, t: &'a T) -> Option<&'a str> {
        match t {
            T::Nominal {
                declaration,
                arguments,
            } if arguments.is_empty() && self.types.contains_key(declaration.as_str()) => {
                Some(declaration.as_str())
            }
            _ => None,
        }
    }

    pub(super) fn expr(&self, e: &ResolvedExpr, depth: usize, budget: &mut usize) -> Option<Value> {
        let id = e.id.as_str();
        let child =
            |e: &ResolvedExpr, budget: &mut usize| super::expr(e, depth + 1, budget, Some(self));
        let initializers = |fields: &[hir::ResolvedFieldInitializer], budget: &mut usize| {
            fields
                .iter()
                .map(|f| json!({"field": f.field.as_str(), "value": child(&f.value, budget)}))
                .collect::<Vec<_>>()
        };
        let node = match &e.kind {
            E::Place(p) => {
                let mut path = Vec::new();
                for projection in &p.projections {
                    match projection {
                        hir::PlaceProjection::Field(f) if self.field_ids.contains(f.as_str()) => {
                            path.push(f.as_str());
                        }
                        _ => return None,
                    }
                }
                json!({"id": id, "kind": "place", "root": p.root.as_str(), "fields": path})
            }
            E::ConstructRecord { record, fields } if fields.len() < *budget => {
                json!({"id": id, "kind": "record", "type": record.as_str(),
                    "fields": initializers(fields, budget)})
            }
            E::UpdateRecord {
                record,
                base,
                fields,
            } if fields.len() < *budget => {
                let base = child(base, budget);
                json!({"id": id, "kind": "update", "type": record.as_str(),
                    "base": base, "fields": initializers(fields, budget)})
            }
            E::ConstructVariant {
                variant,
                case,
                fields,
            } if fields.len() < *budget => {
                json!({"id": id, "kind": "variant", "type": variant.as_str(),
                    "case": case.as_str(), "fields": initializers(fields, budget)})
            }
            E::Project { base, field }
                if self.field_ids.contains(field.as_str()) && self.shape(&base.ty).is_some() =>
            {
                json!({"id": id, "kind": "project", "base": child(base,budget), "field":field.as_str()})
            }
            E::Match {
                mode: hir::ResolvedMatchMode::Value,
                scrutinee,
                arms,
            } if arms.len() < *budget && ty(&scrutinee.ty) == Some("scalar") => {
                let mut rows = Vec::new();
                for arm in arms {
                    let pattern = scalar_pattern(&arm.pattern)?;
                    rows.push(json!({"pattern":pattern,
                        "guard":arm.guard.as_ref().map(|g| child(g, budget)),
                        "value":child(&arm.value, budget)}));
                }
                json!({"id":id,"kind":"scalar_match",
                    "scrutinee":child(scrutinee,budget),"arms":rows})
            }
            E::Match {
                mode: hir::ResolvedMatchMode::Value,
                scrutinee,
                arms,
            } if arms.len() < *budget
                && super::shape(&e.ty, Some(self)).is_some()
                && self.shape(&scrutinee.ty).is_some() =>
            {
                let name = self.shape(&scrutinee.ty)?;
                if self.types[name]["kind"] != "variant" {
                    return None;
                }
                let scrutinee = child(scrutinee, budget);
                let mut rows = Vec::new();
                for arm in arms {
                    let (case, bindings) = match &arm.pattern {
                        hir::ResolvedMatchPattern::Variant { case, fields, .. } => {
                            let bindings = fields.iter().map(|f| {
                                json!({"field": f.field.as_str(),"binding": f.binding.id.as_str()})
                            }).collect::<Vec<_>>();
                            (Some(case.as_str()), bindings)
                        }
                        hir::ResolvedMatchPattern::Wildcard => (None, vec![]),
                        _ => return None,
                    };
                    let guard = arm.guard.as_ref().map(|g| child(g, budget));
                    rows.push(json!({"case": case, "bindings":bindings,
                        "guard":guard, "value":child(&arm.value,budget)}));
                }
                json!({"id": id, "kind": "match", "scrutinee": scrutinee, "arms": rows})
            }
            _ => return None,
        };
        Some(node)
    }

    pub(super) fn new(program: &ResolvedProgram) -> Result<Self, String> {
        let explicit: BTreeSet<_> = program
            .declarations
            .declarations()
            .filter(|d| d.identity_origin == IdentityOrigin::Explicit)
            .map(|d| d.id.as_str())
            .collect();
        let all: BTreeSet<_> = program
            .declarations
            .declarations()
            .map(|d| d.id.as_str())
            .collect();
        let mut candidates = BTreeMap::new();
        for t in &program.types {
            if matches!(t.id.as_str(), "scalar" | "function")
                || !explicit.contains(t.id.as_str())
                || !t.type_parameters.is_empty()
                || all.contains(format!("{}#invariant", t.id.as_str()).as_str())
            {
                continue;
            }
            let mut field_types = BTreeMap::new();
            let mut valid = true;
            let mut fields_for = |fields: &[hir::ResolvedFieldDeclaration]| {
                let mut ids = Vec::new();
                for f in fields {
                    ids.push(f.id.as_str().to_string());
                    if !explicit.contains(f.id.as_str()) {
                        valid = false;
                    }
                    if ty(&f.ty) != Some("scalar") {
                        if let T::Nominal {
                            declaration,
                            arguments,
                        } = &f.ty
                        {
                            if arguments.is_empty() {
                                field_types.insert(
                                    f.id.as_str().to_string(),
                                    declaration.as_str().to_string(),
                                );
                                continue;
                            }
                        }
                        valid = false;
                    }
                }
                ids
            };
            let mut row = match &t.kind {
                hir::ResolvedTypeDeclarationKind::Record { fields } => {
                    json!({"kind":"record", "fields":fields_for(fields)})
                }
                hir::ResolvedTypeDeclarationKind::Variant { cases } => {
                    let mut cs = BTreeMap::new();
                    for c in cases.iter() {
                        cs.insert(c.id.as_str(), fields_for(&c.fields));
                    }
                    if cases.iter().any(|c| !explicit.contains(c.id.as_str())) {
                        valid = false;
                    }
                    json!({"kind":"variant", "cases":cs})
                }
                _ => continue,
            };
            if !valid {
                continue;
            }
            if !field_types.is_empty() {
                row["field_types"] = json!(field_types.clone());
            }
            candidates.insert(t.id.as_str().to_string(), (row, field_types));
        }
        // Bottom-up admission rejects cycles, unavailable types and paths deeper
        // than eight aggregate nodes, independently of declaration order.
        let mut types = BTreeMap::new();
        for _ in 0..8 {
            let ready: Vec<_> = candidates
                .iter()
                .filter(|(_, (_, deps))| deps.values().all(|name| types.contains_key(name)))
                .map(|(name, _)| name.clone())
                .collect();
            if ready.is_empty() {
                break;
            }
            for name in ready {
                let (row, _) = candidates.remove(&name).unwrap();
                types.insert(name, row);
            }
        }
        let mut field_ids = BTreeSet::new();
        for row in types.values() {
            if let Some(fields) = row.get("fields").and_then(Value::as_array) {
                field_ids.extend(fields.iter().filter_map(Value::as_str).map(str::to_string));
            }
            if let Some(cases) = row.get("cases").and_then(Value::as_object) {
                for fields in cases.values().filter_map(Value::as_array) {
                    field_ids.extend(fields.iter().filter_map(Value::as_str).map(str::to_string));
                }
            }
        }
        if types.len() > 4096 || field_ids.len() > 50000 {
            return Err("linked HIR projection limit".into());
        }
        Ok(Self { types, field_ids })
    }
}

fn scalar_pattern(pattern: &hir::ResolvedMatchPattern) -> Option<Value> {
    use hir::{PatternValue as P, ResolvedMatchPattern as M};
    let literal = |p: &P| match p {
        P::Int(v) => json!(v),
        P::Int32(v) => json!(v),
        P::Uint8(v) => json!(v),
        P::Usize(v) => json!(v),
        P::Char(v) => json!(v),
        P::Bool(v) => json!(v),
    };
    Some(match pattern {
        M::Wildcard => json!({"kind":"wildcard"}),
        M::Binding(b) => json!({"kind":"binding", "binding":b.id.as_str()}),
        M::Literal(v) => json!({"kind":"literal", "value":literal(v)}),
        M::Or(items) if !items.is_empty() => {
            let values = items
                .iter()
                .map(|p| match p {
                    M::Literal(v) => Some(literal(v)),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()?;
            json!({"kind":"or", "values":values})
        }
        _ => return None,
    })
}
