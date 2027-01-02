//! Opt-in cost advice for repeated text prepends. No program is executed.
use super::prepend_sites::{find, Site};
use super::*;
use semaprax::project::ProjectProgram;

struct Finding {
    path: String,
    function: String,
    site: Site,
}

struct Findings {
    total: usize,
    shown: Vec<Finding>,
}

fn collect(
    modules: &[CheckedModule<'_>],
    chosen: &dyn Fn(&str) -> bool,
    linked: Option<&ProjectProgram>,
) -> Findings {
    // Declarations and instances can share an authored site. Count it once,
    // in source order, independent of the order of instantiation.
    let mut places = BTreeMap::new();
    for module in modules.iter().filter(|module| chosen(module.path)) {
        let instances = module.instances.iter().map(|instance| &instance.function);
        for function in module.functions.iter().copied().chain(instances) {
            for site in find(function) {
                if site.update.line != 0 && site.declared.line != 0 {
                    places
                        .entry((module.path, location(site.update)))
                        .or_insert((function.id.as_str(), site));
                }
            }
        }
    }
    let total = places.len();
    let shown = places
        .into_iter()
        .take(MAX_SHOWN)
        .filter_map(|((path, _), (function, mut site))| {
            // Never expose coordinates in the compiler's joined source.
            let path = if let Some(program) = linked {
                let (source, update) = program.place_span(site.update)?;
                let (declared_in, declared) = program.place_span(site.declared)?;
                if source != declared_in || source != path {
                    return None;
                }
                site.update = update;
                site.declared = declared;
                source
            } else {
                path.to_owned()
            };
            Some(Finding {
                path,
                function: function.to_owned(),
                site,
            })
        })
        .collect();
    Findings { total, shown }
}

pub(super) fn span_json(span: Span) -> serde_json::Value {
    serde_json::json!({
        "start":span.start, "end":span.end, "line":span.line, "column":span.column
    })
}

const NOTE: &str = "If each step adds a fixed nonempty prefix and copies the growing text, \
    the total bytes copied grow quadratically. Check the iteration count and the target before changing code.";
const HELP: &str = "Where order permits, visit the pieces in reverse order and append. \
    Preserve evaluation order for effects and failures.";

pub(super) fn run(path: &Path, manifest: bool, json: bool) -> Result<(), u8> {
    let (revision, findings) = advice::checked(path, manifest, json, collect)?;
    let path = path.display().to_string();
    let total = findings.total;
    let shown = findings.shown.len();
    let omitted = total - shown;
    if json {
        let sites: Vec<_> = findings
            .shown
            .iter()
            .map(|item| {
                let site = &item.site;
                serde_json::json!({
                    "path":item.path, "function":item.function,
                    "kind":site.kind, "name":site.name, "binding":site.binding,
                    "declared":span_json(site.declared), "location":span_json(site.update)
                })
            })
            .collect();
        return publish_line(format_args!(
            "{}",
            serde_json::json!({
                "schema":"semaprax.prepend-advice.v1", "status":"verified", "path":path,
                "revision":revision, "total":total, "shown":shown, "omitted":omitted,
                "sites":sites, "note":NOTE, "help":HELP
            })
        ))
        .map_err(lost_report);
    }
    publish_line(format_args!(
        "verified {} ({revision})",
        terminal_field(&path)
    ))
    .map_err(lost_report)?;
    for item in findings.shown {
        let site = &item.site;
        publish_line(format_args!(
            "{}:{}:{}: advice[{}]: prepending to {} in {} can copy the growing text on each step\n  binding: {} at {}:{}",
            terminal_field(&item.path), site.update.line, site.update.column, site.kind,
            terminal_field(&site.name), terminal_field(&item.function),
            terminal_field(&site.binding), site.declared.line, site.declared.column
        )).map_err(lost_report)?;
    }
    publish_line(format_args!(
        "possible repeated prepends {total}, shown {shown}, omitted {omitted}"
    ))
    .map_err(lost_report)?;
    if total != 0 {
        publish_line(format_args!("note: {NOTE}\n  help: {HELP}")).map_err(lost_report)?;
    }
    Ok(())
}
