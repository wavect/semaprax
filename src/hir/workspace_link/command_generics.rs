//! Generic functions in the closure of a Useful Data command.

use super::*;

/// The templates that a command closure calls, each with the origin of its
/// identity, and their instances in the order that canonical validation replays.
#[derive(Default)]
pub(crate) struct LinkedCommandGenerics {
    pub(crate) templates: Vec<(ResolvedFunctionTemplate, IdentityOrigin)>,
    pub(crate) instances: Vec<ResolvedFunctionInstance>,
}

/// Whether a generic function stays inside the command profile: no effect, no
/// contract, and only profile types in its signature. A template may also name
/// its type parameters there; every instance replaces them by profile types.
pub(crate) fn command_generic_template_admitted(template: &ResolvedFunctionTemplate) -> bool {
    let parameter_type = |ty: &ResolvedType| matches!(ty, ResolvedType::TypeParameter { .. });
    template.effects.is_empty()
        && template.requires.is_empty()
        && template.ensures.is_empty()
        && (parameter_type(&template.return_type)
            || useful_data_workspace_return_admitted(&template.return_type))
        && template.params.iter().all(|parameter| {
            parameter_type(&parameter.ty)
                || useful_data_workspace_parameter_admitted(&parameter.ty, parameter.ownership)
        })
}

/// The same rule for one instance, whose signature is concrete.
pub(crate) fn command_generic_instance_admitted(instance: &ResolvedFunctionInstance) -> bool {
    let function = &instance.function;
    function.effects.is_empty()
        && function.requires.is_empty()
        && function.ensures.is_empty()
        && useful_data_workspace_return_admitted(&function.return_type)
        && function.params.iter().all(|parameter| {
            useful_data_workspace_parameter_admitted(&parameter.ty, parameter.ownership)
        })
        && crate::hir::authored_nominal_declarations(function).is_empty()
}

impl LinkedCommandGenerics {
    /// Check every member again and declare each template with its own type
    /// parameters.
    pub(super) fn declare(&self, declarations: &mut DeclarationIndex) -> Result<(), Diagnostic> {
        let refused = self
            .templates
            .iter()
            .find(|(template, _)| !command_generic_template_admitted(template))
            .map(|(template, _)| template.id.as_str())
            .or_else(|| {
                self.instances
                    .iter()
                    .find(|instance| !command_generic_instance_admitted(instance))
                    .map(|instance| instance.id.as_str())
            });
        if let Some(id) = refused {
            return Err(link_error(format!(
                "workspace generic function `{id}` is outside the Useful Data linker profile"
            )));
        }
        for (template, origin) in &self.templates {
            if declarations.declaration(&template.id).is_some() {
                return Err(link_error(format!(
                    "workspace useful-data closure duplicates function `{}`",
                    template.id
                )));
            }
            declarations.insert_top_level(
                template.name.clone(),
                template.id.clone(),
                DeclarationKind::Function,
                *origin,
            );
            declarations
                .type_parameters
                .insert(template.id.clone(), template.type_parameters.clone());
        }
        Ok(())
    }
}
