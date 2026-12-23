//! Flows of environment text to an output, inside functions and through calls.
//!
//! The walk follows evaluation order over resolved bindings. A binding carries
//! the sources its current value came from; an assignment replaces them,
//! branches join them and loops repeat until nothing changes. A parameter is a
//! source too, so one walk yields a [`Summary`] of its function: what the result
//! contains and which parameters are written. A call applies the summary of its
//! callee. Arithmetic, records, collections and closures end a flow.
use super::{location, Diagnostic, Location, Span};
use semaprax::ast::{AuditedCall, ExprKind, LetSyntax, LexicalExitKind, Program, Statement};
use semaprax::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedHostCommandOperation as Op,
    ResolvedMatchPattern, ResolvedProgram, ResolvedStatement, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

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
enum Source {
    Env(Read),
    Param(usize),
}

type Sources = BTreeSet<Source>;
/// Bindings whose current value came from a source. `None` is a point that no
/// execution reaches.
type State = Option<BTreeMap<ValueId, Sources>>;

/// The place an operation's data goes to, and where that operation is.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Write {
    line: usize,
    column: usize,
    target: &'static str,
}

/// Every written operation once, with its first position.
type Writes = BTreeMap<&'static str, Write>;

#[derive(Clone)]
pub(super) struct Flow {
    pub(super) span: Span,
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
            message = format!(
                "environment {} from `{}` at {}:{} reaches {} through ",
                kind(read).1,
                read.name,
                read.line,
                read.column,
                targets.join(" and ")
            );
        }
        match &self.through {
            None => {
                let names: Vec<_> = self.writes.keys().map(|name| format!("`{name}`")).collect();
                message.push_str(&names.join(" and "));
            }
            Some(function) => {
                let writes: Vec<_> = self
                    .writes
                    .iter()
                    .map(|(name, write)| format!("`{name}` at {}:{}", write.line, write.column))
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
        let writes: Vec<_> = self.writes.keys().copied().collect();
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

fn add_write(writes: &mut Writes, name: &'static str, write: Write) {
    let first = writes.entry(name).or_insert(write);
    *first = write.min(*first);
}

/// One `@audit("reason")` and the only call it covers.
pub(super) struct Accepted {
    pub(super) function: String,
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
                            function: function.stable_id.clone(),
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
    match operation {
        Op::EnvNameUtf8 => Some("env_name_utf8"),
        Op::EnvValueUtf8 => Some("env_value_utf8"),
        // The number of entries is not text from the environment.
        _ => None,
    }
}

/// The written argument of an output operation. A path, host or URL is not
/// output data and stays unreported.
fn command_sink(operation: Op) -> Option<(usize, &'static str, &'static str)> {
    Some(match operation {
        Op::StdoutAppend => (0, "stdout_append", "standard output"),
        Op::StderrWrite => (0, "stderr_write", "standard error"),
        Op::StderrAppend => (0, "stderr_append", "standard error"),
        Op::FileWriteNew => (2, "file_write_new", "a file"),
        Op::FileWriteAtomic => (2, "file_write_atomic", "a file"),
        Op::FileWriteAtomicChecked => (2, "file_write_atomic_checked", "a file"),
        Op::NetSend => (1, "net_send", "the network"),
        Op::HttpsPost => (1, "https_post", "the network"),
        _ => return None,
    })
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
    flows: BTreeMap<Location, Flow>,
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
        name: &'static str,
        write: Write,
        sources: Option<&Sources>,
    ) {
        for source in sources.into_iter().flatten() {
            match source {
                Source::Param(index) => {
                    let writes = self.summary.writes.entry(*index).or_default();
                    add_write(writes, name, write);
                }
                Source::Env(read) => {
                    let flow = self.flows.entry(location(span)).or_insert_with(|| Flow {
                        span,
                        through: through.map(str::to_owned),
                        writes: Writes::new(),
                        reads: BTreeSet::new(),
                    });
                    flow.reads.insert(*read);
                    add_write(&mut flow.writes, name, write);
                }
            }
        }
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
            match source {
                Source::Env(_) => {
                    result.insert(*source);
                }
                Source::Param(index) => result.extend(arguments.get(*index).into_iter().flatten()),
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
            let mut exit = self.state.clone();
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
                if let Some((index, name, target)) = command_sink(call.operation) {
                    let write = at(expr.span, target);
                    self.write(expr.span, None, name, write, arguments.get(index));
                }
                return read_name(call.operation)
                    .map(|name| {
                        Source::Env(Read {
                            start: expr.span.start,
                            line: expr.span.line,
                            column: expr.span.column,
                            name,
                        })
                    })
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
                    self.write(expr.span, None, "stdout_write", write, arguments.first());
                }
                return arguments
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| carries(callee.as_str(), *index))
                    .flat_map(|(_, reads)| reads)
                    .collect();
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
                let before = self.state.take();
                let mut after = None;
                let mut reads = self.branch(&before, &mut after, then_branch);
                reads.extend(self.branch(&before, &mut after, else_branch));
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
            E::Binary { left, right, .. } => {
                self.eval(left);
                // The right operand of `&&` and `||` may not run.
                let skipped = self.state.clone();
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
