//! Package exports v1: what a provider may declare and what a consumer may
//! import (`docs/PACKAGE-EXPORTS-V1.md`).
//!
//! The declaration is ordinary canonical source. The package report, subject,
//! lock and registry therefore authenticate it with the source, and every
//! route that links those sources reads the same one. It grants no effect.
use std::collections::BTreeMap;

use crate::ast::package_exports::PackageExports;
use crate::ast::{
    FieldDeclaration, Function, ModuleUse, ModuleUseKind, Param, Program, Span, Type,
    TypeDeclaration, TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;

/// The provider's own declaration is malformed or exposes something private.
pub(crate) const DECLARATION_CODE: &str = "SPX-J150";
/// A consumer names something outside the public interface.
pub(crate) const IMPORT_CODE: &str = "SPX-J149";

/// Check the declaration of `program` against its own declarations. The parser
/// calls this, so no later route can see an unchecked one.
pub(crate) fn validate(program: &Program) -> Result<(), Diagnostic> {
    let Some(exports) = program.exports.as_deref() else {
        return Ok(());
    };
    let check = Check { program, exports };
    if let Some(effect) = exports
        .effects
        .iter()
        .find(|effect| !program.permits.contains(effect))
    {
        return Err(check
            .refused(
                format!("package exports allow `{effect}`, which this module does not permit"),
                exports.span,
            )
            .with_help("add it to `permit { … }`, or remove it from the exported `effects`"));
    }
    for id in &exports.functions {
        let function = program
            .functions
            .iter()
            .find(|item| item.explicit_id && item.stable_id == *id)
            .ok_or_else(|| check.unknown("function", id))?;
        check.function(function, &[])?;
    }
    for id in &exports.types {
        let declaration = program
            .types
            .iter()
            .find(|item| item.explicit_id && item.stable_id == *id)
            .ok_or_else(|| check.unknown("type", id))?;
        check.declaration(declaration)?;
    }
    for id in &exports.protocols {
        let protocol = program
            .protocols
            .iter()
            .find(|item| item.explicit_id && item.stable_id == *id)
            .ok_or_else(|| check.unknown("protocol", id))?;
        for method in &protocol.methods {
            check.params(&protocol.name, &method.params, method.span)?;
            check.shown(&protocol.name, &method.return_type, &[], method.span)?;
        }
    }
    Ok(())
}

struct Check<'a> {
    program: &'a Program,
    exports: &'a PackageExports,
}

impl Check<'_> {
    fn refused(&self, message: String, span: Span) -> Diagnostic {
        Diagnostic::error(DECLARATION_CODE, message, span).at_path(&self.program.path)
    }

    fn unknown(&self, kind: &str, id: &str) -> Diagnostic {
        self.refused(
            format!("package exports list {kind} `{id}`, which this module does not declare"),
            self.exports.span,
        )
        .with_help("list the written `@id` of a declaration of this kind in this module")
    }

    fn function(&self, function: &Function, outer: &[&str]) -> Result<(), Diagnostic> {
        let mut generic = outer.to_vec();
        generic.extend(
            function
                .type_parameters
                .iter()
                .map(|item| item.name.as_str()),
        );
        let name = function.name.as_str();
        for param in &function.params {
            self.shown(name, &param.ty, &generic, param.span)?;
        }
        self.shown(name, &function.return_type, &generic, function.name_span)?;
        if let Some(yields) = &function.yields {
            self.shown(name, &yields.request_type, &generic, yields.span)?;
            self.shown(name, &yields.response_type, &generic, yields.span)?;
        }
        // A callback effect has no statically bounded concrete effect set here.
        // Refuse it instead of claiming an unchecked public effect ceiling.
        let extra = function.effects.iter().find(|effect| {
            effect.starts_with("callback.") || !self.exports.effects.contains(effect)
        });
        match extra {
            None => Ok(()),
            Some(effect) => Err(self
                .refused(
                    format!(
                        "public `{name}` uses `{effect}`, which the package exports do not allow"
                    ),
                    function.name_span,
                )
                .with_help("widen the exported `effects` deliberately, or remove the effect")),
        }
    }

    fn params(&self, owner: &str, params: &[Param], span: Span) -> Result<(), Diagnostic> {
        params
            .iter()
            .try_for_each(|param| self.shown(owner, &param.ty, &[], span))
    }

    /// A public type shows the types of its fields, cases, parent and methods.
    fn declaration(&self, declaration: &TypeDeclaration) -> Result<(), Diagnostic> {
        let owner = declaration.name.as_str();
        let generic: Vec<&str> = declaration
            .type_parameters
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        if let Some(parent) = &declaration.extends {
            self.shown(owner, parent, &generic, declaration.name_span)?;
        }
        let (fields, methods): (Vec<&FieldDeclaration>, &[Function]) = match &declaration.kind {
            TypeDeclarationKind::Resource { .. } => return Ok(()),
            TypeDeclarationKind::Record { fields } => (fields.iter().collect(), &[]),
            TypeDeclarationKind::Variant { cases } => {
                (cases.iter().flat_map(|case| &case.fields).collect(), &[])
            }
            TypeDeclarationKind::Class { fields, methods } => {
                (fields.iter().collect(), methods.as_slice())
            }
        };
        for field in fields {
            self.shown(owner, &field.ty, &generic, field.span)?;
        }
        methods
            .iter()
            .try_for_each(|method| self.function(method, &generic))
    }

    /// Refuse a type of this module that `owner` shows but the package hides.
    /// An imported type stays under the exports of the package that owns it.
    fn shown(
        &self,
        owner: &str,
        ty: &Type,
        generic: &[&str],
        span: Span,
    ) -> Result<(), Diagnostic> {
        match ty {
            Type::Named { name, arguments } => {
                let hidden = self
                    .program
                    .types
                    .iter()
                    .find(|item| item.name == *name)
                    .filter(|_| !generic.contains(&name.as_str()))
                    .filter(|item| {
                        !item.explicit_id
                            || !self.exports.admits(ModuleUseKind::Type, &item.stable_id)
                    });
                if let Some(hidden) = hidden {
                    return Err(self
                        .refused(format!("public `{owner}` exposes private type `{name}`"), span)
                        .with_help(format!(
                            "add `type \"{}\";` to the package exports, or keep the type out of public signatures and fields",
                            hidden.stable_id
                        )));
                }
                arguments
                    .iter()
                    .try_for_each(|argument| self.shown(owner, argument, generic, span))
            }
            Type::Function { parameters, result } => {
                for parameter in parameters {
                    self.shown(owner, parameter, generic, span)?;
                }
                self.shown(owner, result, generic, span)
            }
            _ => Ok(()),
        }
    }
}

/// Whether `provider` is another package than `consumer`. A Project reserves
/// `dependencies/` for packages. A source capsule names each package
/// `package-NNN.spx`. Modules of one package see each other whole.
fn external(consumer: &Program, provider: &Program) -> bool {
    let member = |path: &str| {
        path.strip_prefix("package-")
            .and_then(|rest| rest.strip_suffix(".spx"))
            .is_some_and(|index| index.len() >= 3 && index.bytes().all(|b| b.is_ascii_digit()))
    };
    provider.path.starts_with("dependencies/") || (member(&consumer.path) && member(&provider.path))
}

/// Refuse an import that the package of `provider` does not make public. A
/// package without a declaration keeps every written identity importable.
pub(crate) fn check_import(
    consumer: &Program,
    import: &ModuleUse,
    provider: &Program,
) -> Result<(), Diagnostic> {
    let Some(exports) = provider.exports.as_deref() else {
        return Ok(());
    };
    if !external(consumer, provider) || exports.admits(import.kind, &import.persistent_id) {
        return Ok(());
    }
    let kind = match import.kind {
        ModuleUseKind::Function => "function",
        ModuleUseKind::Type => "type",
        ModuleUseKind::Protocol => "protocol",
    };
    Err(Diagnostic::error(
        IMPORT_CODE,
        format!(
            "package `{}` does not export {kind} `{}`",
            provider.module, import.persistent_id
        ),
        import.span,
    )
    .at_path(&consumer.path)
    .with_help(
        "import a public declaration; `semaprax package inspect . --provider <package>` lists them",
    ))
}

/// [`check_import`] for every import between `programs`.
pub(crate) fn check_imports(programs: &[Program]) -> Result<(), Diagnostic> {
    let declaring: BTreeMap<&str, &Program> = programs
        .iter()
        .filter(|program| program.exports.is_some())
        .map(|program| (program.module.as_str(), program))
        .collect();
    if declaring.is_empty() {
        return Ok(());
    }
    for consumer in programs {
        for import in &consumer.module_uses {
            if let Some(provider) = declaring.get(import.target_module.as_str()) {
                check_import(consumer, import, provider)?;
            }
        }
    }
    Ok(())
}
