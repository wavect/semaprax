//! The source text that one intention gives, before any build.
//!
//! `apply` builds the sources that this step returns, twice. The source review
//! runs the same step again and compares the texts, so it needs no build.
use super::*;

/// What one intention changed, and the complete canonical sources after it.
pub(super) struct Derivation {
    pub(super) sources: Vec<SemanticWorkspaceSource>,
    pub(super) summary: intent::IntentSummary,
    pub(super) addition: Option<declaration::DeclarationAddition>,
    pub(super) field_addition: Option<record_field::FieldAddition>,
    pub(super) variant_case_addition: Option<variant_case::VariantCaseAddition>,
    pub(super) movement: Option<movement::DeclarationMove>,
    pub(super) implementation_addition: Option<interface::ImplementationAddition>,
    pub(super) type_addition: Option<type_declaration::TypeAddition>,
    pub(super) deletion: Option<deletion::DeclarationDeletion>,
    pub(super) nominal_rename: Option<type_rename::NominalRename>,
    pub(super) generic_rename: Option<generic_rename::GenericRenamePlan>,
    pub(super) replacement_preview: Option<String>,
    /// The interface implementations that the result must declare.
    pub(super) implementations: BTreeMap<String, Value>,
}

impl ProjectCandidate {
    /// Apply one intention to the parsed sources of this candidate's revision
    /// and print the canonical sources. Nothing is built: the result is text
    /// and says nothing about its meaning.
    pub(super) fn derive(&self, change: &SemanticChange) -> Result<Derivation, Vec<Diagnostic>> {
        let mut programs = parse_revision(&self.revision)?;
        let mut before_implementations = interface::inventory(&programs)?;
        let mut before = invariant_facts(&programs);
        let mut field_addition = None;
        let mut variant_case_addition = None;
        let mut movement = None;
        let mut implementation_addition = None;
        let mut type_addition = None;
        let mut deletion = None;
        let mut nominal_rename = None;
        let mut replacement_preview = None;
        let generic_rename = generic_rename::plan(&self.revision, &programs, &change.intent)?;
        let (summary, addition) = match change.intent.get("kind").and_then(Value::as_str) {
            Some("rename_declaration")
                if type_rename::eligible(
                    &self.revision,
                    change.intent["target"].as_str().unwrap_or(""),
                )? =>
            {
                let (summary, rename) =
                    type_rename::apply(&self.revision, &mut programs, &change.intent)?;
                nominal_rename = Some(rename);
                (summary, None)
            }
            Some("implement_interface") => {
                let (summary, added) =
                    interface::apply(&self.revision, &mut programs, &change.intent)?;
                if before_implementations
                    .insert(added.id.clone(), added.fact.clone())
                    .is_some()
                {
                    return Err(interface::mismatch());
                }
                implementation_addition = Some(added);
                (summary, None)
            }
            Some("repair_diagnostic") => (
                diagnostic_intent::apply(self, &mut programs, &change.intent)?,
                None,
            ),
            Some("add_record_field") => {
                let (summary, field) =
                    record_field::apply(&self.revision, &mut programs, &change.intent)?;
                field_addition = Some(field);
                (summary, None)
            }
            Some("add_variant_case") => {
                let (summary, case) =
                    variant_case::apply(&self.revision, &mut programs, &change.intent)?;
                variant_case_addition = Some(case);
                (summary, None)
            }
            Some("move_declaration") => {
                let (summary, moved) =
                    movement::apply(&self.revision, &mut programs, &change.intent)?;
                movement = Some(moved);
                (summary, None)
            }
            Some("add_declaration") => {
                if change.intent["declaration"].get("kind").is_some() {
                    let (summary, added) =
                        type_declaration::apply(&self.revision, &mut programs, &change.intent)?;
                    type_addition = Some(added);
                    (summary, None)
                } else {
                    let (summary, addition) =
                        declaration::apply(&self.revision, &mut programs, &change.intent)?;
                    (summary, Some(addition))
                }
            }
            Some("delete_declaration") => {
                let (summary, removed) =
                    deletion::apply(&self.revision, &mut programs, &change.intent)?;
                deletion = Some(removed);
                (summary, None)
            }
            Some("extract_function") => {
                let (summary, addition) =
                    extraction::apply(&self.revision, &mut programs, &change.intent)?;
                (summary, Some(addition))
            }
            Some("replace_expression") => {
                let (summary, preview) =
                    expression::apply_with_preview(&self.revision, &mut programs, &change.intent)?;
                replacement_preview = Some(preview);
                (summary, None)
            }
            Some("replace_contract_expression") => (
                expression::apply_contract(&self.revision, &mut programs, &change.intent)?,
                None,
            ),
            _ => (
                intent::apply_with_revision(&self.revision, &mut programs, &change.intent)?,
                None,
            ),
        };
        intent::validate_builtin_namespace(
            &programs,
            self.changes
                .iter()
                .map(|change| &change.intent)
                .chain(std::iter::once(&change.intent)),
        )?;
        if let Some(moved) = &movement {
            let fact = before[&moved.source_path]["functions"]
                .as_object_mut()
                .and_then(|functions| functions.remove(&moved.id))
                .ok_or_else(|| invalid("moved function is absent from its source inventory"))?;
            let destination = before[&moved.destination_path]["functions"]
                .as_object_mut()
                .ok_or_else(|| invalid("move destination is absent from the source inventory"))?;
            if destination.insert(moved.id.clone(), fact).is_some() {
                return Err(invalid(
                    "move destination already contains the function identity",
                ));
            }
        }
        if let Some(addition) = &addition {
            let functions = before[&addition.path]["functions"]
                .as_object_mut()
                .ok_or_else(|| {
                    invalid("declaration owner is absent from the original source inventory")
                })?;
            if functions.insert(addition.id.clone(), json!({
                "effects":addition.effects, "requires":addition.requires_count, "ensures":addition.ensures_count,
            })).is_some() {
                return Err(invalid("declaration addition replaced an existing identity"));
            }
        }
        if let Some(removed) = &deletion {
            let functions = before[&removed.path]["functions"]
                .as_object_mut()
                .ok_or_else(|| invalid("deletion owner is absent from source inventory"))?;
            if functions.remove(&removed.id).is_none() {
                return Err(invalid("deleted function is absent from source inventory"));
            }
        }
        if summary.kind == "add_contract" {
            // The exact validated intention permits one additive predicate,
            // while all prior predicates, effects and permits stay intact.
            let phase = change.intent["phase"]
                .as_str()
                .ok_or_else(|| invalid("contract phase is missing"))?;
            let owner = programs
                .iter()
                .find(|program| {
                    program
                        .functions
                        .iter()
                        .any(|function| function.stable_id == summary.target_id)
                })
                .ok_or_else(|| invalid("contract owner is missing"))?;
            let count = before[&owner.path]["functions"][&summary.target_id][phase]
                .as_u64()
                .ok_or_else(|| invalid("contract baseline inventory is missing"))?;
            before[&owner.path]["functions"][&summary.target_id][phase] = json!(count + 1);
        }
        let after = invariant_facts(&programs);
        interface::identities(&programs)?;
        if interface::inventory(&programs)? != before_implementations {
            return Err(interface::mismatch());
        }
        if before != after {
            return Err(invalid(
                "intent changed permits, effects, or contract inventory",
            ));
        }
        let sources = materialize(
            &self.revision,
            &programs,
            nominal_rename
                .as_ref()
                .map_or(&[], type_rename::NominalRename::sources),
        )?;
        source_comments::require_own_sources(&self.revision, &sources)?;
        Ok(Derivation {
            sources,
            summary,
            addition,
            field_addition,
            variant_case_addition,
            movement,
            implementation_addition,
            type_addition,
            deletion,
            nominal_rename,
            generic_rename,
            replacement_preview,
            implementations: before_implementations,
        })
    }
}
