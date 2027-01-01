//! Opt-in bounded expression session (`docs/EVAL-SESSION-V1.md`).
//!
//! The session keeps source text only. Every request composes one ordinary
//! standalone module and uses the ordinary parser, checker and interpreter, so
//! no value, type or resolved declaration survives from an earlier request.
//! `project` composes that module from a source of a Project instead.

#[path = "eval_session/control.rs"]
mod control;
#[path = "eval_session/inspection.rs"]
mod inspection;
#[path = "eval_session/interactive.rs"]
mod interactive;
#[path = "eval_session/project.rs"]
mod project;
use inspection::{describe_type, export_value, replace_once};

use semaprax::ast::Program;
use semaprax::diagnostic::Diagnostic;
use semaprax::interpreter::source_entry::{expression, CheckedSource};
use semaprax::interpreter::InterpreterOptions;
use semaprax::lexer::{lex, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::path::Path;

const SCHEMA: &str = "semaprax.eval-session.v1";
const LABEL: &str = "session.spx";
const ENTRY_ID: &str = "session.eval";
const ENTRY_NAME: &str = "session_eval";
const VALUE_NAME: &str = "session_value";

const REQUEST: usize = 1 << 20;
const SOURCE: usize = 256 << 10;
const RESPONSE: usize = 4 << 20;
const FRAMES: usize = 256;
const BINDINGS: usize = 64;
const SESSION_INPUT: usize = 8 << 20;
const SESSION_OUTPUT: usize = 16 << 20;
/// All owned text one evaluation may build.
const TEXT: u64 = 1 << 20;

/// Result types the interpreter renders. Others report their type and no value.
const PRINTABLE: [&str; 9] = [
    "i64", "i32", "u8", "usize", "f32", "f64", "char", "bool", "string",
];

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Reset {
        at: u64,
        source: String,
    },
    Let {
        at: u64,
        name: String,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Eval {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Edit {
        at: u64,
        old: String,
        new: String,
    },
    Undo {
        at: u64,
    },
    Type {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Export {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Module {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
}

impl Request {
    fn at(&self) -> u64 {
        match self {
            Self::Reset { at, .. }
            | Self::Let { at, .. }
            | Self::Eval { at, .. }
            | Self::Edit { at, .. }
            | Self::Undo { at }
            | Self::Type { at, .. }
            | Self::Export { at, .. }
            | Self::Module { at, .. } => *at,
        }
    }
}

#[derive(Clone)]
struct Binding {
    name: String,
    ty: Option<String>,
    expr: String,
}

#[derive(Clone, Default)]
struct Session {
    version: u64,
    base: Option<String>,
    bindings: Vec<Binding>,
    history: std::collections::VecDeque<(String, Vec<Binding>)>,
}

/// The requests of one kind of session, and the state they change.
trait Protocol: Clone {
    type Request: serde::de::DeserializeOwned;

    fn handle(&mut self, request: Self::Request) -> Result<Value, Value>;

    /// Add the state after the request to its reply.
    fn describe(&self, reply: &mut Value);
}

/// One checked module whose entry computes the requested value.
struct Prepared {
    source: String,
    program: Program,
    ty: String,
    printable: bool,
    warnings: Vec<Diagnostic>,
}

pub(super) fn selected(args: &[String]) -> bool {
    matches!(
        args.get(1).map(String::as_str),
        Some("--session-json" | "--session-controlled" | "--session")
    )
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    fn start<S: Protocol>(session: S, args: &[String]) -> Result<(), u8> {
        match args[1].as_str() {
            "--session" => interactive::serve(session, args.len() > 2),
            "--session-controlled" => control::serve(session),
            _ => serve(session),
        }
    }
    if args.len() == 2 {
        start(Session::default(), args)
    } else {
        start(project::select(&args[2..])?, args)
    }
}

fn serve<S: Protocol>(mut session: S) -> Result<(), u8> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut input_left = SESSION_INPUT;
    let mut output_left = SESSION_OUTPUT;
    let mut frames = 0;
    loop {
        // Read only to the next LF. Never wait for the next request before
        // releasing a complete reply for this one.
        let mut frame = Vec::new();
        let read = input
            .by_ref()
            .take((REQUEST + 2).min(input_left + 1) as u64)
            .read_until(b'\n', &mut frame)
            .map_err(|_| protocol("could not read a request"))?;
        if read == 0 && frames != 0 {
            return Ok(());
        }
        if frames == FRAMES || read > input_left {
            return Err(protocol("input or frame limit exceeded"));
        }
        input_left -= read;
        if frame.pop() != Some(b'\n') || frame.contains(&b'\r') || frame.len() > REQUEST {
            return Err(protocol("expects LF-terminated JSON lines of bounded size"));
        }
        let request = serde_json::from_slice::<S::Request>(&frame)
            .map_err(|_| protocol("received an invalid request"))?;
        let reply = reply(&mut session, request, &frame);
        if reply.len() > output_left {
            return Err(protocol("response limit exceeded"));
        }
        output_left -= reply.len();
        output
            .write_all(reply.as_bytes())
            .and_then(|()| output.flush())
            .map_err(|_| protocol("could not write a response"))?;
        frames += 1;
    }
}

fn protocol(message: &str) -> u8 {
    eprintln!("interpret session {message}");
    2
}

fn digest(bytes: &[u8]) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(bytes))
    )
}

fn refused(code: &str, message: impl Into<String>) -> Value {
    json!({"status":"refused", "code":code, "message":message.into()})
}

fn rows(diagnostics: &[Diagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|item| serde_json::from_str(&item.json()).expect("a diagnostic renders as JSON"))
        .collect()
}

fn rejected(diagnostics: &[Diagnostic]) -> Value {
    json!({"status":"rejected", "diagnostics":rows(diagnostics)})
}

fn reply<S: Protocol>(session: &mut S, request: S::Request, frame: &[u8]) -> String {
    let before = session.clone();
    let body = session.handle(request).unwrap_or_else(|refusal| refusal);
    let text = envelope(session, body, frame);
    if text.len() <= RESPONSE {
        return text;
    }
    // An answer that cannot be delivered must not have changed the state.
    *session = before;
    envelope(
        session,
        refused("response_limit", "the reply exceeds 4194304 bytes"),
        frame,
    )
}

fn envelope<S: Protocol>(session: &S, mut body: Value, frame: &[u8]) -> String {
    body["schema"] = json!(SCHEMA);
    body["request"] = json!(digest(frame));
    session.describe(&mut body);
    format!("{body}\n")
}

/// Every request names the version it was written for.
fn current(at: u64, version: u64) -> Result<(), Value> {
    if at == version {
        return Ok(());
    }
    Err(refused(
        "stale_version",
        format!("the request names version {at} and the session is at {version}"),
    ))
}

impl Protocol for Session {
    type Request = Request;

    fn describe(&self, reply: &mut Value) {
        reply["version"] = json!(self.version);
    }

    fn handle(&mut self, request: Request) -> Result<Value, Value> {
        current(request.at(), self.version)?;
        match request {
            Request::Reset { source, .. } => self.reset(source),
            Request::Let { name, ty, expr, .. } => self.define(Binding { name, ty, expr }),
            Request::Eval { ty, expr, .. } => {
                let prepared = self.prepare(&anonymous(ty, expr))?;
                evaluate(&prepared)
            }
            Request::Edit { old, new, .. } => self.edit(&old, &new),
            Request::Undo { .. } => {
                let (base, bindings) = self
                    .history
                    .pop_back()
                    .ok_or_else(|| refused("nothing_to_undo", "nothing to undo"))?;
                self.base = Some(base);
                self.bindings = bindings;
                self.version += 1;
                Ok(json!({"status":"ok"}))
            }
            Request::Type { ty, expr, .. } => describe_type(&self.prepare(&anonymous(ty, expr))?),
            Request::Export { ty, expr, .. } => export_value(&self.prepare(&anonymous(ty, expr))?),
            Request::Module { ty, expr, .. } => {
                let prepared = self.prepare(&anonymous(ty, expr))?;
                Ok(exported(&prepared))
            }
        }
    }
}

fn exported(prepared: &Prepared) -> Value {
    json!({
        "status":"ok", "type":prepared.ty, "entry":ENTRY_ID,
        "module":digest(prepared.source.as_bytes()), "source":prepared.source,
        "diagnostics":rows(&prepared.warnings)
    })
}

/// Whether a session with `bindings` may also keep the name of `binding`.
fn admit_name(bindings: &[Binding], binding: &Binding) -> Result<(), Value> {
    if bindings.len() == BINDINGS {
        return Err(refused(
            "binding_limit",
            format!("a session holds at most {BINDINGS} named values"),
        ));
    }
    let one_name = lex(&binding.name, LABEL).is_ok_and(|tokens| {
        matches!(tokens.as_slice(), [name, end]
            if matches!(&name.kind, TokenKind::Ident(text) if *text == binding.name)
                && end.kind == TokenKind::Eof)
    });
    if !one_name || ["_", ENTRY_NAME, VALUE_NAME].contains(&binding.name.as_str()) {
        return Err(refused("invalid_name", "expected one unreserved name"));
    }
    Ok(())
}

impl Session {
    fn reset(&mut self, source: String) -> Result<Value, Value> {
        // The module must stand alone, and must also admit the session entry.
        let (_, _, warnings) = check(&source)?;
        let candidate = Session {
            version: self.version,
            base: Some(source),
            bindings: Vec::new(),
            history: Default::default(),
        };
        candidate.prepare(&anonymous(None, "0".to_owned()))?;
        *self = candidate;
        self.version += 1;
        Ok(json!({"status":"ok", "diagnostics":rows(&warnings)}))
    }

    fn checkpoint(&mut self) {
        if let Some(base) = &self.base {
            if self.history.len() == 8 {
                self.history.pop_front();
            }
            self.history
                .push_back((base.clone(), self.bindings.clone()));
        }
    }

    fn edit(&mut self, old: &str, new: &str) -> Result<Value, Value> {
        let base = self
            .base
            .as_deref()
            .ok_or_else(|| refused("no_module", "send `reset` with a module first"))?;
        let source = replace_once(base, old, new)?;
        let (_, _, warnings) = check(&source)?;
        let candidate = Self {
            base: Some(source),
            bindings: self.bindings.clone(),
            ..Self::default()
        };
        // Include all replayed definitions even if the last one was moved.
        let prepared = candidate.prepare(&anonymous(None, "0".into()))?;
        let run = evaluate(&prepared)?;
        if run["status"] != "ok" {
            return Ok(run);
        }
        self.checkpoint();
        self.base = candidate.base;
        self.version += 1;
        Ok(json!({"status":"ok", "diagnostics":rows(&warnings)}))
    }

    fn define(&mut self, binding: Binding) -> Result<Value, Value> {
        admit_name(&self.bindings, &binding)?;
        let prepared = self.prepare(&binding)?;
        let answer = evaluate(&prepared)?;
        if answer["status"] == "ok" {
            self.checkpoint();
            self.bindings.push(binding);
            self.version += 1;
        }
        Ok(answer)
    }

    fn prepare(&self, last: &Binding) -> Result<Prepared, Value> {
        let Some(base) = &self.base else {
            return Err(refused("no_module", "send `reset` with a module first"));
        };
        fragments(last)?;
        // The checker names the type of the value. Only then can the entry
        // declare it as its result.
        let source = compose(base, &self.bindings, last, "i64", "0");
        let (program, resolved, warnings) = check(&source)?;
        let ty = expression::binding_type(&resolved, ENTRY_ID, &last.name)
            .ok_or_else(|| refused("type_unavailable", "the value has no checked binding"))?;
        if !PRINTABLE.contains(&ty.as_str()) {
            return Ok(Prepared {
                source,
                program,
                ty,
                printable: false,
                warnings,
            });
        }
        let source = compose(base, &self.bindings, last, &ty, &last.name);
        let (program, _, warnings) = check(&source)?;
        Ok(Prepared {
            source,
            program,
            ty,
            printable: true,
            warnings,
        })
    }
}

fn compose(base: &str, bindings: &[Binding], last: &Binding, result: &str, tail: &str) -> String {
    let mut text = format!("{base}\n\n@id(\"{ENTRY_ID}\")\nfn {ENTRY_NAME}() -> {result}\n{{\n");
    for binding in bindings.iter().chain([last]) {
        text.push_str("    let ");
        text.push_str(&binding.name);
        if let Some(ty) = &binding.ty {
            text.push_str(": ");
            text.push_str(ty);
            // A new line ends a comment inside the fragment.
            text.push('\n');
        }
        text.push_str(" = ");
        text.push_str(&binding.expr);
        text.push_str("\n;\n");
    }
    text.push_str("    ");
    text.push_str(tail);
    text.push_str("\n}\n");
    text
}

fn anonymous(ty: Option<String>, expr: String) -> Binding {
    Binding {
        name: VALUE_NAME.to_owned(),
        ty,
        expr,
    }
}

fn fragments(binding: &Binding) -> Result<(), Value> {
    fragment(&binding.expr, false)?;
    match &binding.ty {
        Some(ty) => fragment(ty, true),
        None => Ok(()),
    }
}

/// A fragment must stay inside its own `let`: delimiters balance, no `;` ends
/// the statement and nothing leaves the session entry early.
fn fragment(text: &str, is_type: bool) -> Result<(), Value> {
    let invalid = |message: &str| refused("invalid_fragment", message);
    let tokens = lex(text, LABEL).map_err(|error| rejected(&[error]))?;
    let mut open = Vec::new();
    let mut empty = true;
    for token in &tokens {
        match &token.kind {
            TokenKind::Eof => break,
            TokenKind::LParen => open.push(TokenKind::RParen),
            TokenKind::LBracket => open.push(TokenKind::RBracket),
            TokenKind::LBrace if !is_type => open.push(TokenKind::RBrace),
            close @ (TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace) => {
                if open.pop().as_ref() != Some(close) {
                    return Err(invalid("the fragment closes a delimiter it did not open"));
                }
            }
            TokenKind::Semicolon if open.is_empty() => {
                return Err(invalid("expected one expression, without a final `;`"));
            }
            TokenKind::LBrace | TokenKind::Eq if is_type => {
                return Err(invalid("expected one type"));
            }
            TokenKind::Ident(word) if word == "return" => {
                return Err(invalid("a session expression cannot `return`"));
            }
            _ => {}
        }
        empty = false;
    }
    if empty || !open.is_empty() {
        return Err(invalid("expected one complete expression or type"));
    }
    Ok(())
}

type Checked = (Program, semaprax::hir::ResolvedProgram, Vec<Diagnostic>);

fn source_budget(source: &str) -> Result<(), Value> {
    if source.len() > SOURCE {
        return Err(refused(
            "source_limit",
            format!("the module exceeds {SOURCE} bytes"),
        ));
    }
    Ok(())
}

/// Parse a module of bounded size that permits no effect.
fn effect_free(source: &str, label: &str) -> Result<Program, Value> {
    source_budget(source)?;
    let program = semaprax::parse(source, label).map_err(|error| rejected(&[error]))?;
    // The parser may derive a permit for a short form such as `println`.
    if !program.permits.is_empty() {
        return Err(refused(
            "effects_not_authorized",
            format!(
                "a session grants no effect; this module permits {}",
                program.permits.join(", ")
            ),
        ));
    }
    Ok(program)
}

fn check(source: &str) -> Result<Checked, Value> {
    let program = effect_free(source, LABEL)?;
    let analysis = semaprax::verify::analyze(&program);
    match analysis.resolved {
        Some(resolved)
            if !analysis
                .diagnostics
                .iter()
                .any(|item| item.severity.is_error()) =>
        {
            Ok((program, resolved, analysis.diagnostics))
        }
        _ => Err(rejected(&analysis.diagnostics)),
    }
}

fn evaluate(prepared: &Prepared) -> Result<Value, Value> {
    let checked = CheckedSource {
        program: &prepared.program,
        text: &prepared.source,
    };
    let options = InterpreterOptions::default();
    let run = expression::evaluate(Path::new(LABEL), checked, ENTRY_ID, &options, TEXT)
        .map_err(|errors| rejected(&errors))?;
    let envelope: Value =
        serde_json::from_str(&run.envelope).expect("an interpreter envelope is JSON");
    let payload = &envelope["payload"];
    let outcome = &payload["outcome"];
    let mut answer = json!({
        "type":prepared.ty, "module":digest(prepared.source.as_bytes()),
        "steps":payload["fuel"]["steps_used"], "diagnostics":rows(&prepared.warnings)
    });
    if run.returned {
        answer["status"] = json!("ok");
        answer["value"] = if prepared.printable {
            outcome["value"].clone()
        } else {
            Value::Null
        };
    } else {
        answer["status"] = json!("failed");
        answer["outcome"] = outcome.clone();
    }
    Ok(answer)
}
