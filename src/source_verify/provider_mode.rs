//! Provider modes: reserved markers in `permit` and `uses` that restrict which
//! provider may serve a capability.
//!
//! A marker grants nothing. It stands in the same row as a capability that it
//! restricts, so a row which names only the marker is `SPX-E164`. Callers and
//! callbacks carry a marker like any other effect (`SPX-E101`, `SPX-E102`).
//! The host checks the selected provider against the markers before dispatch.

use super::diagnostics::error;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Function, Span, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeSet;

pub(crate) const CODE: &str = "SPX-E164";
pub(crate) const CLOCK_PINNED: &str = "clock.pinned";
pub(crate) const FS_ISOLATED: &str = "fs.isolated";
pub(crate) const HTTP_RECORDED: &str = "network.http.recorded";

/// The capabilities that `effect` restricts, or `None` when it is no marker.
pub(crate) fn restricted(effect: &str) -> Option<&'static [&'static str]> {
    match effect {
        CLOCK_PINNED => Some(&[crate::clock_ops::EFFECT]),
        FS_ISOLATED => Some(&[
            crate::filesystem_ops::READ_EFFECT,
            crate::filesystem_ops::WRITE_EFFECT,
        ]),
        HTTP_RECORDED => Some(&[crate::network_io_ops::NETWORK_HTTP_EFFECT]),
        _ => None,
    }
}

/// Whether `effect` is a marker that restricts a capability which `has` holds.
pub(crate) fn applies(effect: &str, has: impl Fn(&str) -> bool) -> bool {
    restricted(effect).is_some_and(|capabilities| capabilities.iter().any(|item| has(item)))
}

/// Refuse each marker whose own row names no capability that it restricts.
pub(crate) fn check(program: &dyn ProgramSource) -> Vec<Diagnostic> {
    let mut rows = Rows {
        program,
        seen: BTreeSet::new(),
        found: Vec::new(),
    };
    // A `permit` row has no span of its own.
    let top = program
        .functions()
        .iter()
        .next()
        .map_or(Span::default(), |function| function.name_span);
    rows.row(program.permits(), "permit", top, || {
        format!("module `{}`", program.module())
    });
    for interface in program.interfaces() {
        rows.row(&interface.permits, "permits", interface.name_span, || {
            format!("interface `{}`", interface.name)
        });
        for import in &interface.imports {
            rows.row(&import.effects, "effects", import.name_span, || {
                format!("import `{}.{}`", interface.name, import.name)
            });
        }
    }
    for function in program.functions() {
        // An instance joins the rows of its helper and its callbacks, which
        // are checked as they were written.
        if !function.stable_id.contains("#callback[") {
            rows.function(function);
        }
    }
    for declaration in program.types() {
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                rows.function(method);
            }
        }
    }
    rows.found
}

struct Rows<'p> {
    program: &'p dyn ProgramSource,
    /// Generated functions share the span of the one that was written.
    seen: BTreeSet<(usize, usize, String)>,
    found: Vec<Diagnostic>,
}

impl Rows<'_> {
    fn function(&mut self, function: &Function) {
        self.row(&function.effects, "uses", function.name_span, || {
            format!("function `{}`", function.name)
        });
    }

    fn row(&mut self, row: &[String], keyword: &str, span: Span, owner: impl Fn() -> String) {
        for marker in row {
            let Some(capabilities) = restricted(marker) else {
                continue;
            };
            if applies(marker, |capability| {
                row.iter().any(|item| item == capability)
            }) || !self.seen.insert((span.start, span.end, marker.clone()))
            {
                continue;
            }
            let names = format!("`{}`", capabilities.join("` or `"));
            self.found.push(
                error(
                    self.program,
                    CODE,
                    format!(
                        "{} names provider mode `{marker}` in `{keyword}` without {names}",
                        owner()
                    ),
                    span,
                )
                .with_help(format!(
                    "a provider mode restricts a capability and grants none: name {names} in the \
                     same `{keyword}`, or remove `{marker}`"
                )),
            );
        }
    }
}
