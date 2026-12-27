//! `semaprax lsp`: a language server over standard input and output.
//!
//! Documents are the text the client sends. The only files read are the
//! manifest and listed sources of a project below a folder the client opened.
//! The server writes no file, starts no process and opens no connection.
//! `docs/LANGUAGE-SERVER-V1.md` owns the supported methods and limits.
mod features;
mod hierarchy;
mod names;
mod project;
mod text;
mod wire;

use super::super::lint;
use features::Module;
use hierarchy::{Calls, Types};
use project::{Checked, Project};
use semaprax::diagnostic::{Diagnostic, Severity};
use semaprax::hir;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufReader, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, TryRecvError};
use wire::Frame;

const MAX_DOCUMENT: usize = 1 << 20;
const MAX_DOCUMENTS: usize = 256;
const MAX_URI: usize = 4096;
const MAX_DIAGNOSTICS: usize = 512;
/// The name of a document that is checked alone.
const LABEL: &str = "editor.spx";
/// Frames read ahead of the server, so a burst of edits is checked once.
const READ_AHEAD: usize = 8;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
const NOT_INITIALIZED: i64 = -32002;
/// A valid request that the program does not allow, such as a refused rename.
const REQUEST_FAILED: i64 = -32803;

type Failure = (i64, String);

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    if !args.is_empty() {
        eprintln!("lsp takes no arguments");
        return Err(2);
    }
    let (sender, receiver) = sync_channel(READ_AHEAD);
    // Ends with the process: a blocked read cannot be cancelled.
    std::thread::Builder::new()
        .name("semaprax-lsp-input".to_owned())
        .spawn(move || {
            let mut input = BufReader::new(io::stdin());
            while let Ok(Some(frame)) = wire::read(&mut input) {
                if sender.send(frame).is_err() {
                    return;
                }
            }
        })
        .map_err(|error| {
            eprintln!("cannot start the lsp input reader: {error}");
            1u8
        })?;
    let mut server = Server::new(io::stdout().lock());
    loop {
        let frame = match receiver.try_recv() {
            Ok(frame) => frame,
            Err(TryRecvError::Disconnected) => return server.exit_status(),
            Err(TryRecvError::Empty) => {
                server.publish().map_err(|_| 1u8)?;
                match receiver.recv() {
                    Ok(frame) => frame,
                    Err(_) => return server.exit_status(),
                }
            }
        };
        if server.receive(frame).map_err(|_| 1u8)? {
            return server.exit_status();
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Started,
    Running,
    ShutDown,
}

struct OpenDocument {
    version: Value,
    /// The text, or why the server does not have it.
    text: Result<String, &'static str>,
}

struct Server<W> {
    output: W,
    phase: Phase,
    folders: Vec<PathBuf>,
    /// The client takes edits bound to document versions.
    versioned_edits: bool,
    /// The client asked for the steps that set an expected type.
    type_detail: bool,
    documents: BTreeMap<String, OpenDocument>,
    /// Documents whose diagnostics are out of date.
    stale: BTreeSet<String>,
    /// Documents that currently show diagnostics.
    marked: BTreeSet<String>,
    checked: Checked,
}

impl<W: Write> Server<W> {
    fn new(output: W) -> Self {
        Self {
            output,
            phase: Phase::Started,
            folders: Vec::new(),
            versioned_edits: false,
            type_detail: false,
            documents: BTreeMap::new(),
            stale: BTreeSet::new(),
            marked: BTreeSet::new(),
            checked: Checked::new(),
        }
    }

    fn exit_status(&self) -> Result<(), u8> {
        if self.phase == Phase::ShutDown {
            Ok(())
        } else {
            Err(1)
        }
    }

    /// Handle one frame. `true` ends the session.
    fn receive(&mut self, frame: Frame) -> io::Result<bool> {
        let message = match frame {
            Frame::Message(message) => message,
            Frame::Refused(reason) => {
                // The refused message may have been an edit, so no held text
                // is known to match the client's until it is sent again.
                for (uri, document) in &mut self.documents {
                    document.text =
                        Err("a message was refused; edit or reopen this file to check it again");
                    self.stale.insert(uri.clone());
                }
                self.fail(&Value::Null, (PARSE_ERROR, reason))?;
                return Ok(false);
            }
        };
        let id = message.get("id").filter(|id| !id.is_null());
        if id.is_some_and(|id| !id.is_string() && !id.is_number()) || !message.is_object() {
            let failure = "message is not a JSON-RPC request".to_owned();
            self.fail(&Value::Null, (INVALID_REQUEST, failure))?;
            return Ok(false);
        }
        let Some(method) = message["method"].as_str() else {
            // A response needs no action: the server sends no requests.
            if message.get("result").is_none() && message.get("error").is_none() {
                let failure = "message has no method".to_owned();
                self.fail(id.unwrap_or(&Value::Null), (INVALID_REQUEST, failure))?;
            }
            return Ok(false);
        };
        let params = &message["params"];
        let Some(id) = id else {
            if method == "exit" {
                return Ok(true);
            }
            if self.phase == Phase::Running {
                self.notification(method, params)?;
            }
            return Ok(false);
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| self.request(method, params)));
        match outcome {
            Ok(Ok(result)) => {
                let response = json!({"jsonrpc": "2.0", "id": id, "result": result});
                wire::write(&mut self.output, &response)?;
            }
            Ok(Err(failure)) => self.fail(id, failure)?,
            Err(_) => {
                self.checked = Checked::new();
                self.fail(id, (INTERNAL_ERROR, format!("{method} failed")))?;
            }
        }
        Ok(false)
    }

    fn fail(&mut self, id: &Value, (code, message): Failure) -> io::Result<()> {
        let error = json!({"code": code, "message": message});
        let response = json!({"jsonrpc": "2.0", "id": id, "error": error});
        wire::write(&mut self.output, &response)
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        wire::write(&mut self.output, &message)
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        match (self.phase, method) {
            (Phase::Started, "initialize") => {
                self.phase = Phase::Running;
                self.folders = folders(params);
                let edits = &params["capabilities"]["workspace"]["workspaceEdit"];
                self.versioned_edits = edits["documentChanges"] == true;
                let options = &params["initializationOptions"]["semaprax"];
                self.type_detail = options["typeDetail"] == true;
                return Ok(json!({
                    "capabilities": {
                        "positionEncoding": "utf-16",
                        "textDocumentSync": {"openClose": true, "change": 1, "save": true},
                        "documentFormattingProvider": true,
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "documentSymbolProvider": true,
                        "referencesProvider": true,
                        "renameProvider": {"prepareProvider": true},
                        "callHierarchyProvider": true,
                        "typeHierarchyProvider": true,
                        "codeActionProvider": {"codeActionKinds": ["quickfix"]},
                    },
                    "serverInfo": {"name": "semaprax", "version": env!("CARGO_PKG_VERSION")},
                }));
            }
            (Phase::Started, _) => {
                return Err((NOT_INITIALIZED, "server is not initialized".to_owned()))
            }
            (Phase::ShutDown, _) => {
                return Err((INVALID_REQUEST, "server is shut down".to_owned()))
            }
            (Phase::Running, "initialize") => {
                return Err((INVALID_REQUEST, "server is already initialized".to_owned()))
            }
            (Phase::Running, "shutdown") => {
                self.phase = Phase::ShutDown;
                self.stale.clear();
                return Ok(Value::Null);
            }
            (
                Phase::Running,
                "textDocument/formatting"
                | "textDocument/documentSymbol"
                | "textDocument/hover"
                | "textDocument/definition"
                | "textDocument/references"
                | "textDocument/prepareRename"
                | "textDocument/rename"
                | "textDocument/prepareCallHierarchy"
                | "textDocument/prepareTypeHierarchy"
                | "textDocument/codeAction",
            ) => {}
            (
                Phase::Running,
                "callHierarchy/incomingCalls"
                | "callHierarchy/outgoingCalls"
                | "typeHierarchy/supertypes"
                | "typeHierarchy/subtypes",
            ) => {
                let item = &params["item"];
                let (Some(uri), Some(id)) = (item["uri"].as_str(), item["data"]["id"].as_str())
                else {
                    let failure = "item is not one that this server prepared".to_owned();
                    return Err((INVALID_PARAMS, failure));
                };
                let answer = match method {
                    "typeHierarchy/supertypes" => self.types(uri, id, Types::Super),
                    "typeHierarchy/subtypes" => self.types(uri, id, Types::Sub),
                    _ => self.calls(uri).and_then(|calls| {
                        calls.neighbors(id, method == "callHierarchy/incomingCalls")
                    }),
                };
                return Ok(answer.unwrap_or(Value::Null));
            }
            (Phase::Running, _) => {
                return Err((METHOD_NOT_FOUND, format!("unsupported method {method}")))
            }
        }
        let uri = params["textDocument"]["uri"]
            .as_str()
            .ok_or((INVALID_PARAMS, "textDocument.uri is missing".to_owned()))?;
        let document = self
            .documents
            .get(uri)
            .ok_or((INVALID_PARAMS, "document is not open".to_owned()))?;
        let Ok(source) = &document.text else {
            return Ok(Value::Null);
        };
        if method == "textDocument/codeAction" {
            let (uri, source) = (uri.to_owned(), source.clone());
            return self.quick_fixes(&uri, &source, params);
        }
        let answer = match method {
            // A project source without its header has no name to print.
            "textDocument/formatting"
                if semaprax::missing_module_header(source, uri).is_some()
                    && self.project(uri).is_some() =>
            {
                None
            }
            "textDocument/formatting" => features::format(uri, source),
            "textDocument/documentSymbol" => {
                Module::parse(uri, source, &[]).map(|module| module.symbols())
            }
            _ => {
                let offset = text::offset(source, &params["position"])
                    .ok_or((INVALID_PARAMS, "position is missing".to_owned()))?;
                if method == "textDocument/references" {
                    let declaration = params["context"]["includeDeclaration"] != false;
                    let rows = self.references(uri, offset, declaration);
                    return Ok(rows.unwrap_or(Value::Null));
                }
                if matches!(method, "textDocument/prepareRename" | "textDocument/rename") {
                    let name = match (method, params["newName"].as_str()) {
                        ("textDocument/prepareRename", _) => None,
                        (_, None) => return Err((INVALID_PARAMS, "newName is missing".to_owned())),
                        (_, name) => name,
                    };
                    let answer = self.rename(uri, offset, name);
                    return answer.map_err(|reason| (REQUEST_FAILED, reason));
                }
                if method == "textDocument/prepareCallHierarchy" {
                    let calls = self.calls(uri);
                    let item = calls.and_then(|calls| calls.prepare(uri, offset));
                    return Ok(item.unwrap_or(Value::Null));
                }
                if method == "textDocument/prepareTypeHierarchy" {
                    let module = Module::parse(uri, source, &[]);
                    let root = module.and_then(|module| module.hierarchy_root(offset));
                    let item = root.and_then(|id| self.types(uri, &id, Types::Prepare));
                    return Ok(item.unwrap_or(Value::Null));
                }
                let Ok(project) = self.project(uri).transpose() else {
                    return Ok(Value::Null);
                };
                let sources = project.as_ref().map_or(&[][..], |p| p.sources.as_slice());
                let module = Module::parse(uri, source, sources);
                if method == "textDocument/hover" {
                    module.and_then(|module| module.hover(offset))
                } else {
                    let found = module.and_then(|module| module.definition(offset));
                    found.or_else(|| {
                        let (project, path) = (project.as_ref()?, text::path(uri)?);
                        names::definition(project, &mut self.checked, &path, offset)
                    })
                }
            }
        };
        Ok(answer.unwrap_or(Value::Null))
    }

    /// The edits of the lint findings in a range. Each one was applied to a copy
    /// and checked: it removes its finding and changes no other diagnostic.
    fn quick_fixes(&mut self, uri: &str, source: &str, params: &Value) -> Result<Value, Failure> {
        let wanted = params["context"]["only"].as_array().is_none_or(|kinds| {
            let mut kinds = kinds.iter().filter_map(Value::as_str);
            kinds.any(|kind| kind.is_empty() || kind == "quickfix")
        });
        if !wanted {
            return Ok(json!([]));
        }
        let place = |name: &str| {
            text::offset(source, &params["range"][name])
                .ok_or((INVALID_PARAMS, "range is missing".to_owned()))
        };
        let range = place("start")?..place("end")?;
        let fixes = match (self.project(uri), text::path(uri)) {
            (Some(Ok(project)), Some(path)) => project.fixes(&mut self.checked, &path, range),
            (Some(Err(_)), _) => Vec::new(),
            _ => lint::file_fixes(LABEL, source, range),
        };
        let actions = fixes.iter().map(|fix| {
            let (code, start, end) = fix.finding();
            let given = params["context"]["diagnostics"].as_array();
            let solved = given.into_iter().flatten().filter(|row| {
                row["code"] == code && row["range"] == text::range(source, start, end)
            });
            let edits = fix.edits().map(|(start, end, new)| {
                json!({"range": text::range(source, start, end), "newText": new})
            });
            json!({
                "title": fix.title(), "kind": "quickfix",
                "diagnostics": solved.collect::<Vec<_>>(),
                "edit": {"changes": {uri: edits.collect::<Vec<_>>()}},
            })
        });
        Ok(actions.collect())
    }

    fn notification(&mut self, method: &str, params: &Value) -> io::Result<()> {
        let document = &params["textDocument"];
        let uri = document["uri"].as_str().unwrap_or_default();
        match method {
            "textDocument/didOpen" => {
                let known = self.documents.contains_key(uri);
                if uri.is_empty()
                    || uri.len() > MAX_URI
                    || (!known && self.documents.len() == MAX_DOCUMENTS)
                {
                    let message = format!(
                        "semaprax: document not opened; at most {MAX_DOCUMENTS} documents \
                         with names up to {MAX_URI} bytes can be open"
                    );
                    return self
                        .notify("window/showMessage", json!({"type": 2, "message": message}));
                }
                self.store(uri, document, document["text"].as_str());
            }
            "textDocument/didChange" if self.documents.contains_key(uri) => {
                // Only complete replacements were announced; the last one wins.
                let change = params["contentChanges"].as_array().and_then(|c| c.last());
                let text = change
                    .filter(|change| change.get("range").is_none())
                    .and_then(|change| change["text"].as_str());
                self.store(uri, document, text);
            }
            "textDocument/didClose" if self.documents.remove(uri).is_some() => {
                self.stale.insert(uri.to_owned());
            }
            // Other files may have changed, so check every open document.
            "textDocument/didSave" | "workspace/didChangeWatchedFiles" => {
                self.stale.extend(self.documents.keys().cloned());
            }
            _ => {}
        }
        Ok(())
    }

    fn store(&mut self, uri: &str, document: &Value, text: Option<&str>) {
        let text = match text {
            Some(text) if text.len() <= MAX_DOCUMENT => Ok(text.to_owned()),
            Some(_) => Err("this file exceeds 1 MiB and is not checked"),
            None => Err("the last edit was not a complete text; reopen this file"),
        };
        let version = document["version"].clone();
        self.documents
            .insert(uri.to_owned(), OpenDocument { version, text });
        self.stale.insert(uri.to_owned());
    }

    /// The text of a document that belongs to no project.
    fn text(&self, uri: &str) -> Option<String> {
        self.documents.get(uri)?.text.clone().ok()
    }

    fn calls(&mut self, uri: &str) -> Option<Calls> {
        match self.project(uri) {
            Some(project) => Calls::of_project(&project.ok()?, &mut self.checked),
            None => Calls::of_document(uri, &self.text(uri)?),
        }
    }

    fn references(&mut self, uri: &str, offset: usize, declaration: bool) -> Option<Value> {
        let Some(project) = self.project(uri) else {
            return names::file_references(uri, &self.text(uri)?, offset, declaration);
        };
        let path = text::path(uri)?;
        let checked = &mut self.checked;
        names::references(&project.ok()?, checked, &path, offset, declaration)
    }

    /// The edits that give a declaration a new name, or without one the name
    /// that a rename would replace.
    fn rename(&mut self, uri: &str, offset: usize, name: Option<&str>) -> Result<Value, String> {
        let project = self.project(uri);
        let documents = &self.documents;
        let version = |uri: &str| {
            let open = documents.get(uri);
            open.map_or(Value::Null, |document| document.version.clone())
        };
        let version = self.versioned_edits.then_some(version);
        let (Some(project), Some(path)) = (project, text::path(uri)) else {
            let source = self.text(uri).ok_or("this file has no text to rename in")?;
            return match name {
                Some(name) => names::rename_file(uri, &source, offset, name, version),
                None => names::prepare_file(uri, &source, offset),
            };
        };
        let project = project.map_err(|_| "the project cannot be read".to_owned())?;
        let Some(name) = name else {
            return names::prepare(&project, &mut self.checked, &path, offset);
        };
        names::rename(&project, &mut self.checked, &path, offset, name, version)
    }

    fn types(&mut self, uri: &str, id: &str, want: Types) -> Option<Value> {
        let Some(project) = self.project(uri) else {
            return hierarchy::types(&[(uri, &self.text(uri)?)], false, id, want);
        };
        let project = project.ok()?;
        project.build(&mut self.checked).ok()?;
        let sources = project.sources.iter();
        let texts: Vec<_> = sources.map(|s| (s.uri.as_str(), s.text.as_str())).collect();
        hierarchy::types(&texts, true, id, want)
    }

    /// The project that lists the document, or why it could not be read.
    fn project(&self, uri: &str) -> Option<Result<Project, Vec<Diagnostic>>> {
        let path = text::path(uri)?;
        let root = project::locate(&path, &self.folders)?;
        // Decode each open URI once. Only a listed member can block this
        // project, and two spellings never compete by map order or version.
        let mut overlays = BTreeMap::new();
        for (key, document) in &self.documents {
            if let Some(local) = text::path(key) {
                let entry = document.text.as_deref().map(|text| (key.as_str(), text));
                overlays
                    .entry(local)
                    .and_modify(|slot| *slot = Err("multiple open URIs for this source"))
                    .or_insert(entry.map_err(|_| "open source text is unavailable"));
            }
        }
        let open = |path: &Path| overlays.get(path).copied();
        Project::load(&root, &path, open).transpose()
    }

    /// Check every stale document and send its diagnostics.
    fn publish(&mut self) -> io::Result<()> {
        while let Some(uri) = self.stale.pop_first() {
            let checked = catch_unwind(AssertUnwindSafe(|| self.check(&uri)));
            let reports = checked.unwrap_or_else(|_| {
                self.checked = Checked::new();
                vec![(
                    uri.clone(),
                    vec![notice("the compiler failed on this file")],
                )]
            });
            // Closing an alias may move the report to another open URI or
            // the saved spelling. Clear any notice left under the old key.
            if !self.documents.contains_key(&uri)
                && self.marked.contains(&uri)
                && !reports.iter().any(|(key, _)| key == &uri)
            {
                self.marked.remove(&uri);
                let params = json!({"uri": uri, "diagnostics": []});
                self.notify("textDocument/publishDiagnostics", params)?;
            }
            for (uri, rows) in reports {
                self.stale.remove(&uri);
                let shown = self.marked.remove(&uri);
                let document = self.documents.get(&uri);
                if rows.is_empty() && !shown && document.is_none() {
                    continue;
                }
                if !rows.is_empty() {
                    self.marked.insert(uri.clone());
                }
                let mut params = json!({"uri": uri, "diagnostics": rows});
                if let Some(document) = document.filter(|d| d.version.is_i64()) {
                    params["version"] = document.version.clone();
                }
                self.notify("textDocument/publishDiagnostics", params)?;
            }
        }
        // Every diagnostic is a JSON row now, so none may keep a location.
        debug_assert_eq!(semaprax::diagnostic::related::inspect(|kept| kept), 0);
        Ok(())
    }

    /// The diagnostics of one document, or of every source of its project.
    fn check(&mut self, uri: &str) -> Vec<(String, Vec<Value>)> {
        let held = self.documents.get(uri).map(|document| &document.text);
        if let Some(Err(reason)) = held {
            return vec![(uri.to_owned(), vec![notice(reason)])];
        }
        let held = held.and_then(|text| text.as_ref().ok()).cloned();
        let rows = match (self.project(uri), held) {
            (Some(Ok(project)), _) => return self.check_project(uri, &project),
            (_, None) => Vec::new(),
            (Some(Err(errors)), Some(text)) => rows(&errors, &text, |_| None),
            (None, Some(text)) => {
                let label = features::label(uri);
                let shown = label.display().to_string();
                let locate =
                    |path: Option<&str>| (path == Some(&shown)).then_some((uri, text.as_str()));
                match semaprax::check_with_diagnostics(&text, &label) {
                    Ok((program, mut warnings)) => {
                        if let Some(resolved) = hir::analyze(&program).resolved {
                            warnings.extend(lint::file_refutations(
                                &program.path,
                                &text,
                                &resolved,
                            ));
                            warnings
                                .extend(lint::file(&program, &resolved, &text, MAX_DIAGNOSTICS).0);
                        }
                        rows(&warnings, &text, locate)
                    }
                    Err(mut errors) => {
                        if self.type_detail {
                            if let Ok(program) = semaprax::parse(&text, &label) {
                                semaprax::typed_holes::explain_types(&program, &mut errors);
                            }
                        }
                        rows(&errors, &text, locate)
                    }
                }
            }
        };
        vec![(uri.to_owned(), rows)]
    }

    fn check_project(&mut self, uri: &str, project: &Project) -> Vec<(String, Vec<Value>)> {
        let mut errors = project.check(&mut self.checked, MAX_DIAGNOSTICS);
        if self.type_detail {
            project.explain(&mut errors);
        }
        let mut reports = Vec::new();
        let mut placed = 0;
        for source in &project.sources {
            let own = errors
                .iter()
                .filter(|error| error.path.as_deref() == Some(source.relative.as_str()))
                .cloned()
                .collect::<Vec<_>>();
            placed += own.len();
            let locate = |path: Option<&str>| {
                let mut sources = project.sources.iter();
                let source = sources.find(|source| path == Some(source.relative.as_str()))?;
                Some((source.uri.as_str(), source.text.as_str()))
            };
            reports.push((source.uri.clone(), rows(&own, &source.text, locate)));
        }
        if placed < errors.len() {
            // Errors of the manifest or a package have no open source.
            let known = |error: &&Diagnostic| {
                let path = error.path.as_deref();
                !project
                    .sources
                    .iter()
                    .any(|source| path == Some(source.relative.as_str()))
            };
            let other = errors.iter().filter(known).map(|error| {
                let at = error.path.as_deref().unwrap_or("project");
                let mut row = row(error, "", |_| None);
                let text = row["message"].as_str().unwrap_or_default();
                row["message"] = json!(format!("{at}: {text}"));
                row
            });
            let other: Vec<_> = other.take(MAX_DIAGNOSTICS).collect();
            if let Some((_, rows)) = reports.iter_mut().find(|(name, _)| name == uri) {
                rows.extend(other);
            }
        }
        reports
    }
}

/// The folders the client opened. Without one, no project file is read.
fn folders(params: &Value) -> Vec<PathBuf> {
    let listed = params["workspaceFolders"].as_array();
    let listed = listed.into_iter().flatten().map(|folder| &folder["uri"]);
    listed
        .chain([&params["rootUri"]])
        .filter_map(|uri| text::path(uri.as_str()?))
        .take(MAX_DOCUMENTS)
        .collect()
}

/// `locate` gives the URI and text of the document a related location is in.
fn rows<'a>(
    diagnostics: &[Diagnostic],
    text: &str,
    locate: impl Fn(Option<&str>) -> Option<(&'a str, &'a str)>,
) -> Vec<Value> {
    let diagnostics = diagnostics.iter().take(MAX_DIAGNOSTICS);
    diagnostics.map(|item| row(item, text, &locate)).collect()
}

fn row<'a>(
    diagnostic: &Diagnostic,
    text: &str,
    locate: impl Fn(Option<&str>) -> Option<(&'a str, &'a str)>,
) -> Value {
    let (start, end) = diagnostic
        .span
        .map_or((0, 0), |span| (span.start, span.end));
    let mut message = diagnostic.message.to_string();
    if let Some(help) = &diagnostic.help {
        message.push_str("\nhelp: ");
        message.push_str(help);
    }
    let severity = match diagnostic.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
    };
    let mut row = json!({
        "range": text::range(text, start, end), "severity": severity,
        "code": diagnostic.code, "source": "semaprax", "message": message,
    });
    let related: Vec<Value> = diagnostic
        .shown_related()
        .filter_map(|item| {
            let (uri, text) = locate(item.path.as_deref())?;
            let range = text::range(text, item.span.start, item.span.end);
            Some(json!({"location": {"uri": uri, "range": range}, "message": item.label}))
        })
        .collect();
    if !related.is_empty() {
        row["relatedInformation"] = Value::Array(related);
    }
    row
}

fn notice(message: &str) -> Value {
    json!({
        "range": text::range("", 0, 0), "severity": 2,
        "source": "semaprax", "message": message,
    })
}
