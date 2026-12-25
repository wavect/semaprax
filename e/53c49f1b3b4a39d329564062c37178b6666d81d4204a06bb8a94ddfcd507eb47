//! Shared bounded workspace-graph diagnostic constructors.

use std::cell::{Cell, RefCell};

use crate::ast::{ModuleUse, ModuleUseKind, Program, Span};
use crate::diagnostic::Diagnostic;

use super::{
    AuthoredDeclaration, AuthoredKind, WorkspaceResolvedModule, MAX_BUILDER_BYTES, MAX_CALLABLES,
    MAX_CALLS, MAX_CROSS_FILE_EDGES, MAX_DECLARATIONS, MAX_DEPENDENCY_DEPTH,
    MAX_ENTRY_MODULE_BYTES, MAX_FILES, MAX_OUTPUT_BYTES, MAX_TOTAL_SOURCE_BYTES, MAX_USES,
};

pub(super) const PROVIDER_MAIN_HELP: &str = "`entry` in semaprax.toml must name the module that declares `main`; every other listed source is a provider module and declares no `main`";
pub(super) const GENERIC_FUNCTION_HELP: &str = "another module can call a generic function whose parameters and result are scalars or its type parameters, and whose body names no function of a module; for other generic functions, import an ordinary function that calls it";
pub(super) const PROJECT_SIGNATURE_HELP: &str = "Project v1 function boundaries admit only Copy scalar values except `usize`, and Option and Result of Copy scalars; pass a `usize` as `i64` with `i64_from_usize(n)`; keep records, classes, and variants inside functions, or select a project profile that explicitly admits the required public carrier";

/// Canonical shared wire object for every artifact that embeds Workspace
/// Semantic Graph limits. The values derive from the limits enforced by the
/// graph builder, rather than being separately restated by each consumer.
pub(crate) fn push_workspace_graph_limits(output: &mut crate::bounded_output::CappedString) {
    use std::fmt::Write as _;

    write!(
        output,
        "{{\"max_managed_files\":{MAX_FILES},\"max_reachable_modules\":{MAX_FILES},\"max_entry_module_bytes\":{MAX_ENTRY_MODULE_BYTES},\"max_total_source_bytes\":{MAX_TOTAL_SOURCE_BYTES},\"max_declarations\":{MAX_DECLARATIONS},\"max_callables\":{MAX_CALLABLES},\"max_call_sites\":{MAX_CALLS},\"max_uses\":{MAX_USES},\"max_resolved_cross_file_edges\":{MAX_CROSS_FILE_EDGES},\"max_dependency_depth\":{MAX_DEPENDENCY_DEPTH},\"max_builder_bytes\":{MAX_BUILDER_BYTES},\"max_manifest_bytes\":1048576,\"max_output_bytes\":{MAX_OUTPUT_BYTES},\"max_retained_generations\":32,\"max_staging_attempts\":32,\"max_unexpected_inventory_entries\":0}}"
    )
    .expect("writing to a string cannot fail");
}

pub(super) fn use_error(program: &Program, module_use: &ModuleUse, message: &str) -> Diagnostic {
    Diagnostic::error("SPX-G172", message, module_use.span).at_path(&program.path)
}

fn preview(value: &str) -> (&str, &str) {
    let mut end = value.len().min(128);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (&value[..end], if end == value.len() { "" } else { "…" })
}

pub(super) fn explain_import_target(
    error: Diagnostic,
    requested: &ModuleUse,
    target: &AuthoredDeclaration<'_>,
) -> Diagnostic {
    let (id, suffix) = preview(&requested.persistent_id);
    let (owner, owner_suffix) = preview(target.module);
    let path = target.path;
    let kind = match target.kind {
        AuthoredKind::Function => "function",
        AuthoredKind::Type => "type",
        AuthoredKind::Protocol => "protocol",
        AuthoredKind::Other => "non-importable declaration",
    };
    let advice = if !target.explicit {
        "this identity is automatic. Give the provider an explicit @id and import that identity"
    } else if target.kind == AuthoredKind::Other {
        "only functions, types and protocols can be imported"
    } else if target.module != requested.target_module {
        "the requested provider differs. Check the from clause and declaration kind"
    } else {
        "the import kind differs. Match the declaration kind in the use clause"
    };
    error.with_help(crate::bounded_output::budgeted_format(format_args!(
        "identity {id:?}{suffix} belongs to a {kind} in module {owner:?}{owner_suffix}. {advice}. Inspect it with `semaprax query '{path}'`"
    )))
}

pub(super) fn duplicate_target_error(
    program: &Program,
    requested: &ModuleUse,
    earlier: &[ModuleUse],
) -> Diagnostic {
    let error = use_error(
        program,
        requested,
        "the same workspace target is imported more than once",
    );
    let Some(first) = earlier
        .iter()
        .find(|item| item.kind == requested.kind && item.persistent_id == requested.persistent_id)
    else {
        return error;
    };
    let (alias, suffix) = preview(&first.alias);
    let Span { line, column, .. } = first.span;
    error.with_help(crate::bounded_output::budgeted_format(format_args!(
        "this target was already imported as {alias:?}{suffix} at {line}:{column}. Remove the duplicate use and reuse that alias"
    )))
}

pub(super) fn alias_conflict_error(
    program: &Program,
    requested: &ModuleUse,
    earlier: &[ModuleUse],
) -> Diagnostic {
    let error = use_error(
        program,
        requested,
        "alias is duplicated or shadows a local/prelude declaration",
    );
    let name = requested.alias.as_str();
    let (alias, suffix) = preview(name);
    let earlier_use = earlier
        .iter()
        .find(|item| item.kind == requested.kind && item.alias == name);
    let local = || match requested.kind {
        ModuleUseKind::Function => program
            .functions
            .iter()
            .find(|item| item.name == name)
            .map(|item| ("local function", item.name_span))
            .or_else(|| {
                program
                    .interfaces
                    .iter()
                    .flat_map(|interface| &interface.imports)
                    .find(|item| item.name == name)
                    .map(|item| ("interface import", item.name_span))
            }),
        ModuleUseKind::Type => program
            .types
            .iter()
            .find(|item| item.name == name)
            .map(|item| ("local type", item.name_span)),
        ModuleUseKind::Protocol => program
            .protocols
            .iter()
            .find(|item| item.name == name)
            .map(|item| ("local protocol", item.name_span)),
    };
    let advice = "Choose a fresh alias after `as` and update its uses";
    let help = if let Some((kind, Span { line, column, .. })) = earlier_use
        .map(|item| ("earlier import", item.span))
        .or_else(local)
    {
        crate::bounded_output::budgeted_format(format_args!(
            "alias {alias:?}{suffix} conflicts with the {kind} at {line}:{column}. {advice}"
        ))
    } else {
        let kind = match requested.kind {
            ModuleUseKind::Type => "a prelude type",
            ModuleUseKind::Function if name == "main" => "the entry function",
            _ => "a built-in operation",
        };
        crate::bounded_output::budgeted_format(format_args!(
            "alias {alias:?}{suffix} is reserved for {kind}. {advice}"
        ))
    };
    error.with_help(help)
}

/// The one explicit identity of the wanted kind in the provider that is close
/// to the missing spelling. Ties and distant names suggest nothing.
fn nearest_identity<'a>(
    module_use: &ModuleUse,
    authored: &std::collections::BTreeMap<&'a str, AuthoredDeclaration<'_>>,
) -> Option<&'a str> {
    let wanted = module_use.persistent_id.as_str();
    let kind = match module_use.kind {
        ModuleUseKind::Function => AuthoredKind::Function,
        ModuleUseKind::Type => AuthoredKind::Type,
        ModuleUseKind::Protocol => AuthoredKind::Protocol,
    };
    if wanted.len() > 64 {
        return None;
    }
    let (mut nearest, mut distance, mut tied) = (None, 2 + wanted.len() / 5, false);
    for (identity, target) in authored {
        if !target.explicit
            || target.kind != kind
            || target.module != module_use.target_module
            || identity.len() > 64
        {
            continue;
        }
        let next = crate::source_verify::edit_distance(wanted.as_bytes(), identity.as_bytes());
        if next < distance {
            (nearest, distance, tied) = (Some(*identity), next, false);
        } else if next == distance {
            tied = true;
        }
    }
    nearest.filter(|_| !tied)
}

/// Advisory lookup from the already validated provider inventory; no source
/// read or repair authority. At most 128 bytes of each
/// label are escaped, beside a portable provider path of at most 240 bytes.
pub(super) fn unknown_import_error(
    program: &Program,
    module_use: &ModuleUse,
    modules: &std::collections::BTreeMap<&str, &str>,
    authored: &std::collections::BTreeMap<&str, AuthoredDeclaration<'_>>,
) -> Diagnostic {
    let diagnostic = use_error(program, module_use, "persistent target identity is unknown");
    let Some(provider_path) = modules.get(module_use.target_module.as_str()) else {
        return diagnostic;
    };
    let (identity, identity_suffix) = preview(&module_use.persistent_id);
    let (module, module_suffix) = preview(&module_use.target_module);
    // Inventory paths contain only portable alphanumeric/._-/ bytes and
    // cannot start with an option prefix. Single quotes keep the query operand
    // literal; debug-escaped labels cannot inject additional help lines.
    let nearest = nearest_identity(module_use, authored)
        .map(|identity| {
            crate::bounded_output::budgeted_format(format_args!(
                "; the nearest declared identity there is {identity:?}"
            ))
        })
        .unwrap_or_default();
    diagnostic.with_help(crate::bounded_output::budgeted_format(format_args!(
        "imported identity {identity:?}{identity_suffix} was not found in provider module {module:?}{module_suffix}; run `semaprax query '{provider_path}'` to list its declarations, then use the exact explicit @id and declaration kind{nearest}"
    )))
}

pub(super) fn graph_error(code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::io(code, message)
}

pub(super) fn project_function_error(
    module: &WorkspaceResolvedModule,
    message: impl Into<String>,
    span: Option<Span>,
) -> Diagnostic {
    Diagnostic::error(
        "SPX-G172",
        message,
        span.unwrap_or(Span {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        }),
    )
    .at_path(&module.path)
}

pub(super) fn limit_error(field: &'static str, maximum: usize) -> Diagnostic {
    let mut error = graph_error(
        "SPX-G171",
        crate::bounded_output::budgeted_format(format_args!(
            "Workspace Semantic Graph `{field}` exceeds {maximum}"
        )),
    );
    // Preserve the formatter's original debit and first refusal. The fixed
    // default-limit message needs no backing when that formatter is exhausted.
    if field == "builder_bytes" && maximum == MAX_BUILDER_BYTES && error.message.is_empty() {
        const DEFAULT_MESSAGE: &str = "Workspace Semantic Graph `builder_bytes` exceeds 134217728";
        const { assert!(MAX_BUILDER_BYTES == 134_217_728) };
        error.message = std::borrow::Cow::Borrowed(DEFAULT_MESSAGE);
    }
    if field != "builder_bytes" {
        return error;
    }
    let help = builder_bytes_help(maximum);
    if help.is_empty() {
        return error;
    }
    error.with_help(help)
}

/// Which of the two `builder_bytes` bounds refused.
///
/// The static admission pre-charge forecasts the whole build before the graph
/// builder allocates anything; live accumulation charges the structures the
/// builder really allocates. Both refuse with `SPX-G171` and the same budget,
/// so without this the diagnostic cannot tell an author whether factoring the
/// source differently could possibly help.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BuilderPhase {
    Precharge,
    Live,
}

thread_local! {
    static BUILDER_PHASE: Cell<BuilderPhase> = const { Cell::new(BuilderPhase::Live) };
    static PRECHARGE_MODULES: Cell<usize> = const { Cell::new(0) };
    static PRECHARGE_BYTES: Cell<usize> = const { Cell::new(0) };
    static PRECHARGE_DOMINANT: RefCell<Option<(String, usize)>> = const { RefCell::new(None) };
    static PRECHARGE_PENDING: RefCell<Option<String>> = const { RefCell::new(None) };
    static PRECHARGE_SEQUENTIAL: RefCell<Option<SequentialRefusal>> = const { RefCell::new(None) };
    // Distinct later-validation attribution never impersonates a module's
    // resolving or retained-output step. All old sequential records stay whole.
    static PRECHARGE_LATER: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

/// One refused step of the final uncached forecast. That forecast is a
/// sequential peak over retained filtered output, not a sum of complete module
/// forecasts, so a summed attribution cannot describe it.
#[derive(Clone)]
struct SequentialRefusal {
    path: String,
    earlier: usize,
    retained: usize,
    additional: usize,
    resolving: bool,
}

/// Restores the previous phase on drop, so a pre-charge nested inside another
/// one cannot leave live accumulation mislabelled.
pub(super) struct PrechargeScope(BuilderPhase);

impl Drop for PrechargeScope {
    fn drop(&mut self) {
        BUILDER_PHASE.with(|phase| phase.set(self.0));
    }
}

pub(super) fn precharge_scope() -> PrechargeScope {
    PrechargeScope(BUILDER_PHASE.with(|phase| phase.replace(BuilderPhase::Precharge)))
}

/// Start one forecast pass. Every fallback receipt re-costs each module, so
/// attribution keeps only the pass that is currently running.
pub(super) fn begin_precharge_pass() {
    PRECHARGE_LATER.with(|later| later.set(None));
    PRECHARGE_MODULES.with(|modules| modules.set(0));
    PRECHARGE_BYTES.with(|bytes| bytes.set(0));
    PRECHARGE_DOMINANT.with(|dominant| *dominant.borrow_mut() = None);
    PRECHARGE_PENDING.with(|pending| *pending.borrow_mut() = None);
    PRECHARGE_SEQUENTIAL.with(|sequential| *sequential.borrow_mut() = None);
}

/// Name the module whose own forecast is being computed. One module's
/// forecast can exceed the budget on its own, which is a different author
/// remedy from a sum over modules that each fit.
pub(super) fn begin_precharge_module(path: &str) {
    PRECHARGE_PENDING.with(|pending| *pending.borrow_mut() = Some(path.to_owned()));
}

/// Record one module's forecast. Modules are costed in canonical path order
/// and only a strictly larger forecast replaces the dominant module, so the
/// retained attribution is deterministic.
pub(super) fn record_precharge_module(path: &str, bytes: usize) {
    PRECHARGE_PENDING.with(|pending| *pending.borrow_mut() = None);
    PRECHARGE_MODULES.with(|modules| modules.set(modules.get().saturating_add(1)));
    PRECHARGE_BYTES.with(|total| total.set(total.get().saturating_add(bytes)));
    PRECHARGE_DOMINANT.with(|dominant| {
        let mut dominant = dominant.borrow_mut();
        if dominant.as_ref().is_none_or(|(_, seen)| bytes > *seen) {
            *dominant = Some((path.to_owned(), bytes));
        }
    });
}

/// Name the sequential step that is about to refuse. `resolving` marks the
/// complete forecast of the module being resolved beside earlier retained
/// output; otherwise `additional` is that module's own retained output.
pub(super) fn record_sequential_precharge_refusal(
    path: &str,
    earlier: usize,
    retained: usize,
    additional: usize,
    resolving: bool,
) {
    PRECHARGE_SEQUENTIAL.with(|sequential| {
        *sequential.borrow_mut() = Some(SequentialRefusal {
            path: path.to_owned(),
            earlier,
            retained,
            additional,
            resolving,
        });
    });
}

/// Preserve the whole-module retained SUM and the independent later MAX /
/// canonical-directory window as its own refusing static bound.
pub(super) fn record_retained_validation_precharge_refusal(
    modules: usize,
    retained: usize,
    additional: usize,
) {
    PRECHARGE_LATER.with(|later| later.set(Some((modules, retained, additional))));
}

/// A fitting sequential pass charges its peak, not the sum of the module
/// forecasts it recorded, so later live attribution must report that peak.
pub(super) fn complete_sequential_precharge(forecast: usize) {
    PRECHARGE_BYTES.with(|bytes| bytes.set(forecast));
}

/// Name the bound that refused and the module that drove it. The message
/// itself stays byte-identical, because nested workspace routes remap a
/// `builder_bytes` refusal by comparing it exactly.
fn builder_bytes_help(maximum: usize) -> String {
    crate::bounded_output::budgeted_format(format_args!("{}", BorrowedBuilderHelp(maximum)))
}
/// Borrow report content only; this is never a budget or publication owner.
pub(super) struct BorrowedBuilderHelp(pub(super) usize);
impl std::fmt::Display for BorrowedBuilderHelp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write_builder_bytes_help(self.0, f)
    }
}
fn write_builder_bytes_help(maximum: usize, output: &mut dyn std::fmt::Write) -> std::fmt::Result {
    let precharge = BUILDER_PHASE.with(Cell::get) == BuilderPhase::Precharge;
    let modules = PRECHARGE_MODULES.with(Cell::get);
    let forecast = PRECHARGE_BYTES.with(Cell::get);
    PRECHARGE_DOMINANT.with(|dominant| {
        let dominant = dominant.borrow();
        PRECHARGE_PENDING.with(|pending| {
            let pending = pending.borrow();
    if let (true, Some(path)) = (precharge, pending.as_ref()) {
        return write!(output,
            "the static admission pre-charge refused before the graph builder ran, while forecasting module `{path}` on its own: that one module does not fit the {maximum}-byte budget, which already carries {forecast} bytes for {modules} earlier module(s). Splitting `{path}` into several modules cannot reduce the forecast, because the pre-charge sums every reachable module; reducing its admitted source can."
        );
    }
    if precharge {
        if let Some((modules,retained,additional)) = PRECHARGE_LATER.with(Cell::get) {
            return write!(output,
                "the static admission pre-charge refused before the graph builder ran, in its final retained-validation forecast: all {modules} module(s) retain {retained} bytes of filtered output, and one function's maximum rebuild scratch plus the canonical lookup directory requires {additional} more bytes beside that complete retained output, which exceeds the {maximum}-byte budget. Resolver and fixed-function allowances remain complete; no individual module owns this later cross-module window."
            );
        }
    }
    PRECHARGE_SEQUENTIAL.with(|sequential| {
        let sequential = sequential.borrow();
    if let (true, Some(step)) = (precharge, sequential.as_ref()) {
        let SequentialRefusal {
            path,
            earlier,
            retained,
            additional,
            resolving,
        } = step;
        return if *resolving {
            write!(output,
                "the static admission pre-charge refused before the graph builder ran, in its final sequential uncached forecast: {earlier} earlier module(s) retain {retained} bytes of filtered output, and resolving `{path}` adds its complete {additional}-byte forecast, which exceeds the {maximum}-byte budget. Each complete module forecast is charged only while that module resolves; reducing the admitted source of `{path}` or the output retained by earlier modules can reduce this peak."
            )
        } else {
            write!(output,
                "the static admission pre-charge refused before the graph builder ran, in its final sequential uncached forecast: {earlier} earlier module(s) retain {retained} bytes of filtered output, and `{path}` retains {additional} more bytes, which exceeds the {maximum}-byte budget. Retained output sums every reachable module, so splitting one module into several cannot reduce it; removing a dependency or reducing total reachable source can."
            )
        };
    }
    match (precharge, dominant.as_ref()) {
        (true, Some((path, bytes))) => write!(output,
            "the static admission pre-charge refused before the graph builder ran: forecasting {modules} reachable module(s) already reaches {forecast} bytes of the {maximum}-byte budget, and `{path}` alone forecasts {bytes} bytes of retained resolver state. The pre-charge sums every reachable module, so splitting one module into several cannot reduce it; removing a dependency or reducing total reachable source can."
        ),
        (true, None) => write!(output,
            "the static admission pre-charge refused before the graph builder ran, and before any single module was fully costed against the {maximum}-byte budget."
        ),
        (false, Some((path, bytes))) => write!(output,
            "live graph construction, not the static admission pre-charge, exceeded the budget: the pre-charge forecast {forecast} bytes for {modules} module(s) and fit within {maximum}, with `{path}` the largest at {bytes} bytes. Reducing reachable source is the only lever; the forecast itself was not the refusing bound."
        ),
        (false, None) => write!(output,
            "live graph construction, not the static admission pre-charge, exceeded the {maximum}-byte budget while allocating workspace graph structure."
        ),
    }
    })
        })
    })
}
/// Evidence belongs to the final resolved-core attempt, captured before its
/// budget is restored. Neither earlier retries nor diagnostic rendering replace it.
pub(super) fn live_builder_refusal(
    maximum: usize,
    refusal: Option<crate::bounded_output::ReservationRefusal>,
) -> Diagnostic {
    let diagnostic = limit_error("builder_bytes", maximum);
    let evidence = match refusal {
        Some(refusal) => crate::bounded_output::budgeted_format(format_args!(
            "resolved-core phase first sticky ledger refusal: requested {} bytes with {} remaining and {} reserved floor. Authenticated internal stage: {}. These are cumulative reservation bytes, not a retained-memory forecast or process RSS; the exact inner operation is unknown.",
            refusal.requested,
            refusal.remaining,
            refusal.floor,
            refusal.stage.map_or("unknown", |stage| stage.label()),
        )),
        None => crate::bounded_output::budgeted_format(format_args!(
            "resolved-core phase refused; the first reservation and exact inner operation are unknown."
        )),
    };
    if evidence.is_empty() {
        return diagnostic;
    }
    let help = match diagnostic.help.as_deref() {
        Some(help) => crate::bounded_output::budgeted_format(format_args!("{help} {evidence}")),
        None => evidence,
    };
    if help.is_empty() {
        diagnostic
    } else {
        diagnostic.with_help(help)
    }
}

/// Render the already captured compiler call site only at the ordinary outward
/// report boundary. Active/refused report scopes retain the existing omission.
pub(super) fn live_builder_refusal_at(
    maximum: usize,
    refusal: Option<crate::bounded_output::ReservationRefusal>,
    site: Option<crate::bounded_output::ReservationSite>,
) -> Diagnostic {
    let mut diagnostic = live_builder_refusal(maximum, refusal);
    if crate::bounded_output::active_remaining().is_some() || refusal.is_none() {
        return diagnostic;
    }
    if let Some(site) = site {
        if let Some(help) = diagnostic.help.as_mut() {
            use std::fmt::Write as _;
            let _ = write!(
                help,
                " Reservation caller: {}:{}:{}.",
                site.file(),
                site.line(),
                site.column()
            );
        }
    }
    diagnostic
}

#[cfg(test)]
mod refusal_tests;

mod invocation;
pub(super) use invocation::enter as invocation_scope;

#[cfg(test)]
mod borrowed_help_tests;

#[cfg(test)]
pub(super) mod constructor_report_before;

pub(in crate::workspace_graph) mod initial;
