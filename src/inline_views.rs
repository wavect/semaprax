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

/// One endpoint of a range step. `ByteLen` is the length of the view that the
/// step reads, never of another input or of the ultimate owner.
#[derive(Clone, Copy)]
pub(crate) enum RangeEnd {
    Literal(u64),
    Parameter(usize),
    ByteLen,
}

/// Compact JSON spelling shared with the package report.
impl std::fmt::Display for RangeEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parameter(slot) => write!(f, "{{\"parameter\":{slot}}}"),
            Self::Literal(end) => write!(f, "{end}"),
            Self::ByteLen => write!(f, "\"{}\"", crate::byte_ops::LEN_NAME),
        }
    }
}

impl serde::Serialize for RangeEnd {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Parameter(slot) => {
                serde::Serialize::serialize(&json!({"parameter":slot}), serializer)
            }
            Self::Literal(end) => serializer.serialize_u64(*end),
            Self::ByteLen => serializer.serialize_str(crate::byte_ops::LEN_NAME),
        }
    }
}

/// A source-only relationship shared by projection and verified package
/// reporting. This does not establish an executable export.
#[derive(Clone)]
pub(crate) struct ViewOrigin {
    pub(crate) arity: usize,
    pub(crate) input: usize,
    pub(crate) ranges: Vec<(RangeEnd, RangeEnd)>,
}

struct Site {
    caller: String,
    helper: String,
    argument: String,
    arguments: Vec<String>,
    aliases: Vec<String>,
    range_aliases: Vec<String>,
    input: usize,
    binding: String,
    span: Span,
}

fn refusal(span: Span, message: &str) -> Diagnostic {
    Diagnostic::error("SPX-Y107",message,span).with_help(
        "use one explicitly identified view_ helper taking one or two borrowed byte slices and returning one input, its constant byte_range, its suffix byte_range(input, 1usize, byte_len(input)) or a checked view_ call on named inputs, or take a slice and two usize values for byte_range(input, start, end)")
}

const MAX_TEMPLATE_RANGES: usize = 16;

enum ResultBody<'a> {
    Terminal(ViewOrigin),
    Forward {
        callee: &'a Function,
        inputs: [usize; 3],
        range: Option<(RangeEnd, RangeEnd)>,
    },
}

/// Accepts a literal end, or exactly `byte_len(p)` where `p` is the parameter
/// that the same range reads. A parameter named `byte_len` would receive the
/// call instead, so it cannot appear beside the symbolic form.
fn range_end(f: &Function, source: &ExprKind, end: &ExprKind) -> Option<RangeEnd> {
    match end {
        ExprKind::Usize(end) => Some(RangeEnd::Literal(*end)),
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == crate::byte_ops::LEN_NAME && type_arguments.is_empty() => {
            let ([measured], ExprKind::Var(read)) = (args.as_slice(), source) else {
                return None;
            };
            (matches!(&measured.kind, ExprKind::Var(name) if name == read)
                && f.params.iter().all(|p| p.name != crate::byte_ops::LEN_NAME))
            .then_some(RangeEnd::ByteLen)
        }
        _ => None,
    }
}

fn result_body<'a>(
    f: &'a Function,
    helpers: &BTreeMap<&str, &'a Function>,
) -> Option<ResultBody<'a>> {
    if f.return_type != Type::SliceU8
        || !(1..=3).contains(&f.params.len())
        || !f.explicit_id
        || !f.name.starts_with("view_")
        || f.name == "view_"
        || !f.type_parameters.is_empty()
        || f.follows.is_some()
        || f.yields.is_some()
        || !f.effects.is_empty()
        || !f.requires.is_empty()
        || !f.ensures.is_empty()
        || f.params.iter().enumerate().any(|(i, p)| {
            let valid_type = if f.params.len() == 3 && i > 0 {
                p.ty == Type::Usize && p.mode == ParamMode::Value
            } else {
                p.ty == Type::SliceU8 && p.mode == ParamMode::Borrow
            };
            !valid_type
                || !crate::source_verify::valid_local_name(&p.name)
                || p.name == "byte_range"
                || helpers.contains_key(p.name.as_str())
        })
        || f.params
            .iter()
            .enumerate()
            .any(|(i, p)| f.params[..i].iter().any(|earlier| earlier.name == p.name))
    {
        return None;
    }
    let ExprKind::Block { statements, tail } = &f.body.kind else {
        return None;
    };
    if !statements.is_empty() {
        return None;
    }
    // A dynamic window has one source and two value parameters. The
    // declaration is erased, so authenticate every argument here, including
    // in unused templates. Forwarding preserves all three ordinals exactly.
    if f.params.len() == 3 {
        let ExprKind::Call {
            name,
            args,
            type_arguments,
        } = &tail.kind
        else {
            return None;
        };
        if !type_arguments.is_empty()
            || args.len() != 3
            || !args
                .iter()
                .zip(&f.params)
                .all(|(arg, p)| matches!(&arg.kind, ExprKind::Var(v) if *v == p.name))
        {
            return None;
        }
        if name == crate::byte_ops::RANGE_NAME {
            return Some(ResultBody::Terminal(ViewOrigin {
                arity: 3,
                input: 0,
                ranges: vec![(RangeEnd::Parameter(1), RangeEnd::Parameter(2))],
            }));
        }
        // A three-parameter facade can only pass its slice and endpoints to
        // another three-parameter helper unchanged. Its target is checked by
        // the same traversal even when neither declaration is used.
        let callee = *helpers.get(name.as_str())?;
        if callee.params.len() != 3 {
            return None;
        }
        return Some(ResultBody::Forward {
            callee,
            inputs: [0, 1, 2],
            range: None,
        });
    }
    // A wrapper may add one check around the selected result of another
    // helper. Do not combine offsets, even for statically nested intervals.
    let (base, range) = match &tail.kind {
        ExprKind::Call {
            name,
            type_arguments,
            args,
        } if name == "byte_range" && type_arguments.is_empty() => {
            let [source, start, end] = args.as_slice() else {
                return None;
            };
            let ExprKind::Usize(lo) = &start.kind else {
                return None;
            };
            let hi = range_end(f, &source.kind, &end.kind)?;
            (&source.kind, Some((RangeEnd::Literal(*lo), hi)))
        }
        kind => (kind, None),
    };
    match base {
        ExprKind::Var(source) => Some(ResultBody::Terminal(ViewOrigin {
            arity: f.params.len(),
            input: f.params.iter().position(|p| &p.name == source)?,
            ranges: range.into_iter().collect(),
        })),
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
            let mut inputs = [0; 3];
            for (slot, arg) in inputs.iter_mut().zip(args) {
                let ExprKind::Var(v) = &arg.kind else {
                    return None;
                };
                *slot = f.params.iter().position(|p| &p.name == v)?;
            }
            Some(ResultBody::Forward {
                callee,
                inputs,
                range,
            })
        }
        _ => None,
    }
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
                break template.origin.clone();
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
                            origin: origin.clone(),
                        },
                    );
                    break origin;
                }
                ResultBody::Forward {
                    callee,
                    inputs,
                    range,
                } => {
                    path.push((current, inputs, range));
                    current = callee;
                }
            }
        };
        for (wrapper, inputs, range) in path.into_iter().rev() {
            origin.arity = wrapper.params.len();
            origin.input = inputs[origin.input];
            if let Some(bounds) = range {
                if origin.ranges.len() == MAX_TEMPLATE_RANGES {
                    return Err(refusal(wrapper.span, "inline view exceeds 16 range steps"));
                }
                origin.ranges.push(bounds);
            }
            resolved.insert(
                wrapper.name.clone(),
                Template {
                    id: wrapper.stable_id.clone(),
                    origin: origin.clone(),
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

/// Only the linker calls this, after the complete Project passed ordinary
/// verification. The smaller entry join may omit the sole application.
/// Validate declarations and scan every surviving use before removing any.
pub(crate) fn prune_unused_selection(program: &mut Program) -> Result<(), Vec<Diagnostic>> {
    if present(program) {
        let projection = project_selection(program)?;
        if projection.sites.is_empty() {
            *program = projection.core;
        }
    }
    Ok(())
}

fn project(authored: &Program) -> Result<Projection, Vec<Diagnostic>> {
    let projection = project_selection(authored)?;
    if projection.sites.is_empty() {
        return Err(vec![Diagnostic::io(
            "SPX-Y108",
            "inline views require one to 256 named applications",
        )]);
    }
    Ok(projection)
}

fn project_selection(authored: &Program) -> Result<Projection, Vec<Diagnostic>> {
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
    if sites.len() > 256 {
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
        // A fresh argument alias identifies the lexical block of a call.
        // Authored result names may coincide in separate arms. Never search
        // another block for a missing alias, offset or result binding.
        let mut locals = BTreeMap::new();
        let mut arguments = BTreeMap::new();
        let mut blocks = BTreeMap::new();
        for function in &checked.functions {
            let caller = function.id.as_str();
            for param in &function.params {
                if matches!(param.ty, ResolvedType::Usize | ResolvedType::SliceU8) {
                    arguments.insert((caller, &param.id), param.name.as_str());
                }
            }
            hir::function_value::walk(function, |expr| {
                let ResolvedExprKind::Block { statements, .. } = &expr.kind else {
                    return;
                };
                for stmt in statements {
                    let ResolvedStatement::Let {
                        binding,
                        value,
                        mutable,
                        ..
                    } = stmt
                    else {
                        continue;
                    };
                    if !matches!(binding.ty, ResolvedType::SliceU8 | ResolvedType::Usize) {
                        continue;
                    }
                    let name = binding.name.as_str();
                    arguments.insert((caller, &binding.id), name);
                    if !*mutable {
                        blocks
                            .entry((caller, name))
                            .and_modify(|block| *block = None)
                            .or_insert(Some(&expr.id));
                        locals
                            .entry((caller, &expr.id, name))
                            .and_modify(|pair| *pair = None)
                            .or_insert(Some((binding, value)));
                    }
                }
            });
        }
        let mut calls = Vec::new();
        for site in &self.sites {
            let invalid = || {
                vec![refusal(
                    site.span,
                    "inline view requires live byte slice inputs and a result with known provenance",
                )]
            };
            let caller = site.caller.as_str();
            let anchor = site.aliases.first().ok_or_else(invalid)?;
            let block = blocks
                .get(&(caller, anchor.as_str()))
                .copied()
                .flatten()
                .ok_or_else(invalid)?;
            let slice = |name: &str| {
                let (binding, value) = (*locals.get(&(caller, block, name))?)?;
                if binding.ty != ResolvedType::SliceU8 {
                    return None;
                }
                let origin = checked.declarations.byte_slice_provenance(&binding.id)?;
                Some((binding, value, origin))
            };
            let expected = &self
                .templates
                .values()
                .find(|t| t.id == site.helper)
                .ok_or_else(invalid)?
                .origin;
            if site.aliases.len() != site.arguments.len()
                || site.aliases.len() != expected.arity
                || site.input != expected.input
                || site.input >= site.aliases.len()
                || site.range_aliases.len() != expected.ranges.len().saturating_sub(1)
            {
                return Err(invalid());
            }
            // Even the discarded input must be live at the call.
            let window = expected.arity == 3;
            for (slot, alias) in site.aliases.iter().enumerate() {
                if !window || slot == 0 {
                    let (_, read, _) = slice(alias).ok_or_else(invalid)?;
                    if !matches!(&read.kind, ResolvedExprKind::Place(p)
                        if p.projections.is_empty() && arguments.get(&(caller, &p.root)).copied()
                            == Some(site.arguments[slot].as_str()))
                    {
                        return Err(invalid());
                    }
                }
            }
            // Bind each endpoint to the immutable snapshot at that ordinal.
            // Equal run-time values never make two distinct slots interchangeable.
            let endpoint = |slot: usize, expr: &hir::ResolvedExpr| {
                let Some(alias) = site.aliases.get(slot) else {
                    return false;
                };
                let Some(Some((binding, value))) = locals.get(&(caller, block, alias.as_str()))
                else {
                    return false;
                };
                window
                    && binding.ty == ResolvedType::Usize
                    && binding.ownership == hir::OwnershipMode::Value
                    && value.ty == ResolvedType::Usize
                    && value.ownership == hir::OwnershipMode::Value
                    && matches!(&value.kind, ResolvedExprKind::Place(p) if p.projections.is_empty()
                        && arguments.get(&(caller, &p.root)).copied() == Some(site.arguments[slot].as_str()))
                    && expr.ty == ResolvedType::Usize
                    && expr.ownership == hir::OwnershipMode::Value
                    && matches!(&expr.kind, ResolvedExprKind::Place(p) if p.root == binding.id && p.projections.is_empty())
            };
            let (binding, value, origin) = slice(&site.binding).ok_or_else(invalid)?;
            let (argument, _, actual) = slice(&site.aliases[site.input]).ok_or_else(invalid)?;
            if expected.ranges.is_empty() {
                if !matches!(&value.kind, ResolvedExprKind::Place(place)
                    if place.root == argument.id && place.projections.is_empty())
                    || actual != origin
                {
                    return Err(invalid());
                }
            }
            let mut previous = &argument.id;
            let mut prior = actual;
            for (index, &(lo, hi)) in expected.ranges.iter().enumerate() {
                let name = site.range_aliases.get(index).unwrap_or(&site.binding);
                let (next, expr, derived) = slice(name).ok_or_else(invalid)?;
                let ResolvedExprKind::ByteRange {
                    operation,
                    source,
                    start,
                    end,
                } = &expr.kind
                else {
                    return Err(invalid());
                };
                // Overlapping ranges can have identical roots. Authenticate
                // the immediate source and each bound as well as that root. A
                // symbolic end must measure that same immediate source.
                let Some((step, prefix)) = derived.ranges.split_last() else {
                    return Err(invalid());
                };
                let start_matches = match lo {
                    RangeEnd::Literal(n) => {
                        matches!(start.kind, ResolvedExprKind::Usize(m) if m == n)
                    }
                    RangeEnd::Parameter(slot) => endpoint(slot, start),
                    RangeEnd::ByteLen => false,
                };
                let end_matches = match (hi, &end.kind) {
                    (RangeEnd::Parameter(slot), _) => endpoint(slot, end),
                    (RangeEnd::Literal(hi), ResolvedExprKind::Usize(n)) => *n == hi,
                    (
                        RangeEnd::ByteLen,
                        ResolvedExprKind::Call {
                            callee,
                            type_arguments,
                            instance: None,
                            args,
                        },
                    ) => {
                        callee.as_str() == crate::byte_ops::LEN_ID
                            && type_arguments.is_empty()
                            && end.ty == ResolvedType::Usize
                            && matches!(args.as_slice(), [measured]
                                if measured.ty == ResolvedType::SliceU8
                                    && measured.ownership == hir::OwnershipMode::Borrow
                                    && matches!(&measured.kind, ResolvedExprKind::Place(p)
                                    if &p.root == previous && p.projections.is_empty()))
                    }
                    _ => false,
                };
                if operation.as_str() != crate::byte_ops::RANGE_ID
                    || !matches!(&source.kind, ResolvedExprKind::Place(p)
                        if &p.root == previous && p.projections.is_empty())
                    || !start_matches
                    || !end_matches
                    || &step.source != previous
                    || step.producer != expr.id
                    || step.start != start.id
                    || step.end != end.id
                    || prefix != prior.ranges
                    || derived.root != actual.root
                    || derived.root_kind != actual.root_kind
                    || derived.projections != actual.projections
                    || derived.projected_type != actual.projected_type
                    || derived.vector_field != actual.vector_field
                {
                    return Err(invalid());
                }
                previous = &next.id;
                prior = derived;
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
        self.templates
            .iter()
            .map(|(name, v)| {
                let mut row =
                    json!({"id":v.id,"name":name,"arity":v.origin.arity,"input":v.origin.input});
                if v.origin.ranges.len() > 1 {
                    row["ranges"] = json!(v.origin.ranges);
                } else {
                    row["range"] = json!(v.origin.ranges.first());
                }
                row
            })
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
