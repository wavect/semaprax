//! `check <file|project> --lint --frames [--json]`: the direct self calls that
//! keep the frame of their caller. The classification is the one of the
//! interpreter and the code generators. Nothing runs, and the advice is no
//! lint finding: it changes neither another report nor the exit status.
use super::*;
use semaprax::interpreter::MAX_CALL_DEPTH;
use semaprax::project::{retained_self_calls, RetainedFrame};

/// One call, placed in its own source.
struct Call {
    path: String,
    span: Span,
    id: String,
    name: String,
    reason: RetainedFrame,
}

struct Report {
    revision: String,
    calls: Vec<Call>,
}

pub(super) fn run(path: &Path, manifest: bool, json: bool) -> Result<(), u8> {
    let (revision, calls) = advice::checked(path, manifest, json, |modules, chosen, linked| {
        let mut calls = retained(modules, chosen);
        if let Some(linked) = linked {
            for call in &mut calls {
                if let Some((path, span)) = linked.place_span(call.span) {
                    call.path = path;
                    call.span = span;
                }
                call.name = linked.authored(&call.name);
            }
        }
        calls
    })?;
    publish(path, &Report { revision, calls }, json)
}

/// The calls of the chosen modules by path and place. The instances of one
/// generic function share their calls, so each place counts once.
fn retained(modules: &[CheckedModule<'_>], chosen: impl Fn(&str) -> bool) -> Vec<Call> {
    let mut found = BTreeMap::new();
    for module in modules.iter().filter(|module| chosen(module.path)) {
        let instances = module.instances.iter().map(|instance| &instance.function);
        for function in module.functions.iter().copied().chain(instances) {
            for (call, reason) in retained_self_calls(function) {
                // Code that the compiler adds has no authored place.
                if call.span.line == 0 {
                    continue;
                }
                let place = (module.path, location(call.span));
                found.entry(place).or_insert_with(|| Call {
                    path: module.path.to_owned(),
                    span: call.span,
                    id: function.id.as_str().to_owned(),
                    name: function.name.clone(),
                    reason,
                });
            }
        }
    }
    found.into_values().collect()
}

const LOOP: &str = "where inputs can be deep, consider a `while` loop";

impl Call {
    /// The stable name of the reason, its explanation and a suggestion.
    fn explain(&self) -> (&'static str, String, &'static str) {
        let name = &self.name;
        let outside = |why: &str| format!("`{name}` keeps a frame for every self call: {why}");
        match self.reason {
            RetainedFrame::AfterCall => (
                "after_call",
                format!("`{name}` keeps its frame here, because this call is not its whole result"),
                "where inputs can be deep, consider a `while` loop, or pass the partial result as \
                 a parameter. Either can change the order of evaluation and where arithmetic fails",
            ),
            RetainedFrame::Generic => (
                "generic",
                outside("the call enters an instance of a generic function"),
                LOOP,
            ),
            RetainedFrame::Postcondition => (
                "postcondition",
                outside("its `ensures` runs after the call returns"),
                "keep the clause. Where inputs can be deep, consider a `while` loop in this \
                 function",
            ),
            RetainedFrame::Effects => ("effects", outside("it declares effects"), LOOP),
            RetainedFrame::Yields => ("yields", outside("it declares `yields`"), LOOP),
            RetainedFrame::OwnedValue => (
                "owned_value",
                outside("it has an owned value to clean up"),
                LOOP,
            ),
            RetainedFrame::Signature => (
                "signature",
                outside("a parameter or the result falls outside the Copy scalar profile"),
                LOOP,
            ),
            RetainedFrame::Expression => (
                "expression",
                outside("it uses a value or an expression outside the scalar profile"),
                LOOP,
            ),
        }
    }
}

fn publish(path: &Path, found: &Report, json: bool) -> Result<(), u8> {
    let path = path.display().to_string();
    let revision = &found.revision;
    let total = found.calls.len();
    let shown = total.min(MAX_SHOWN);
    let omitted = total - shown;
    let calls = found.calls.iter().take(shown);
    let note = format!(
        "all active calls share a budget of {MAX_CALL_DEPTH} frames, \
         so a deep input can exhaust the budget"
    );
    if json {
        let calls: Vec<_> = calls
            .map(|call| {
                let (reason, message, help) = call.explain();
                serde_json::json!({
                    "function":call.id, "name":call.name, "path":call.path,
                    "location":{"start":call.span.start, "end":call.span.end,
                        "line":call.span.line, "column":call.span.column},
                    "reason":reason, "message":message, "help":help
                })
            })
            .collect();
        publish_line(format_args!(
            "{}",
            serde_json::json!({
                "schema":"semaprax.frame-advice.v1", "status":"verified", "path":path,
                "revision":revision, "frame_limit":MAX_CALL_DEPTH, "note":note,
                "total":total, "shown":shown, "omitted":omitted, "calls":calls
            })
        ))
        .map_err(lost_report)?;
        return Ok(());
    }
    publish_line(format_args!(
        "verified {} ({revision})",
        terminal_field(&path)
    ))
    .map_err(lost_report)?;
    for call in calls {
        let (reason, message, help) = call.explain();
        let (line, column) = (call.span.line, call.span.column);
        publish_line(format_args!(
            "{}:{line}:{column}: advice[{reason}]: {}\n  help: {help}",
            terminal_field(&call.path),
            terminal_field(&message)
        ))
        .map_err(lost_report)?;
    }
    publish_line(format_args!(
        "self calls that keep a frame {total}, shown {shown}, omitted {omitted}"
    ))
    .map_err(lost_report)?;
    if total != 0 {
        publish_line(format_args!("note: {note}")).map_err(lost_report)?;
    }
    Ok(())
}
