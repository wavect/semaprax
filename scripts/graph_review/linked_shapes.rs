//! Opt-in projection of flat, explicitly identified Copy data.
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
            } if arms.len() < *budget && ty(&e.ty) == Some("scalar") => {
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
        let mut types = BTreeMap::new();
        let mut field_ids = BTreeSet::new();
        for t in &program.types {
            if matches!(t.id.as_str(), "scalar" | "function")
                || !explicit.contains(t.id.as_str())
                || !t.type_parameters.is_empty()
                || all.contains(format!("{}#invariant", t.id.as_str()).as_str())
            {
                continue;
            }
            let admissible = |f: &hir::ResolvedFieldDeclaration| {
                explicit.contains(f.id.as_str()) && ty(&f.ty) == Some("scalar")
            };
            match &t.kind {
                hir::ResolvedTypeDeclarationKind::Record { fields }
                    if fields.iter().all(admissible) =>
                {
                    let fs: Vec<_> = fields.iter().map(|f| f.id.as_str()).collect();
                    field_ids.extend(fs.iter().map(|s| (*s).to_string()));
                    types.insert(
                        t.id.as_str().to_string(),
                        json!({"kind":"record","fields":fs}),
                    );
                }
                hir::ResolvedTypeDeclarationKind::Variant { cases }
                    if cases.iter().all(|c| {
                        explicit.contains(c.id.as_str()) && c.fields.iter().all(admissible)
                    }) =>
                {
                    let mut cs = BTreeMap::new();
                    for c in cases.iter() {
                        let fs: Vec<_> = c.fields.iter().map(|f| f.id.as_str()).collect();
                        field_ids.extend(fs.iter().map(|s| (*s).to_string()));
                        cs.insert(c.id.as_str(), fs);
                    }
                    types.insert(
                        t.id.as_str().to_string(),
                        json!({"kind":"variant","cases":cs}),
                    );
                }
                _ => {}
            }
        }
        if types.len() > 4096 || field_ids.len() > 50000 {
            return Err("linked HIR projection limit".into());
        }
        Ok(Self { types, field_ids })
    }
}
