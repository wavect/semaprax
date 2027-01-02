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
    arity: usize,
    input: usize,
    id: String,
    range: Option<(u64, u64)>,
}

struct Site {
    caller: String,
    helper: String,
    argument: String,
    arguments: Vec<String>,
    aliases: Vec<String>,
    input: usize,
    binding: String,
    span: Span,
}

fn refusal(span: Span, message: &str) -> Diagnostic {
    Diagnostic::error("SPX-Y107",message,span).with_help(
        "use one explicitly identified view_ helper taking one or two borrowed byte slices and returning one input or its constant byte_range")
}

fn template(f: &Function) -> Option<Template> {
    if !(1..=2).contains(&f.params.len())
        || !f.explicit_id
        || !f.name.starts_with("view_")
        || f.name == "view_"
        || !f.type_parameters.is_empty()
        || f.follows.is_some()
        || f.yields.is_some()
        || !f.effects.is_empty()
        || !f.requires.is_empty()
        || !f.ensures.is_empty()
        || f.params.iter().any(|p| {
            p.ty != Type::SliceU8
                || p.mode != ParamMode::Borrow
                || !crate::source_verify::valid_local_name(&p.name)
                || p.name == "byte_range"
        })
        || f.params.windows(2).any(|pair| pair[0].name == pair[1].name)
    {
        return None;
    }
    let ExprKind::Block { statements, tail } = &f.body.kind else {
        return None;
    };
    if !statements.is_empty() {
        return None;
    }
    let (source, range) = match &tail.kind {
        ExprKind::Var(v) => (v, None),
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
            (v, Some((*lo, *hi)))
        }
        _ => return None,
    };
    Some(Template {
        arity: f.params.len(),
        input: f.params.iter().position(|p| &p.name == source)?,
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
    // Select a deterministic namespace absent even from unresolved
    // references. An injected binding must never make a typo resolve.
    let prefix = format!("spx_view_{}_", &sha256_hex(source.as_bytes())[..16]);
    if source.contains(&prefix) {
        return Err(vec![Diagnostic::io(
            "SPX-Y108",
            "inline view binding name collision",
        )]);
    }
    let mut sites = Vec::new();
    for function in &mut program.functions {
        lower::lower(function, &templates, &mut sites, &prefix).map_err(|d| vec![d])?;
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
        let function = checked
            .functions
            .iter()
            .find(|f| f.id.as_str() == site.caller);
        let slice = |name: &str| {
            let ResolvedExprKind::Block { statements, .. } = &function?.body.kind else {
                return None;
            };
            let mut matching = statements.iter().filter_map(|s| match s {
                ResolvedStatement::Let {
                    binding,
                    value,
                    mutable: false,
                    ..
                } if binding.name == name && binding.ty == ResolvedType::SliceU8 => {
                    Some((binding, value))
                }
                _ => None,
            });
            let (binding, value) = matching.next()?;
            if matching.next().is_some() {
                return None;
            }
            let origin = checked.declarations.byte_slice_provenance(&binding.id)?;
            Some((binding, value, origin))
        };
        let invalid = || {
            vec![refusal(
                site.span,
                "inline view requires live byte slice inputs and a result with known provenance",
            )]
        };
        let (binding, value, origin) = slice(&site.binding).ok_or_else(invalid)?;
        // Both actuals must be valid at the call. Only one supplies the
        // result, so the other root may be released immediately afterwards.
        for (index, alias) in site.aliases.iter().enumerate() {
            let (argument, _, actual) = slice(alias).ok_or_else(invalid)?;
            if index != site.input {
                continue;
            }
            // Two different ranges may share a root. Check the immediate
            // source as well, so switching between those aliases is visible.
            let supplied = match &value.kind {
                ResolvedExprKind::Place(place) => {
                    place.root == argument.id && place.projections.is_empty()
                }
                ResolvedExprKind::ByteRange { operation, .. }
                    if operation.as_str() == crate::byte_ops::RANGE_ID =>
                {
                    origin
                        .ranges
                        .last()
                        .is_some_and(|step| step.source == argument.id)
                }
                _ => false,
            };
            if !supplied || actual.root != origin.root {
                return Err(invalid());
            }
        }
        calls.push(json!({"caller":site.caller,"helper":site.helper,"argument":site.argument,"arguments":site.arguments,"input":site.input,
            "binding":site.binding,"span":[site.span.start,site.span.end],"result":binding.id.as_str(),
            "root":origin.root.as_str(),"range_steps":origin.ranges.len()}));
    }
    let executable = crate::format::canonical(&program);
    let parsed = crate::parse(&executable, path).map_err(|d| vec![d])?;
    let graph = crate::graph::to_json(&parsed)?;
    let views: Vec<_> = templates
        .into_iter()
        .map(|(name, v)| json!({"id":v.id,"name":name,"arity":v.arity,"input":v.input,"range":v.range}))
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
