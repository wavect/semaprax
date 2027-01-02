//! Static author report. A target projection and an emitter refusal answer
//! different questions. Neither grants authority or runs package code.
use super::{
    graph, hir, lost_report, prepend_sites, prepends::span_json, publish_line, report, MAX_SHOWN,
};
use semaprax::backend_blockers::{self, Target};
use semaprax::hir::ResolvedExprKind;
use semaprax::package_report_v2 as package;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Read;
use std::path::Path;

fn unavailable(message: &str) -> u8 {
    eprintln!("package quality: {message}");
    1
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    let usage = || {
        eprintln!("usage: semaprax package quality FILE --target <native|wasm> --json");
        2u8
    };
    let [file, flag, target, format] = args else {
        return Err(usage());
    };
    if file.is_empty() || file.starts_with('-') || flag != "--target" || format != "--json" {
        return Err(usage());
    }
    let (backend, projection) = match target.as_str() {
        "native" => (Target::Native, "native64"),
        "wasm" => (Target::CoreWasm, "wasm32"),
        _ => return Err(usage()),
    };
    let path = Path::new(file);
    let envelope = package::generate(path, &Default::default()).map_err(|e| report(&e, false))?;
    let package: Value =
        serde_json::from_str(&envelope).map_err(|_| unavailable("invalid package report"))?;
    let payload = &package["payload"];
    // The package report uses canonical text. Analyze the authored bytes too,
    // so the locations and raw digest identify exactly what the author saw.
    let mut source = String::new();
    std::fs::File::open(path)
        .and_then(|f| {
            f.take(package::MAX_SOURCE_BYTES as u64 + 1)
                .read_to_string(&mut source)
        })
        .map_err(|_| unavailable("cannot read bounded package source"))?;
    if source.len() > package::MAX_SOURCE_BYTES {
        return Err(unavailable("source exceeds package budget"));
    }
    let program = semaprax::parse(&source, "package.spx").map_err(|e| report(&[e], false))?;
    let revision = graph::revision(&program);
    if payload["source"]["revision"] != revision {
        return Err(unavailable("package source changed during inspection"));
    }
    let checked = semaprax::verify::analyze(&program);
    let Some(resolved) = checked.resolved else {
        return Err(report(&checked.diagnostics, false));
    };
    let observed = backend_blockers::explain(
        &program,
        &revision,
        resolved.entrypoint.as_str(),
        backend,
        None,
        backend_blockers::MAX_REPORT_BYTES,
    )
    .map_err(|e| report(&e, false))?;
    let explanation: Value = serde_json::from_str(&observed.report)
        .map_err(|_| unavailable("invalid emitter report"))?;
    let fact = payload["targets"]
        .as_array()
        .and_then(|facts| facts.iter().find(|f| f["target"] == projection))
        .ok_or_else(|| unavailable("missing package target"))?;
    let exports = payload["exports"]
        .as_array()
        .ok_or_else(|| unavailable("missing package exports"))?;
    let blockers = explanation["source"]["blockers"]
        .as_array()
        .ok_or_else(|| unavailable("missing blockers"))?;
    let mut groups = BTreeMap::<&str, usize>::new();
    let mut blocked = BTreeSet::new();
    for row in blockers {
        if let Some(id) = row["id"].as_str() {
            blocked.insert(id);
        }
        if let Some(code) = row["code"].as_str() {
            *groups.entry(code).or_default() += 1;
        }
    }
    let mut sites = Vec::new();
    let mut total = 0usize;
    for function in &resolved.functions {
        for site in prepend_sites::find(function) {
            total += 1;
            if sites.len() < MAX_SHOWN && site.update.line != 0 && site.declared.line != 0 {
                sites.push(json!({"function":function.id.as_str(), "kind":site.kind,
                    "binding":site.binding,"name":site.name, "declared":span_json(site.declared),
                    "location":span_json(site.update)}));
            }
        }
    }
    let (first, omitted_paths) = first_blockers(&resolved, exports, blocked);
    let decision = if explanation["decision"] == "blocked" {
        "refuse"
    } else if fact["status"] != "available"
        || explanation["decision"] != "admitted"
        || observed.omitted != 0
        || !blockers.is_empty()
        || exports.is_empty()
        || payload["package"]["exports_unproven"] != 0
        || sites.len() != total
    {
        "unavailable"
    } else if total > 0 {
        "warn"
    } else {
        "pass"
    };
    let result = json!({
        "schema":"semaprax.package-quality.v1","source_sha256":semaprax::audit_capsule::sha256_digest(source.as_bytes()),
        "revision":revision,"package":payload["package"],"decision":decision,"target":target,
        "projection":fact, "emitter":explanation["decision"], "compiled":explanation["source"]["compiled"],
        "blockers":blockers,"groups":groups,"omitted_blockers":observed.omitted,
        "first_blockers":first,"omitted_paths":omitted_paths,
        "warnings":sites,"omitted_warnings":total-sites.len(),
        "execution":"unobserved"
    });
    let text = result.to_string();
    if text.len() > 2 * backend_blockers::MAX_REPORT_BYTES {
        return Err(unavailable("report exceeds byte limit"));
    }
    publish_line(text).map_err(lost_report)
}

/// One reverse breadth-first search finds each export's nearest directly
/// called refusal. A stable-ID ordered frontier breaks equal-length ties.
fn first_blockers<'a>(
    program: &'a hir::ResolvedProgram,
    exports: &'a [Value],
    blocked: BTreeSet<&'a str>,
) -> (Vec<Vec<&'a str>>, usize) {
    if blocked.is_empty() {
        return (Vec::new(), 0);
    }
    let mut callers = BTreeMap::<&str, BTreeSet<&str>>::new();
    for function in &program.functions {
        let mut stack = vec![&function.body];
        stack.extend(&function.requires);
        stack.extend(&function.ensures);
        while let Some(expr) = stack.pop() {
            match &expr.kind {
                ResolvedExprKind::Block { statements, tail }
                | ResolvedExprKind::VecConstructor {
                    statements, tail, ..
                } => {
                    stack.push(tail);
                    for statement in statements {
                        stack.extend(
                            (0..statement.child_count()).filter_map(|i| statement.child(i)),
                        );
                    }
                }
                other => {
                    if let ResolvedExprKind::Call { callee, .. } = other {
                        callers
                            .entry(callee.as_str())
                            .or_default()
                            .insert(function.id.as_str());
                    }
                    prepend_sites::children(expr, &mut stack);
                }
            }
        }
    }
    let mut next = BTreeMap::<&str, Option<&str>>::new();
    let mut queue = VecDeque::new();
    for id in blocked {
        next.insert(id, None);
        queue.push_back(id);
    }
    while let Some(id) = queue.pop_front() {
        for &caller in callers.get(id).into_iter().flatten() {
            if let std::collections::btree_map::Entry::Vacant(slot) = next.entry(caller) {
                slot.insert(Some(id));
                queue.push_back(caller);
            }
        }
    }
    let mut paths = Vec::new();
    let mut omitted = 0;
    let mut budget = 256 * 1024usize;
    for id in exports.iter().filter_map(|item| item["stable_id"].as_str()) {
        if !next.contains_key(id) {
            continue;
        }
        let mut path = vec![id];
        let mut bytes = id.len();
        let mut current = id;
        while let Some(to) = next[current] {
            path.push(to);
            bytes += to.len();
            current = to;
        }
        if bytes <= budget {
            budget -= bytes;
            paths.push(path);
        } else {
            omitted += 1;
        }
    }
    (paths, omitted)
}
