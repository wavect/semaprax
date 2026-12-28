//! Independent in-memory standalone checks sharing only process initialization.
use super::cli::editor_buffer::{attach::attach, session_inventory, Inventory};
use semaprax::diagnostic::Severity;
use semaprax::{graph, parse};
use sha2::{Digest, Sha256};
use std::fmt::{self, Write as _};
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::path::Path;

const REQUEST: usize = 1 << 20;
const SOURCE: usize = 256 << 10;
const RESPONSE: usize = 4 << 20;
const ITEMS: usize = 32;
const SESSION_FRAMES: usize = 64;
const SESSION_ITEMS: usize = 128;
const SESSION_INPUT: usize = 8 << 20;
const SESSION_OUTPUT: usize = 16 << 20;

// No prefix reaches stdout on a compiler or envelope budget refusal.
#[derive(Default)]
struct Response(String);

impl fmt::Write for Response {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > RESPONSE - self.0.len() {
            return Err(fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

fn analyze(
    source: &str,
) -> (
    Option<semaprax::ast::Program>,
    Vec<semaprax::diagnostic::Diagnostic>,
) {
    match parse(source, "probe.spx") {
        Ok(program) => {
            let diagnostics = semaprax::verify::analyze(&program).diagnostics;
            (Some(program), diagnostics)
        }
        Err(error) => (None, vec![error]),
    }
}

// One-shot clients hold the original source for the lifetime of the response.
// This projection cannot be replayed as a revision or a batch receipt.
fn brief() -> Result<(), u8> {
    let mut source = String::new();
    io::stdin()
        .lock()
        .take(SOURCE as u64 + 1)
        .read_to_string(&mut source)
        .map_err(|_| reject("expected a bounded UTF-8 source"))?;
    if source.len() > SOURCE {
        return Err(reject("source exceeds 262144 bytes"));
    }
    let (out, failed) =
        render_brief(&source).map_err(|_| reject("response exceeds 4194304 bytes"))?;
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(out.0.as_bytes())
        .and_then(|_| stdout.flush())
        .map_err(|_| reject("could not write response"))?;
    if failed {
        Err(1)
    } else {
        Ok(())
    }
}

// This route inspects the exact verified standalone module, never a project.
fn fs_readonly() -> Result<(), u8> {
    let mut source = String::new();
    io::stdin()
        .lock()
        .take(SOURCE as u64 + 1)
        .read_to_string(&mut source)
        .map_err(|_| reject("expected a bounded UTF-8 source"))?;
    if source.len() > SOURCE {
        return Err(reject("source exceeds 262144 bytes"));
    }
    let hash = semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()));
    let (program, diagnostics) = match parse(&source, "probe.spx") {
        Ok(program) => {
            let analysis = semaprax::verify::analyze(&program);
            (analysis.resolved.map(|_| program), analysis.diagnostics)
        }
        Err(error) => (None, vec![error]),
    };
    let mut writers = Vec::new();
    let mut permits = Vec::new();
    if let Some(program) = &program {
        permits.extend(program.permits.iter().map(String::as_str));
        let mut collect = |function: &semaprax::ast::Function| {
            if function.effects.iter().any(|effect| effect == "fs.write") {
                writers.push(function.stable_id.clone());
            }
        };
        for function in &program.functions {
            collect(function);
        }
        for ty in &program.types {
            if let semaprax::ast::TypeDeclarationKind::Class { methods, .. } = &ty.kind {
                for method in methods {
                    collect(method);
                }
            }
        }
    }
    permits.sort_unstable();
    writers.sort_unstable();
    let status = if program.is_none() {
        "invalid"
    } else if permits.contains(&"fs.write") {
        "denied"
    } else {
        "allowed"
    };
    let mut out = Response::default();
    let rendered = (|| -> Result<(), fmt::Error> {
        write!(
            out,
            r#"{{"schema":"semaprax.check-fs-readonly.v1","source":"sha256:{hash:x}","status":"{status}","permits":["#
        )?;
        for (i, permit) in permits.iter().enumerate() {
            if i != 0 {
                out.write_char(',')?;
            }
            out.write_str(&semaprax::diagnostic::quote_json(permit))?;
        }
        out.write_str(r#"],"writers":["#)?;
        for (i, id) in writers.iter().enumerate() {
            if i != 0 {
                out.write_char(',')?;
            }
            out.write_str(&semaprax::diagnostic::quote_json(id))?;
        }
        out.write_str(r#"],"diagnostics":["#)?;
        for (i, diagnostic) in diagnostics.iter().enumerate() {
            if i != 0 {
                out.write_char(',')?;
            }
            diagnostic.write_json(&mut out)?;
        }
        out.write_str("]}\n")
    })();
    rendered.map_err(|_| reject("response exceeds 4194304 bytes"))?;
    io::stdout()
        .lock()
        .write_all(out.0.as_bytes())
        .map_err(|_| reject("could not write response"))?;
    if status == "allowed" {
        Ok(())
    } else {
        Err(1)
    }
}

fn render_brief(source: &str) -> Result<(Response, bool), fmt::Error> {
    let (program, diagnostics) = analyze(source);
    let failed = program.is_none() || diagnostics.iter().any(|d| d.severity.is_error());
    let mut out = Response::default();
    write!(out, "[{}", u8::from(failed))?;
    for item in diagnostics {
        let span = item
            .span
            .map_or_else(|| "null".to_owned(), |s| format!("[{},{}]", s.start, s.end));
        write!(
            out,
            r#",["{}","{}",{},{}]"#,
            item.severity.as_str(),
            item.code,
            span,
            semaprax::diagnostic::quote_json(&item.message)
        )?;
    }
    out.write_str("]\n")?;
    Ok((out, failed))
}

// A summary can represent many programs. It has no revision or edit authority.
fn diagnostic_summary(source: &str) -> (serde_json::Value, bool) {
    let (_, diagnostics) = analyze(source);
    let errors = diagnostics.iter().filter(|d| d.severity.is_error()).count();
    let first = diagnostics
        .iter()
        .find(|d| d.severity.is_error())
        .or_else(|| diagnostics.first());
    let summary = if let Some(first) = first {
        let span = first.span.map(|s| [s.start, s.end]);
        serde_json::json!([errors, diagnostics.len() - errors, first.code, span])
    } else {
        serde_json::json!([])
    };
    (summary, errors != 0)
}

// Group only the projection. Every input still gets an independent analysis,
// including distinct programs with identical first diagnostics.
fn render_triage(sources: &[String], request: &[u8]) -> Result<(Response, bool), fmt::Error> {
    let mut runs: Vec<(usize, serde_json::Value)> = Vec::new();
    let mut failed = false;
    for source in sources {
        let (summary, rejected) = diagnostic_summary(source);
        failed |= rejected;
        if let Some((count, prior)) = runs.last_mut() {
            if *prior == summary {
                *count += 1;
                continue;
            }
        }
        runs.push((1, summary));
    }
    let mut out = Response::default();
    let hash = semaprax::digest_hex::LowerHex(Sha256::digest(request));
    write!(
        out,
        r#"{{"schema":"semaprax.check-triage.v1","request":"sha256:{hash:x}","runs":["#
    )?;
    for (i, (count, summary)) in runs.into_iter().enumerate() {
        if i != 0 {
            out.write_char(',')?;
        }
        write!(out, "[{count}")?;
        for field in summary.as_array().ok_or(fmt::Error)? {
            write!(out, ",{field}")?;
        }
        out.write_char(']')?;
    }
    out.write_str("]}\n")?;
    Ok((out, failed))
}

// Ordinary diagnostics and the lint projection must describe one analysis.
// A rejected source or an unavailable advisory report still has a verdict.
fn render_lint(source: &str, request: &[u8]) -> Result<(Response, bool), fmt::Error> {
    let (diagnostics, review) = match parse(source, "probe.spx") {
        Ok(program) => {
            let checked = semaprax::verify::analyze(&program);
            let review = super::lint::session_review(source, &program, &checked);
            (checked.diagnostics, review)
        }
        Err(error) => (vec![error], None),
    };
    let failed = diagnostics.iter().any(|d| d.severity == Severity::Error);
    let hash = semaprax::digest_hex::LowerHex(Sha256::digest(request));
    let mut out = Response::default();
    write!(
        out,
        r#"{{"schema":"semaprax.editor-lint.v1","request":"sha256:{hash:x}","items":[[{}"#,
        u8::from(failed)
    )?;
    for diagnostic in diagnostics {
        out.write_char(',')?;
        diagnostic.write_json(&mut out)?;
    }
    out.write_str(r#"]],"review":"#)?;
    // Reserve the closing brace and LF before committing an optional report.
    let payload = review
        .as_deref()
        .and_then(|raw| raw.strip_suffix('\n'))
        .filter(|raw| raw.len() + 2 <= RESPONSE - out.0.len())
        .unwrap_or("null");
    out.write_str(payload)?;
    out.write_str("}\n")?;
    Ok((out, failed))
}

fn render(
    sources: &[String],
    verdict_request: Option<&[u8]>,
) -> Result<(Response, bool), fmt::Error> {
    let mut out = Response::default();
    if let Some(request) = verdict_request {
        let hash = semaprax::digest_hex::LowerHex(Sha256::digest(request));
        write!(
            out,
            r#"{{"schema":"semaprax.check-verdict.v1","request":"sha256:{hash:x}","items":["#
        )?;
    } else {
        out.write_str(r#"{"schema":"semaprax.check-batch.v1","items":["#)?;
    }
    let mut failed = false;
    for (index, source) in sources.iter().enumerate() {
        if index != 0 {
            out.write_char(',')?;
        }
        let (program, diagnostics) = analyze(source);
        let rejected = diagnostics.iter().any(|d| d.severity == Severity::Error);
        let verified = program.as_ref().filter(|_| !rejected);
        let exit = u8::from(verified.is_none());
        failed |= exit != 0;
        if verdict_request.is_some() {
            write!(out, "[{exit}")?;
        } else {
            let hash = semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()));
            write!(
                out,
                r#"{{"index":{index},"source":"sha256:{hash:x}","rows":["#
            )?;
        }
        // The rows a single `check --json` prints; a verdict stays compact.
        let mut fixes = if verdict_request.is_some() {
            Vec::new()
        } else {
            attach(source, Path::new("probe.spx"), &diagnostics)
        }
        .into_iter();
        for (i, diagnostic) in diagnostics.iter().enumerate() {
            if i != 0 || verdict_request.is_some() {
                out.write_char(',')?;
            }
            if verdict_request.is_some() {
                diagnostic.write_json(&mut out)?;
                continue;
            }
            let mut row = String::new();
            diagnostic.write_json_row(&mut row)?;
            if let Some(fix) = fixes.next().flatten() {
                row.pop();
                write!(row, ",\"fix\":{fix}}}")?;
            }
            out.write_str(&row)?;
        }
        if verdict_request.is_some() {
            out.write_char(']')?;
            continue;
        }
        if let Some(program) = verified {
            if !diagnostics.is_empty() {
                out.write_char(',')?;
            }
            write!(
                out,
                r#"{{"status":"verified","path":"probe.spx","revision":"{}"}}"#,
                graph::revision(program)
            )?;
        }
        write!(out, r#"],"exit":{exit}}}"#)?;
    }
    out.write_str("]}\n")?;
    Ok((out, failed))
}

const EDIT_RANGES: usize = 128;
type Replacement = (usize, usize, String);

/// All offsets refer to the unmodified previous frame. Validate the whole
/// change and its final size before allocating a candidate or running HIR.
fn apply_edits(previous: &str, line: &[u8], multi: bool, source_left: usize) -> Result<String, u8> {
    let (base, ranges): (String, Vec<Replacement>) = if multi {
        serde_json::from_slice(line).map_err(|_| reject("invalid multi-edit frame"))?
    } else {
        let (base, start, end, replacement) =
            serde_json::from_slice(line).map_err(|_| reject("invalid edit frame"))?;
        (base, vec![(start, end, replacement)])
    };
    let digest = semaprax::digest_hex::LowerHex(Sha256::digest(previous.as_bytes()));
    if base != format!("sha256:{digest:x}") {
        return Err(reject("stale edit source"));
    }
    if !(1..=EDIT_RANGES).contains(&ranges.len()) {
        return Err(reject("expected 1..128 edit ranges"));
    }
    let mut size = previous.len();
    let mut last_start = None;
    let mut cursor = 0;
    for &(start, end, ref replacement) in &ranges {
        if last_start.is_some_and(|last| start <= last)
            || start < cursor
            || start > end
            || !previous.is_char_boundary(start)
            || !previous.is_char_boundary(end)
        {
            return Err(reject("invalid edit span"));
        }
        // Non-overlap bounds total removed bytes by the previous source.
        // Added bytes are bounded by the JSON frame.
        size = size - (end - start) + replacement.len();
        last_start = Some(start);
        cursor = end;
    }
    if size > SOURCE || size > source_left {
        return Err(reject("edit source limit exceeded"));
    }
    let mut next = String::with_capacity(size);
    cursor = 0;
    for (start, end, replacement) in ranges {
        next.push_str(&previous[cursor..start]);
        next.push_str(&replacement);
        cursor = end;
    }
    next.push_str(&previous[cursor..]);
    Ok(next)
}

enum EditReply {
    Brief,
    Full,
    Summary,
}

// Each accepted frame advances only this private in-memory source.
fn edits(multi: bool, reply: EditReply) -> Result<(), u8> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut source: Option<String> = None;
    let (mut frames, mut input_left, mut output_left, mut source_left) =
        (0, SESSION_INPUT, SESSION_OUTPUT, SESSION_INPUT);
    let mut failed = false;
    loop {
        let mut line = Vec::new();
        let n = input
            .by_ref()
            .take((REQUEST + 2).min(input_left + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| reject("invalid edit frame"))?;
        if n == 0 && frames != 0 {
            break;
        }
        if frames == SESSION_FRAMES || n > input_left {
            return Err(reject("session input or frame limit exceeded"));
        }
        input_left -= n;
        if line.pop() != Some(b'\n') || line.contains(&b'\r') || line.len() > REQUEST {
            return Err(reject("edits require bounded LF-terminated JSON lines"));
        }
        let next = if let Some(previous) = &source {
            apply_edits(previous, &line, multi, source_left)?
        } else {
            let (initial,): (String,) =
                serde_json::from_slice(&line).map_err(|_| reject("invalid initial edit frame"))?;
            if initial.len() > SOURCE || initial.len() > source_left {
                return Err(reject("edit source limit exceeded"));
            }
            initial
        };
        let (response, rejected) = match reply {
            EditReply::Brief => render_brief(&next),
            EditReply::Full => render(std::slice::from_ref(&next), None),
            EditReply::Summary => {
                let (summary, rejected) = diagnostic_summary(&next);
                let mut out = Response::default();
                writeln!(out, "{summary}").map(|()| (out, rejected))
            }
        }
        .map_err(|_| reject("response exceeds 4194304 bytes"))?;
        if response.0.len() > output_left {
            return Err(reject("session response limit exceeded"));
        }
        output
            .write_all(response.0.as_bytes())
            .and_then(|_| output.flush())
            .map_err(|_| reject("could not write response"))?;
        source_left -= next.len();
        output_left -= response.0.len();
        source = Some(next);
        failed |= rejected;
        frames += 1;
    }
    if failed {
        Err(1)
    } else {
        Ok(())
    }
}

pub(super) fn selected(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some(
            "--batch-json"
                | "--session-json"
                | "--verdict-json"
                | "--triage-json"
                | "--brief-json"
                | "--edits-json"
                | "--fs-readonly-json"
        )
    )
}

fn reject(message: &str) -> u8 {
    eprintln!("check {message}");
    2
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum EditorRequest {
    Symbols(String),
    #[serde(rename = "lintReview")]
    LintReview(String),
    Modules(Vec<String>),
    #[serde(rename = "moduleReview")]
    Review(Vec<String>),
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let editor =
        matches!(args, [flag, mode] if flag == "--session-json" && mode == "--editor-json");
    let triage = args.last().is_some_and(|s| s == "--triage-json");
    let (session, verdict) = match args {
        [_] if triage => (false, false),
        [flag, _] if flag == "--session-json" && triage => (true, false),
        _ if editor => (true, true),
        [flag] if flag == "--brief-json" => return brief(),
        [flag] if flag == "--fs-readonly-json" => return fs_readonly(),
        [flag, options @ ..] if flag == "--edits-json" => {
            let (multi, format) = match options {
                [first, rest @ ..] if first == "--multi" => (true, rest),
                _ => (false, options),
            };
            let reply = match format {
                [] => EditReply::Brief,
                [flag] if flag == "--full" => EditReply::Full,
                [flag] if flag == "--summary" => EditReply::Summary,
                _ => return Err(reject("invalid edit options")),
            };
            return edits(multi, reply);
        }
        [flag] if flag == "--batch-json" => (false, false),
        [flag] if flag == "--verdict-json" => (false, true),
        [flag] if flag == "--session-json" => (true, false),
        [flag, mode] if flag == "--session-json" && mode == "--verdict-json" => (true, true),
        _ => return Err(reject("invalid check batch or session options")),
    };
    let invalid = || {
        if editor {
            return reject("invalid editor session frame");
        }
        eprintln!(
            "check {} expects only a bounded array of 1..32 source strings on stdin",
            args[0]
        );
        2
    };
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut failed = false;
    let mut frames = 0;
    let mut items_left = SESSION_ITEMS;
    let mut bytes_left = SESSION_INPUT;
    let mut output_left = SESSION_OUTPUT;
    loop {
        let mut request = Vec::new();
        if session {
            // Read only to the next LF. Never wait for the next request before
            // releasing a complete reply for this one.
            let n = input
                .by_ref()
                .take((REQUEST + 2).min(bytes_left + 1) as u64)
                .read_until(b'\n', &mut request)
                .map_err(|_| invalid())?;
            if n == 0 && frames != 0 {
                break;
            }
            if frames == SESSION_FRAMES || n > bytes_left {
                return Err(reject("session input or frame limit exceeded"));
            }
            bytes_left -= n;
            if request.pop() != Some(b'\n') || request.contains(&b'\r') {
                return Err(reject("session requires LF-terminated JSON lines"));
            }
        } else {
            input
                .by_ref()
                .take(REQUEST as u64 + 1)
                .read_to_end(&mut request)
                .map_err(|_| invalid())?;
        }
        if request.len() > REQUEST {
            return Err(invalid());
        }
        let mut lint = false;
        let mut modules = false;
        let mut review = false;
        let (inventory, sources): (Option<Inventory>, Vec<String>) =
            match (editor, request.trim_ascii_start().first()) {
                (true, Some(b'"')) => (
                    Some(Inventory::Outline),
                    vec![serde_json::from_slice(&request).map_err(|_| invalid())?],
                ),
                (true, Some(b'{')) => {
                    let op: EditorRequest =
                        serde_json::from_slice(&request).map_err(|_| invalid())?;
                    review = matches!(&op, EditorRequest::Review(_));
                    match op {
                        EditorRequest::LintReview(text) => {
                            lint = true;
                            (None, vec![text])
                        }
                        EditorRequest::Symbols(text) => (Some(Inventory::Symbols), vec![text]),
                        EditorRequest::Modules(texts) | EditorRequest::Review(texts) => {
                            if !(2..=16).contains(&texts.len())
                                || texts.iter().map(String::len).sum::<usize>() > SOURCE
                            {
                                return Err(invalid());
                            }
                            modules = true;
                            (None, texts)
                        }
                    }
                }
                _ => (
                    None,
                    serde_json::from_slice(&request).map_err(|_| invalid())?,
                ),
            };
        if !(1..=ITEMS).contains(&sources.len()) || sources.iter().any(|s| s.len() > SOURCE) {
            return Err(invalid());
        }
        if sources.len() > items_left {
            return Err(reject("session source count exceeded"));
        }
        items_left -= sources.len();
        let (response, rejected) = if triage {
            render_triage(&sources, &request)
                .map_err(|_| reject("triage response exceeds limit"))?
        } else if lint {
            render_lint(&sources[0], &request)
                .map_err(|_| reject("editor lint response exceeds limit"))?
        } else if modules {
            let hash = semaprax::digest_hex::LowerHex(Sha256::digest(&request));
            let mut out = Response::default();
            let receipt = if review {
                let (projection, diagnostics) = semaprax::editor_sites::module_review(&sources);
                serde_json::json!({"schema":"semaprax.editor-module-review.v1",
                    "request":format!("sha256:{hash:x}"),"projection":projection,"diagnostics":diagnostics})
            } else {
                serde_json::json!({"schema":"semaprax.editor-modules.v1",
                    "request":format!("sha256:{hash:x}"),"projection":semaprax::editor_sites::modules(&sources)})
            };
            writeln!(out, "{receipt}")
                .map_err(|_| reject("editor modules response exceeds limit"))?;
            (out, false)
        } else if let Some(op) = inventory {
            let value = session_inventory(&sources[0], op);
            let mut out = Response::default();
            writeln!(out, "{value}")
                .map_err(|_| reject("editor inventory response exceeds limit"))?;
            (out, false)
        } else {
            render(&sources, verdict.then_some(request.as_slice())).map_err(|_| {
                eprintln!("check {} response exceeds {RESPONSE} bytes", args[0]);
                2
            })?
        };
        let bytes = response.0.as_bytes();
        if bytes.len() > output_left {
            return Err(reject("session response limit exceeded"));
        }
        output_left -= bytes.len();
        output
            .write_all(bytes)
            .and_then(|_| output.flush())
            .map_err(|_| reject("could not write response"))?;
        failed |= rejected;
        frames += 1;
        if !session {
            break;
        }
    }
    if failed {
        Err(1)
    } else {
        Ok(())
    }
}
