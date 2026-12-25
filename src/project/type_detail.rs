//! The detailed type mode over a Project: the expectation chain of
//! `typed_holes::explain_types`, with the functions that a module imports.
//!
//! It runs after a failed build and only adds `help` text. The sources are read
//! again for it, so a source that changed since gives no chain or an older one.
use super::{source_hint, standard_dependencies, ProjectManifest};
use crate::ast::{Expr, ExprKind, Function, ModuleUseKind, Program, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::typed_holes::{explain_types, DETAILED_CODES};
use std::path::Path;

/// Explain the mismatches of a saved Project that failed its check.
pub fn explain_saved(manifest: &Path, mut errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let root = manifest.parent().unwrap_or(Path::new(""));
    let read = |path: &str| source_hint::read_bounded(&root.join(path));
    let own = manifest.file_name().and_then(|name| name.to_str());
    if let Some(text) = own.and_then(read) {
        if let Ok(manifest) = ProjectManifest::parse(&text) {
            explain(&manifest, read, &mut errors);
        }
    }
    errors
}

/// Explain the mismatches in the listed sources. `read` gives the text that was
/// checked.
pub fn explain(
    manifest: &ProjectManifest,
    read: impl Fn(&str) -> Option<String>,
    errors: &mut [Diagnostic],
) {
    let wanted = |error: &Diagnostic| {
        let code = error.code.strip_prefix("SPX-");
        code.is_some_and(|code| DETAILED_CODES.contains(&code))
    };
    if !errors.iter().any(wanted) {
        return;
    }
    let parse = |path: &str, text: &str| crate::parse(text, Path::new(path)).ok();
    let mut programs = Vec::new();
    for path in manifest.sources() {
        programs.extend(read(path).and_then(|text| parse(path, &text)));
    }
    let mut library = Vec::new();
    if standard_dependencies::extend_sources(manifest, &mut library).is_ok() {
        programs.extend(library.iter().filter_map(|s| parse(&s.path, &s.source)));
    }
    for path in manifest.sources() {
        let here =
            |error: &Diagnostic| error.path.as_deref() == Some(path.as_str()) && wanted(error);
        if !errors.iter().any(here) {
            continue;
        }
        let Some(program) = programs.iter().find(|program| program.path == *path) else {
            continue;
        };
        let mut program = program.clone();
        let imports = imported(&program, &programs);
        program.functions.extend(imports);
        for error in errors.iter_mut() {
            if here(error) {
                explain_types(&program, std::slice::from_mut(error));
            }
        }
    }
}

/// The imported functions under their alias. Their positions are in another
/// source, so they keep none.
fn imported(program: &Program, programs: &[Program]) -> Vec<Function> {
    let uses = program.module_uses.iter();
    let functions = uses.filter(|item| item.kind == ModuleUseKind::Function);
    let functions = functions.filter_map(|item| {
        let mut providers = programs.iter();
        let provider = providers.find(|other| other.module == item.target_module)?;
        let mut declared = provider.functions.iter();
        let mut function = declared
            .find(|function| function.stable_id == item.persistent_id)?
            .clone();
        function.name.clone_from(&item.alias);
        function.name_span = Span::default();
        function.span = Span::default();
        function.requires.clear();
        function.ensures.clear();
        function.body = Expr {
            kind: ExprKind::Bool(true),
            span: Span::default(),
        };
        for parameter in &mut function.params {
            parameter.span = Span::default();
            respell(&mut parameter.ty, provider, program);
        }
        respell(&mut function.return_type, provider, program);
        Some(function)
    });
    functions.collect()
}

/// Write a type of `from` as `to` writes it: under its name or alias there, or
/// with its module when `to` has no name for it.
fn respell(ty: &mut Type, from: &Program, to: &Program) {
    match ty {
        Type::Named { name, arguments } => {
            if let Some((id, module)) = declared_type(from, name) {
                let own = to.types.iter().find(|item| item.stable_id == id);
                let mut uses = to.module_uses.iter();
                let alias = uses
                    .find(|item| item.kind == ModuleUseKind::Type && item.persistent_id == id)
                    .map(|item| item.alias.clone());
                *name = own
                    .map(|item| item.name.clone())
                    .or(alias)
                    .unwrap_or_else(|| format!("{module}.{name}"));
            }
            for argument in arguments {
                respell(argument, from, to);
            }
        }
        Type::Function { parameters, result } => {
            for parameter in parameters {
                respell(parameter, from, to);
            }
            respell(result, from, to);
        }
        _ => {}
    }
}

/// The identity and the module of a type that a source declares or imports.
fn declared_type<'a>(program: &'a Program, name: &str) -> Option<(&'a str, &'a str)> {
    let own = program.types.iter().find(|item| item.name == name);
    own.map(|item| (item.stable_id.as_str(), program.module.as_str()))
        .or_else(|| {
            let mut uses = program.module_uses.iter();
            uses.find(|item| item.kind == ModuleUseKind::Type && item.alias == name)
                .map(|item| (item.persistent_id.as_str(), item.target_module.as_str()))
        })
}
