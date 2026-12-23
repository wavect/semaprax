//! Flows of environment text to an output (`SPX-LINT010`) and of input text to
//! a destination (`SPX-LINT013`), inside functions and through calls.
//!
//! The walk follows evaluation order over resolved bindings. A binding carries
//! the sources its current value came from; an assignment replaces them,
//! branches join them and loops repeat until nothing changes. A parameter is a
//! source too, so one walk yields a [`Summary`] of its function: what the result
//! contains, which parameters are written and which a predicate checks. A call
//! applies the summary of its callee. Arithmetic, records, collections and
//! closures end a flow. A check marks a source as checked: it no longer counts
//! for a destination, and still counts for an output.
use super::{location, Diagnostic, Location, Span};
use semaprax::ast::{
    AuditedCall, BinaryOp, ExprKind, LetSyntax, LexicalExitKind, Program, Statement,
};
use semaprax::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedHostCommandOperation as Op,
    ResolvedMatchPattern, ResolvedProgram, ResolvedStatement, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "checks.rs"]
mod checks;
#[path = "flow/summary.rs"]
mod summary;
pub(super) use summary::collect;
use summary::{Callees, Summary};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Read {
    start: usize,
    line: usize,
    column: usize,
    name: &'static str,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Origin {
    Read(Read),
    Param(usize),
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Source {
    origin: Origin,
    checked: bool,
}

type Sources = BTreeSet<Source>;

fn unchecked(origin: Origin) -> Source {
    Source {
        origin,
        checked: false,
    }
}

fn checked(sources: Sources) -> Sources {
    let mark = |source: Source| Source {
        checked: true,
        ..source
    };
    sources.into_iter().map(mark).collect()
}
/// Bindings whose current value came from a source. `None` is a point that no
/// execution reaches.
type State = Option<BTreeMap<ValueId, Sources>>;

/// What an operand does with the text that reaches it.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Class {
    /// Written out: only environment text counts.
    Output,
    /// Names what is opened, contacted or run: unchecked input text counts.
    Destination,
}

/// The place an operation's data goes to, and where that operation is.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Write {
    line: usize,
    column: usize,
    target: &'static str,
}

/// Every written operation once, with its first position.
type Writes = BTreeMap<(Class, &'static str), Write>;

#[derive(Clone)]
pub(super) struct Flow {
    pub(super) span: Span,
    class: Class,
    /// The called function that writes, unless the call itself is the output.
    through: Option<String>,
    writes: Writes,
    reads: BTreeSet<Read>,
}

impl Flow {
    pub(super) fn warning(&self) -> Diagnostic {
        let mut message = String::new();
        // A value matters more than a name, so it is named first.
        let first = self.reads.iter().min_by_key(|read| (kind(read), **read));
        if let Some(read) = first {
            let targets: BTreeSet<_> = self.writes.values().map(|write| write.target).collect();
            let targets: Vec<_> = targets.into_iter().collect();
            let text = match self.class {
                Class::Output => format!("environment {}", kind(read).1),
                Class::Destination => "text".to_owned(),
            };
            message = format!(
                "{text} from `{}` at {}:{} reaches {} through ",
                read.name,
                read.line,
                read.column,
                targets.join(" and ")
            );
        }
        match &self.through {
            None => {
                let names: Vec<_> = self
                    .writes
                    .keys()
                    .map(|(_, name)| format!("`{name}`"))
                    .collect();
                message.push_str(&names.join(" and "));
            }
            Some(function) => {
                let writes: Vec<_> = self
                    .writes
                    .iter()
                    .map(|((_, name), write)| {
                        format!("`{name}` at {}:{}", write.line, write.column)
                    })
                    .collect();
                message.push_str(&format!(
                    "`{function}`, which leads to {}",
                    writes.join(" and ")
                ));
            }
        }
        if self.reads.len() > 1 {
            message.push_str(&format!(" (and {} more)", self.reads.len() - 1));
        }
        if self.class == Class::Destination {
            let help = "whoever supplies the text chooses what is opened, contacted or run: check the text first (compare it with the allowed values, find it in a set, or parse it as a number); for an intended use, put `@audit(\"reason\")` before a statement that is only this call";
            return Diagnostic::warning("SPX-LINT013", message, self.span).with_help(help);
        }
        let help = if first.is_some_and(|read| kind(read).0 == 0) {
            "environment values often hold secrets: write a fixed text or a property such as the length; for an intended output, put `@audit(\"reason\")` before a statement that is only this call"
        } else {
            "only the name is written, not its value, but names show which secrets exist: write a fixed text; for an intended output, put `@audit(\"reason\")` before a statement that is only this call"
        };
        Diagnostic::warning("SPX-LINT010", message, self.span).with_help(help)
    }

    /// Names only, so that a comparison of two reviews survives moved lines.
    pub(super) fn subject(&self) -> String {
        let names: BTreeSet<_> = self.reads.iter().map(|read| read.name).collect();
        let names: Vec<_> = names.into_iter().collect();
        let writes: Vec<_> = self.writes.keys().map(|(_, name)| *name).collect();
        format!("{} to {}", names.join("+"), writes.join("+"))
    }

    fn merge(&mut self, other: Self) {
        self.reads.extend(other.reads);
        for (name, write) in other.writes {
            add_write(&mut self.writes, name, write);
        }
    }
}

fn kind(read: &Read) -> (u8, &'static str) {
    match read.name {
        "env_name_utf8" => (1, "name"),
        _ => (0, "value"),
    }
}

fn add_write(writes: &mut Writes, name: (Class, &'static str), write: Write) {
    let first = writes.entry(name).or_insert(write);
    *first = write.min(*first);
}

/// One `@audit("reason")` and the only call it covers.
pub(super) struct Accepted {
    pub(super) span: Span,
    pub(super) reason: String,
}

/// The audited calls of the authored functions, by the call's location.
pub(super) fn accepted(program: &Program) -> BTreeMap<Location, Accepted> {
    let mut accepted = BTreeMap::new();
    for function in &program.functions {
        function.body.visit_all_nodes(&mut |node| {
            let ExprKind::Block { statements, .. } = &node.kind else {
                return;
            };
            for statement in statements {
                if let Statement::Let {
                    syntax: LetSyntax::Audited(audited),
                    value,
                    ..
                } = statement
                {
                    if let Some(call) = AuditedCall::call(value) {
                        let entry = Accepted {
                            span: call.span,
                            reason: audited.reason().to_owned(),
                        };
                        accepted.insert(location(call.span), entry);
                    }
                }
            }
        });
    }
    accepted
}

fn read_name(operation: Op) -> Option<&'static str> {
    Some(match operation {
        Op::EnvNameUtf8 => "env_name_utf8",
        Op::EnvValueUtf8 => "env_value_utf8",
        Op::ArgUtf8 => "arg_utf8",
        Op::StdinRead => "stdin_read",
        Op::FileRead => "file_read",
        Op::FileList => "file_list",
        Op::NetRecv => "net_recv",
        Op::HttpsGet => "https_get",
        Op::HttpsPost => "https_post",
        Op::ProcessRun => "process_run",
        // Counts, sizes and handles are not text.
        _ => return None,
    })
}

/// The streaming reader hands out its input through a pure view.
const STREAM_CHUNK: &str = "core.stdin-stream.chunk";

/// The operands of an operation that take text somewhere. A request body and
/// the bytes sent to a peer are output, not a destination.
fn command_sinks(operation: Op) -> &'static [(usize, Class, &'static str, &'static str)] {
    use Class::{Destination as D, Output as O};
    const PATH: &str = "a file path";
    const HOST: &str = "a host";
    const URL: &str = "a URL";
    match operation {
        Op::StdoutAppend => &[(0, O, "stdout_append", "standard output")],
        Op::StderrWrite => &[(0, O, "stderr_write", "standard error")],
        Op::StderrAppend => &[(0, O, "stderr_append", "standard error")],
        Op::FileRead => &[(0, D, "file_read", PATH)],
        Op::FileStat => &[(0, D, "file_stat", PATH)],
        Op::FileList => &[(0, D, "file_list", PATH)],
        Op::FileCreateDir => &[(0, D, "file_create_dir", PATH)],
        Op::FileRemove => &[(0, D, "file_remove", PATH)],
        Op::FileWriteNew => &[
            (0, D, "file_write_new", PATH),
            (2, O, "file_write_new", "a file"),
        ],
        Op::FileWriteAtomic => &[
            (0, D, "file_write_atomic", PATH),
            (2, O, "file_write_atomic", "a file"),
        ],
        Op::FileWriteAtomicChecked => &[
            (0, D, "file_write_atomic_checked", PATH),
            (2, O, "file_write_atomic_checked", "a file"),
        ],
        Op::NetConnect => &[(0, D, "net_connect", HOST)],
        Op::NetTlsConnect => &[(0, D, "net_tls_connect", HOST)],
        Op::NetListen => &[(0, D, "net_listen", HOST)],
        Op::NetSend => &[(1, O, "net_send", "the network")],
        Op::HttpsGet => &[(0, D, "https_get", URL)],
        Op::HttpsPost => &[
            (0, D, "https_post", URL),
            (1, O, "https_post", "the network"),
        ],
        Op::ProcessRun => &[
            (1, D, "process_run", "a command argument"),
            (3, D, "process_run", "the input of a command"),
        ],
        _ => &[],
    }
}

/// Whether the result of a compiler-owned operation contains argument `index`.
/// Lengths, comparisons, searches and arithmetic do not.
fn carries(callee: &str, index: usize) -> bool {
    match callee {
        "core.string.concat" => true,
        "core.bytes.set"
        | "core.bytes.set5"
        | "core.bytes.set1_or5_from_slice"
        | "core.bytes.set1_or6_or48_from_slice" => index != 1,
        "core.string.take"
        | "core.string.from_str"
        | "core.string.from_utf8"
        | "core.string.from_char"
        | "core.string.from_i64"
        | "core.string.from_usize"
        | "core.string.slice"
        | "core.string.trim"
        | "core.string.byte_at"
        | "core.string.to_i64"
        | "core.string.as-str"
        | "core.str.as-bytes"
        | "core.str.byte-at"
        | "core.str.char-at"
        | "core.bytes.as-slice"
        | "core.bytes.copy"
        | "core.bytes.get"
        | "core.bytes.read-le" => index == 0,
        _ => index == 0 && callee.starts_with("core.num.") && callee.contains("_from_"),
    }
}

fn join(state: &mut State, other: State) {
    let Some(other) = other else { return };
    match state {
        None => *state = Some(other),
        Some(state) => {
            for (binding, sources) in other {
                state.entry(binding).or_default().extend(sources);
            }
        }
    }
}

fn read(span: Span, name: &'static str) -> Source {
    unchecked(Origin::Read(Read {
        start: span.start,
        line: span.line,
        column: span.column,
        name,
    }))
}

fn at(span: Span, target: &'static str) -> Write {
    Write {
        line: span.line,
        column: span.column,
        target,
    }
}

struct Walk<'a> {
    state: State,
    /// States at the `break` and `continue` statements of the open loops.
    loops: Vec<(State, State)>,
    /// The last state at each loop head. Starting from it again keeps the
    /// total work of nested loops bounded by the number of sources.
    heads: BTreeMap<Location, State>,
    callees: &'a Callees<'a>,
    summary: Summary,
    flows: BTreeMap<(Location, Class), Flow>,
}

impl Walk<'_> {
    fn bind(&mut self, binding: &ValueId, sources: Sources) {
        if let Some(state) = &mut self.state {
            if sources.is_empty() {
                state.remove(binding);
            } else {
                state.insert(binding.clone(), sources);
            }
        }
    }

    fn place(&self, place: &semaprax::hir::Place) -> Sources {
        if !place.projections.is_empty() {
            return Sources::new();
        }
        let state = self.state.as_ref();
        state
            .and_then(|state| state.get(&place.root))
            .cloned()
            .unwrap_or_default()
    }

    fn all(&mut self, arguments: &[ResolvedExpr]) -> Vec<Sources> {
        arguments.iter().map(|value| self.eval(value)).collect()
    }

    /// Data from `sources` leaves the program at `span`, here or in `through`.
    fn write(
        &mut self,
        span: Span,
        through: Option<&str>,
        name: (Class, &'static str),
        write: Write,
        sources: Option<&Sources>,
    ) {
        let class = name.0;
        for source in sources.into_iter().flatten() {
            if class == Class::Destination && source.checked {
                continue;
            }
            match source.origin {
                Origin::Param(index) => {
                    let writes = self.summary.writes.entry(index).or_default();
                    add_write(writes, name, write);
                }
                // Only the environment is secret enough to watch at an output.
                Origin::Read(read) if class == Class::Output && !read.name.starts_with("env_") => {}
                Origin::Read(read) => {
                    let key = (location(span), class);
                    let flow = self.flows.entry(key).or_insert_with(|| Flow {
                        span,
                        class,
                        through: through.map(str::to_owned),
                        writes: Writes::new(),
                        reads: BTreeSet::new(),
                    });
                    flow.reads.insert(read);
                    add_write(&mut flow.writes, name, write);
                }
            }
        }
    }

    /// Record that these bindings hold checked text from here on.
    fn assume(&mut self, known: &Option<BTreeSet<ValueId>>) {
        let Some(state) = &mut self.state else { return };
        for binding in known.iter().flatten() {
            if let Some(sources) = state.get_mut(binding) {
                *sources = checked(std::mem::take(sources));
            }
        }
    }

    fn facts(&self, condition: &ResolvedExpr) -> checks::Facts {
        checks::facts(condition, &|call| self.callees.proves(call))
    }

    /// The sources in the result of a call to a function of this module.
    fn call(&mut self, span: Span, function: usize, arguments: &[Sources]) -> Sources {
        let callees = self.callees;
        let (name, summary) = callees.summary(function);
        for (index, writes) in &summary.writes {
            for (operation, write) in writes {
                self.write(span, Some(name), *operation, *write, arguments.get(*index));
            }
        }
        let mut result = Sources::new();
        for source in &summary.result {
            match source.origin {
                Origin::Read(_) => {
                    result.insert(*source);
                }
                Origin::Param(index) => {
                    let passed = arguments.get(index).cloned().unwrap_or_default();
                    result.extend(if source.checked {
                        checked(passed)
                    } else {
                        passed
                    });
                }
            }
        }
        result
    }

    /// Run one of several alternatives that all start from `before`.
    fn branch(&mut self, before: &State, after: &mut State, body: &ResolvedExpr) -> Sources {
        self.state = before.clone();
        let reads = self.eval(body);
        join(after, self.state.take());
        reads
    }

    fn repeat(&mut self, condition: &ResolvedExpr, body: &ResolvedExpr) {
        let key = location(condition.span);
        let mut head = self.state.take();
        if let Some(previous) = self.heads.remove(&key) {
            join(&mut head, previous);
        }
        loop {
            self.state = head.clone();
            self.eval(condition);
            let facts = self.facts(condition);
            let tested = self.state.clone();
            self.assume(&facts.when_false);
            let mut exit = std::mem::replace(&mut self.state, tested);
            self.assume(&facts.when_true);
            self.loops.push((None, None));
            self.eval(body);
            let (broken, continued) = self.loops.pop().unwrap_or_default();
            join(&mut exit, broken);
            let mut next = head.clone();
            join(&mut next, self.state.take());
            join(&mut next, continued);
            if next == head {
                self.heads.insert(key, head);
                self.state = exit;
                return;
            }
            head = next;
        }
    }

    fn statements(&mut self, statements: &[ResolvedStatement]) {
        for statement in statements {
            match statement {
                ResolvedStatement::Let { binding, value, .. }
                | ResolvedStatement::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } => {
                    let reads = self.eval(value);
                    self.bind(&binding.id, reads);
                }
                ResolvedStatement::While {
                    condition, body, ..
                }
                | ResolvedStatement::LexicalWhile {
                    condition, body, ..
                } => self.repeat(condition, body),
                ResolvedStatement::Assign { value, .. }
                | ResolvedStatement::CopyDiscard { value, .. } => {
                    self.eval(value);
                }
                ResolvedStatement::Unsafe { body, .. } => {
                    self.eval(body);
                }
            }
        }
    }

    /// The sources that the value of `expr` contains.
    fn eval(&mut self, expr: &ResolvedExpr) -> Sources {
        use ResolvedExprKind as E;
        match &expr.kind {
            E::Place(place) | E::BorrowPlace { place, .. } => return self.place(place),
            E::HostCommandCall(call) => {
                let arguments = self.all(&call.args);
                for (index, class, name, target) in command_sinks(call.operation) {
                    let write = at(expr.span, target);
                    let sources = arguments.get(*index);
                    self.write(expr.span, None, (*class, *name), write, sources);
                }
                return read_name(call.operation)
                    .map(|name| read(expr.span, name))
                    .into_iter()
                    .collect();
            }
            E::Call {
                callee,
                instance,
                args,
                ..
            } => {
                let arguments = self.all(args);
                if let Some(function) = self.callees.find(callee, instance.as_ref()) {
                    return self.call(expr.span, function, &arguments);
                }
                if callee.as_str() == "core.host.stdout-write" {
                    let write = at(expr.span, "standard output");
                    let name = (Class::Output, "stdout_write");
                    self.write(expr.span, None, name, write, arguments.first());
                }
                if callee.as_str() == STREAM_CHUNK {
                    return [read(expr.span, "stdin_stream_chunk")].into();
                }
                let result: Sources = arguments
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| carries(callee.as_str(), *index))
                    .flat_map(|(_, reads)| reads)
                    .collect();
                // A parse admits nothing but a number.
                return if callee.as_str() == "core.string.to_i64" {
                    checked(result)
                } else {
                    result
                };
            }
            E::LiteralFormat { args, .. } => return self.all(args).into_iter().flatten().collect(),
            E::ByteRange {
                source, start, end, ..
            } => {
                let reads = self.eval(source);
                self.eval(start);
                self.eval(end);
                return reads;
            }
            E::Try { operand, .. } | E::TryOption { operand, .. } => return self.eval(operand),
            E::Block { statements, tail } => {
                self.statements(statements);
                return self.eval(tail);
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.eval(condition);
                let facts = self.facts(condition);
                let before = self.state.clone();
                self.assume(&facts.when_true);
                let when_true = std::mem::replace(&mut self.state, before);
                self.assume(&facts.when_false);
                let when_false = self.state.take();
                let mut after = None;
                let mut reads = self.branch(&when_true, &mut after, then_branch);
                reads.extend(self.branch(&when_false, &mut after, else_branch));
                self.state = after;
                return reads;
            }
            E::Match {
                scrutinee, arms, ..
            } => {
                let matched = self.eval(scrutinee);
                let mut before = self.state.take();
                let mut after = None;
                let mut reads = Sources::new();
                for arm in arms {
                    self.state = before.clone();
                    match &arm.pattern {
                        ResolvedMatchPattern::Binding(binding) => {
                            self.bind(&binding.id, matched.clone());
                        }
                        ResolvedMatchPattern::Variant { fields, .. } => {
                            for field in fields {
                                self.bind(&field.binding.id, matched.clone());
                            }
                        }
                        _ => {}
                    }
                    let parsed = checks::parsed(scrutinee, &arm.pattern);
                    self.assume(&Some(parsed.into_iter().cloned().collect()));
                    if let Some(guard) = &arm.guard {
                        self.eval(guard);
                        join(&mut before, self.state.clone());
                    }
                    let bound = self.state.take();
                    reads.extend(self.branch(&bound, &mut after, &arm.value));
                }
                self.state = after;
                return reads;
            }
            E::LexicalExit { kind, value, .. } => {
                let returned = value.as_ref().map(|value| self.eval(value));
                if matches!(kind, LexicalExitKind::Return) && self.state.is_some() {
                    self.summary.result.extend(returned.into_iter().flatten());
                }
                let state = self.state.take();
                if let Some((broken, continued)) = self.loops.last_mut() {
                    match kind {
                        LexicalExitKind::Break => join(broken, state),
                        LexicalExitKind::Continue => join(continued, state),
                        LexicalExitKind::Return => {}
                    }
                }
            }
            E::Binary { op, left, right } => {
                self.eval(left);
                // The right operand of `&&` and `||` may not run.
                let skipped = self.state.clone();
                match op {
                    BinaryOp::And => self.assume(&self.facts(left).when_true),
                    BinaryOp::Or => self.assume(&self.facts(left).when_false),
                    _ => {}
                }
                self.eval(right);
                join(&mut self.state, skipped);
            }
            // The result ends the flow; the operands may still write.
            E::VecConstructor {
                statements, tail, ..
            } => {
                self.statements(statements);
                self.eval(tail);
            }
            E::Unary { value, .. }
            | E::Project { base: value, .. }
            | E::Upcast { source: value }
            | E::Yield { request: value } => {
                self.eval(value);
            }
            E::Invoke { callable, args } => {
                self.eval(callable);
                self.all(args);
            }
            E::VecFieldRead { args, .. } | E::RowLoan { args, .. } => {
                self.all(args);
            }
            E::NativeRustImportCall(call) => {
                self.all(&call.args);
            }
            // `Option` has one payload, so its match arm reads exactly this.
            E::ConstructVariant {
                variant, fields, ..
            } if variant.as_str() == "core.option" => {
                let payloads = fields.iter().map(|field| self.eval(&field.value));
                return payloads.flatten().collect();
            }
            E::ConstructRecord { fields, .. } | E::ConstructVariant { fields, .. } => {
                for field in fields {
                    self.eval(&field.value);
                }
            }
            E::UpdateRecord { base, fields, .. } => {
                self.eval(base);
                for field in fields {
                    self.eval(&field.value);
                }
            }
            // A closure body is a separate function; the rest has no operands.
            E::Closure { .. }
            | E::FunctionReference { .. }
            | E::Int(_)
            | E::Int32(_)
            | E::Char(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::ArrayU8(_)
            | E::RepeatArrayU8 { .. }
            | E::Float32(_)
            | E::Float64(_)
            | E::Bool(_)
            | E::String(_)
            | E::BorrowedUtf8Literal(_) => {}
        }
        Sources::new()
    }
}
