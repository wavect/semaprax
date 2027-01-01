//! Checked, single-module expansion of non-escaping byte view helpers.
//! The caller owns the range descriptor. No borrowed return crosses an ABI.
mod lower;

use crate::ast::{ExprKind, Function, ParamMode, Program, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::digest_hex::sha256_hex;
use crate::hir::{self, ResolvedExprKind, ResolvedStatement, ResolvedType};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub struct Expansion {
    /// Canonical executable SEMAPRAX. The original source is never rewritten.
    pub source: String,
    /// Original call sites and authenticated core graph, for inspection only.
    pub report: String,
}

struct Template {
    id: String,
    range: Option<(u64, u64)>,
}

struct Site {
    caller: String,
    helper: String,
    argument: String,
    binding: String,
    span: Span,
}

fn refusal(span: Span, message: &str) -> Diagnostic {
    Diagnostic::error("SPX-Y107",message,span).with_help(
        "use one explicitly identified view_ helper taking a single borrow Slice<u8> and returning that view or a constant byte_range")
}

fn template(f: &Function) -> Option<Template> {
    let [p] = f.params.as_slice() else {
        return None;
    };
    if !f.explicit_id
        || !f.name.starts_with("view_")
        || f.name == "view_"
        || !f.type_parameters.is_empty()
        || f.follows.is_some()
        || f.yields.is_some()
        || !f.effects.is_empty()
        || !f.requires.is_empty()
        || !f.ensures.is_empty()
        || p.ty != Type::SliceU8
        || p.mode != ParamMode::Borrow
        || !crate::source_verify::valid_local_name(&p.name)
        || p.name == "byte_range"
    {
        return None;
    }
    let ExprKind::Block { statements, tail } = &f.body.kind else {
        return None;
    };
    if !statements.is_empty() {
        return None;
    }
    let range = match &tail.kind {
        ExprKind::Var(v) if *v == p.name => None,
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == "byte_range" && type_arguments.is_empty() => {
            let [source, start, end] = args.as_slice() else {
                return None;
            };
            let (ExprKind::Var(v), ExprKind::Usize(lo), ExprKind::Usize(hi)) =
                (&source.kind, &start.kind, &end.kind)
            else {
                return None;
            };
            if v != &p.name {
                return None;
            }
            Some((*lo, *hi))
        }
        _ => return None,
    };
    Some(Template {
        id: f.stable_id.clone(),
        range,
    })
}

fn extract(program: &mut Program) -> Result<BTreeMap<String, Template>, Diagnostic> {
    if !program.module_uses.is_empty()
        || !program.types.is_empty()
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
        || !program.permits.is_empty()
        || program.exports.is_some()
        || program.functions.len() > 256
    {
        return Err(Diagnostic::io("SPX-Y107","inline views require a self-contained, capability-free module of at most 256 functions"));
    }
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut templates = BTreeMap::new();
    for f in &program.functions {
        if !names.insert(&f.name)
            || !ids.insert(&f.stable_id)
            || f.stable_id.is_empty()
            || f.stable_id.contains('\0')
            || f.stable_id.starts_with("semaprax.function-execution.v1:")
        {
            return Err(refusal(
                f.span,
                "ambiguous or invalid inline view declaration identity",
            ));
        }
        if f.return_type == Type::SliceU8 {
            crate::source_verify::check_bound_name(program, f)?;
            let view = template(f).ok_or_else(|| {
                refusal(
                    f.span,
                    "unsupported inline view declaration or result origin",
                )
            })?;
            templates.insert(f.name.clone(), view);
        }
    }
    if templates.is_empty() {
        return Err(Diagnostic::io(
            "SPX-Y107",
            "module has no inline byte view helpers",
        ));
    }
    program
        .functions
        .retain(|f| !templates.contains_key(&f.name));
    Ok(templates)
}

/// Expand only immutable, named local bindings. First check the actual
/// transformed AST using its original locations, then independently check
/// the canonical output. No textual replacement or unchecked HIR is used.
pub fn expand(source: &str, path: &Path) -> Result<Expansion, Vec<Diagnostic>> {
    if source.len() > 1_048_576 {
        return Err(vec![Diagnostic::io(
            "SPX-Y107",
            "inline view source exceeds 1 MiB",
        )]);
    }
    let mut program = crate::parse(source, path).map_err(|d| vec![d])?;
    let templates = extract(&mut program).map_err(|d| vec![d])?;
    let mut sites = Vec::new();
    for function in &mut program.functions {
        lower::lower(function, &templates, &mut sites).map_err(|d| vec![d])?;
    }
    if sites.is_empty() || sites.len() > 256 {
        return Err(vec![Diagnostic::io(
            "SPX-Y108",
            "inline views require one to 256 named applications",
        )]);
    }
    let checked = hir::resolve(&program)?;
    let mut calls = Vec::with_capacity(sites.len());
    for site in &sites {
        let binding = checked
            .functions
            .iter()
            .find(|f| f.id.as_str() == site.caller)
            .and_then(|f| {
                let ResolvedExprKind::Block { statements, .. } = &f.body.kind else {
                    return None;
                };
                let mut matches = statements.iter().filter_map(|s| match s {
                    ResolvedStatement::Let {
                        binding,
                        mutable: false,
                        ..
                    } if binding.name == site.binding && binding.ty == ResolvedType::SliceU8 => {
                        Some(binding)
                    }
                    _ => None,
                });
                let binding = matches.next()?;
                matches.next().is_none().then_some(binding)
            })
            .ok_or_else(|| {
                vec![refusal(
                    site.span,
                    "inline view requires a named byte slice input and result",
                )]
            })?;
        let origin = checked
            .declarations
            .byte_slice_provenance(&binding.id)
            .ok_or_else(|| {
                vec![refusal(
                    site.span,
                    "missing checked provenance for inline view result",
                )]
            })?;
        calls.push(json!({"caller":site.caller,"helper":site.helper,"argument":site.argument,
            "binding":site.binding,"span":[site.span.start,site.span.end],"result":binding.id.as_str(),
            "root":origin.root.as_str(),"range_steps":origin.ranges.len()}));
    }
    let executable = crate::format::canonical(&program);
    let parsed = crate::parse(&executable, path).map_err(|d| vec![d])?;
    let graph = crate::graph::to_json(&parsed)?;
    let views: Vec<_> = templates
        .into_iter()
        .map(|(name, v)| json!({"id":v.id,"name":name,"input":0,"range":v.range}))
        .collect();
    let mut report = json!({"schema":"semaprax.inline-views.v1","views":views,"calls":calls,
        "source_sha256":sha256_hex(source.as_bytes()),
        "core_sha256":sha256_hex(executable.as_bytes())})
    .to_string();
    report.pop();
    report.push_str(",\"graph\":");
    report.push_str(graph.trim());
    report.push('}');
    Ok(Expansion {
        source: executable,
        report,
    })
}
