//! Checked, single-module expansion of non-escaping byte view helpers.
//! The caller owns the range descriptor. No borrowed return crosses an ABI.
mod lower;

use crate::ast::{ExprKind, Function, ParamMode, Program, Span, Type, TypeDeclarationKind};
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
    origin: ViewOrigin,
}

/// A source-only relationship shared by projection and verified package
/// reporting. This does not establish an executable export.
#[derive(Clone, Copy)]
pub(crate) struct ViewOrigin {
    pub(crate) arity: usize,
    pub(crate) input: usize,
    pub(crate) range: Option<(u64, u64)>,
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
        "use one explicitly identified view_ helper taking one or two borrowed byte slices and returning one input, its constant byte_range or a checked view_ call on named inputs")
}

enum ResultBody<'a> {
    Terminal(ViewOrigin),
    Forward {
        callee: &'a Function,
        inputs: [usize; 2],
    },
}

fn result_body<'a>(
    f: &'a Function,
    helpers: &BTreeMap<&str, &'a Function>,
) -> Option<ResultBody<'a>> {
    if f.return_type != Type::SliceU8
        || !(1..=2).contains(&f.params.len())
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
                || helpers.contains_key(p.name.as_str())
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
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if type_arguments.is_empty() => {
            let callee = *helpers.get(name.as_str())?;
            if args.len() != callee.params.len() || !(1..=2).contains(&args.len()) {
                return None;
            }
            // Validate even an input that the callee ultimately discards.
            let mut inputs = [0; 2];
            for (slot, arg) in inputs.iter_mut().zip(args) {
                let ExprKind::Var(v) = &arg.kind else {
                    return None;
                };
                *slot = f.params.iter().position(|p| &p.name == v)?;
            }
            return Some(ResultBody::Forward { callee, inputs });
        }
        _ => return None,
    };
    Some(ResultBody::Terminal(ViewOrigin {
        arity: f.params.len(),
        input: f.params.iter().position(|p| &p.name == source)?,
        range,
    }))
}

// Each helper has at most one outgoing edge. Removing it from pending
// before following that edge makes an unfinished revisit a cycle. Each
// declaration is inspected once, even for many callers of a shared tail.
fn resolve_templates(
    helpers: BTreeMap<&str, &Function>,
) -> Result<BTreeMap<String, Template>, Diagnostic> {
    let mut pending = helpers.clone();
    let mut resolved = BTreeMap::<String, Template>::new();
    while let Some(&start) = pending.values().next() {
        let mut current = start;
        let mut path = Vec::new();
        let mut origin = loop {
            if let Some(template) = resolved.get(&current.name) {
                break template.origin;
            }
            if pending.remove(current.name.as_str()).is_none() {
                return Err(refusal(current.span, "cyclic inline view forwarding"));
            }
            match result_body(current, &helpers).ok_or_else(|| {
                refusal(
                    current.span,
                    "unsupported inline view declaration or result origin",
                )
            })? {
                ResultBody::Terminal(origin) => {
                    resolved.insert(
                        current.name.clone(),
                        Template {
                            id: current.stable_id.clone(),
                            origin,
                        },
                    );
                    break origin;
                }
                ResultBody::Forward { callee, inputs } => {
                    path.push((current, inputs));
                    current = callee;
                }
            }
        };
        for (wrapper, inputs) in path.into_iter().rev() {
            origin = ViewOrigin {
                arity: wrapper.params.len(),
                input: inputs[origin.input],
                range: origin.range,
            };
            resolved.insert(
                wrapper.name.clone(),
                Template {
                    id: wrapper.stable_id.clone(),
                    origin,
                },
            );
        }
    }
    Ok(resolved)
}

fn extract(program: &Program) -> Result<BTreeMap<String, Template>, Diagnostic> {
    if !program.module_uses.is_empty()
        || program.types.len() > 256
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
        || !program.permits.is_empty()
        || program.exports.is_some()
        || program.functions.len() > 256
    {
        return Err(Diagnostic::io(
            "SPX-Y107",
            "inline views require a self-contained, capability-free module of at most 256 functions",
        ));
    }
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    // Helpers disappear before ordinary resolution. Reserve the record and
    // field identities here too, so no erased ID can name a surviving item.
    // Leave cycle, layout and ownership checks to the ordinary core resolver.
    for decl in &program.types {
        let unsupported = || refusal(decl.span, "inline views require plain monomorphic records");
        let TypeDeclarationKind::Record { fields } = &decl.kind else {
            return Err(unsupported());
        };
        if !decl.type_parameters.is_empty()
            || decl.extends.is_some()
            || decl.invariants.is_some()
            || !names.insert(&decl.name)
            || !ids.insert(&decl.stable_id)
        {
            return Err(unsupported());
        }
        for field in fields {
            let plain = match &field.ty {
                Type::Bytes
                | Type::I64
                | Type::I32
                | Type::U32
                | Type::Usize
                | Type::Bool
                | Type::Char
                | Type::U8
                | Type::F32
                | Type::F64 => true,
                Type::Named { name, arguments } => {
                    arguments.is_empty() && program.types.iter().any(|d| d.name == *name)
                }
                _ => false,
            };
            if !plain || !ids.insert(&field.stable_id) {
                return Err(unsupported());
            }
        }
    }
    let mut helpers = BTreeMap::new();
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
            // The declaration disappears before ordinary HIR resolution.
            // Keep its reported identity distinct from compiler operations.
            if f.stable_id.starts_with("core.")
                || crate::vec_ops::wrapper_by_id(&f.stable_id).is_some()
                || crate::box_ops::wrapper_by_id(&f.stable_id).is_some()
            {
                return Err(refusal(
                    f.span,
                    "reserved compiler wrapper identity on a view helper",
                ));
            }
            helpers.insert(f.name.as_str(), f);
        }
    }
    if helpers.is_empty() {
        return Err(Diagnostic::io(
            "SPX-Y107",
            "module has no inline byte view helpers",
        ));
    }
    resolve_templates(helpers)
}

/// Recompute the checked source relationships once for the package report.
pub(crate) fn result_origins(
    program: &Program,
) -> Result<BTreeMap<String, ViewOrigin>, Diagnostic> {
    if !present(program) {
        return Ok(BTreeMap::new());
    }
    Ok(extract(program)?
        .into_values()
        .map(|template| (template.id, template.origin))
        .collect())
}

/// A local helper is a source-level operation. Keep the authored AST for
/// formatting, diagnostics and revision identity. Only its checked core may
/// reach an executor. Ordinary programs never allocate a projection.
pub(crate) fn present(program: &Program) -> bool {
    let mut found = false;
    for f in &program.functions {
        if f.return_type == Type::SliceU8 {
            if !f.name.starts_with("view_") {
                return false;
            }
            found = true;
        }
    }
    found
}

struct Projection {
    core: Program,
    templates: BTreeMap<String, Template>,
    sites: Vec<Site>,
}

fn project(authored: &Program) -> Result<Projection, Vec<Diagnostic>> {
    let templates = extract(authored).map_err(|d| vec![d])?;
    // Program::clone descends recursively. Check the caller and contracts
    // iteratively before cloning, including ASTs supplied through the API.
    for f in &authored.functions {
        for root in std::iter::once(&f.body)
            .chain(&f.requires)
            .chain(&f.ensures)
        {
            let mut pending = vec![(root, 1)];
            while let Some((expr, depth)) = pending.pop() {
                if depth > 64 {
                    return Err(vec![refusal(
                        expr.span,
                        "inline view module exceeds 64 expression levels",
                    )]);
                }
                let children = crate::ast::vec_constructor::NodeCursor::new(expr);
                pending.extend(children.map(|child| (child, depth + 1)));
            }
        }
    }
    // Use the canonical spelling so comments and spacing cannot rename
    // generated bindings. Also exclude unresolved references from the
    // namespace. A truncated rendering cannot establish freshness.
    let canonical = crate::format::canonical(authored);
    if canonical.len() > 1_048_576 || crate::bounded_output::active_refused() {
        return Err(vec![Diagnostic::io(
            "SPX-Y107",
            "inline view canonical source exceeds its budget",
        )]);
    }
    let prefix = format!("spx_view_{}_", &sha256_hex(canonical.as_bytes())[..16]);
    if canonical.contains(&prefix) {
        return Err(vec![Diagnostic::io(
            "SPX-Y108",
            "inline view binding name collision",
        )]);
    }
    let mut program = authored.clone();
    program
        .functions
        .retain(|f| !templates.contains_key(&f.name));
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
    Ok(Projection {
        core: program,
        templates,
        sites,
    })
}

impl Projection {
    /// Check each actual, the immediate supplying alias and the ultimate
    /// root even on non-reporting routes. Reports never authorize a call.
    fn authenticate(
        &self,
        checked: &hir::ResolvedProgram,
        report: bool,
        spans: bool,
    ) -> Result<Vec<serde_json::Value>, Vec<Diagnostic>> {
        let sites = &self.sites;
        let mut calls = Vec::new();
        for site in sites {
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
            if site.aliases.len() != site.arguments.len() || site.input >= site.aliases.len() {
                return Err(invalid());
            }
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
                if !supplied
                    || actual.root != origin.root
                    || actual.projections != origin.projections
                    || actual.projected_type != origin.projected_type
                    || actual.vector_field != origin.vector_field
                {
                    return Err(invalid());
                }
            }
            if report {
                let mut row = json!({"caller":site.caller,"helper":site.helper,"argument":site.argument,"arguments":site.arguments,"input":site.input,
                "binding":site.binding,"result":binding.id.as_str(),
                "root":origin.root.as_str(),"range_steps":origin.ranges.len()});
                if !origin.projections.is_empty() {
                    let path = origin
                        .projections
                        .iter()
                        .map(|p| match p {
                            hir::PlaceProjection::Field(id) => Ok(id.as_str()),
                            hir::PlaceProjection::VariantField { .. } => Err(invalid()),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    row["projections"] = json!(path);
                }
                if spans {
                    row["span"] = json!([site.span.start, site.span.end]);
                }
                calls.push(row);
            }
        }
        Ok(calls)
    }

    fn views(&self) -> Vec<serde_json::Value> {
        self.templates.iter()
            .map(|(name, v)| json!({"id":v.id,"name":name,"arity":v.origin.arity,"input":v.origin.input,"range":v.origin.range}))
            .collect()
    }
}

/// Entry point shared by verification, resolution and the whole-module
/// graph. The private core has no slice-returning functions, so the usual
/// HIR pass below cannot select this lowering again.
pub(crate) fn analyze(program: &Program, graph: Option<&mut serde_json::Value>) -> hir::Analysis {
    let checked = || -> Result<hir::Analysis, Vec<Diagnostic>> {
        let projection = project(program)?;
        let analysis = hir::analyze(&projection.core);
        if let Some(resolved) = &analysis.resolved {
            let calls = projection.authenticate(resolved, graph.is_some(), false)?;
            if let Some(out) = graph {
                *out = json!({"views":projection.views(), "calls":calls});
            }
        }
        Ok(analysis)
    };
    checked().unwrap_or_else(|diagnostics| hir::Analysis {
        diagnostics: diagnostics
            .into_iter()
            .map(|d| {
                if d.path.is_some() {
                    d
                } else {
                    d.at_path(program.path.clone())
                }
            })
            .collect(),
        resolved: None,
    })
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
    let program = crate::parse(source, path).map_err(|d| vec![d])?;
    let projection = project(&program)?;
    let checked = hir::resolve(&projection.core)?;
    let calls = projection.authenticate(&checked, true, true)?;
    let views = projection.views();
    let executable = crate::format::canonical(&projection.core);
    let parsed = crate::parse(&executable, path).map_err(|d| vec![d])?;
    let graph = crate::graph::to_json(&parsed)?;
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
