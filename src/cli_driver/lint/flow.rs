//! Direct flows of environment text to an output inside one function.
//!
//! The walk follows evaluation order over resolved bindings. A binding carries
//! the environment reads its current value came from; an assignment replaces
//! them, branches join them and loops repeat until nothing changes. Calls to
//! other functions, arithmetic, records, variants and collections end a flow.
use super::{location, Diagnostic, Location, Span};
use semaprax::ast::LexicalExitKind;
use semaprax::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedHostCommandOperation as Op,
    ResolvedMatchPattern, ResolvedProgram, ResolvedStatement, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Read {
    start: usize,
    line: usize,
    column: usize,
    name: &'static str,
}

type Reads = BTreeSet<Read>;
/// Bindings whose current value came from the environment. `None` is a point
/// that no execution reaches.
type State = Option<BTreeMap<ValueId, Reads>>;

pub(super) struct Flow {
    pub(super) span: Span,
    sink: Sink,
    reads: Reads,
}

/// The operation and the place its data goes to.
#[derive(Clone, Copy)]
struct Sink(&'static str, &'static str);

impl Flow {
    pub(super) fn warning(&self) -> Diagnostic {
        let Sink(operation, target) = self.sink;
        let mut message = String::new();
        if let Some(read) = self.reads.first() {
            message = format!(
                "text from `{}` at {}:{} reaches {target} through `{operation}`",
                read.name, read.line, read.column
            );
        }
        if self.reads.len() > 1 {
            message.push_str(&format!(" (and {} more)", self.reads.len() - 1));
        }
        Diagnostic::warning("SPX-LINT010", message, self.span).with_help(
            "environment values often hold secrets: write a fixed text or a property such as the length, or keep the output if this value is meant to be visible",
        )
    }

    /// Names only, so that a comparison of two reviews survives moved lines.
    pub(super) fn subject(&self) -> String {
        let names: BTreeSet<_> = self.reads.iter().map(|read| read.name).collect();
        let names: Vec<_> = names.into_iter().collect();
        format!("{} to {}", names.join("+"), self.sink.0)
    }
}

pub(super) fn collect(program: &ResolvedProgram) -> BTreeMap<Location, Flow> {
    let mut flows = BTreeMap::new();
    let instances = program.function_instances.iter().map(|i| &i.function);
    for function in program.functions.iter().chain(instances) {
        if reads_environment(function) {
            let mut walk = Walk {
                state: Some(BTreeMap::new()),
                loops: Vec::new(),
                heads: BTreeMap::new(),
                flows: &mut flows,
            };
            walk.eval(&function.body);
        }
    }
    flows
}

fn read_name(operation: Op) -> Option<&'static str> {
    match operation {
        Op::EnvNameUtf8 => Some("env_name_utf8"),
        Op::EnvValueUtf8 => Some("env_value_utf8"),
        // The number of entries is not text from the environment.
        _ => None,
    }
}

fn reads_environment(function: &ResolvedFunction) -> bool {
    let mut found = false;
    semaprax::hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::HostCommandCall(call) = &expr.kind {
            found |= read_name(call.operation).is_some();
        }
    });
    found
}

/// The written argument of an output operation. A path, host or URL is not
/// output data and stays unreported.
fn command_sink(operation: Op) -> Option<(usize, Sink)> {
    Some(match operation {
        Op::StdoutAppend => (0, Sink("stdout_append", "standard output")),
        Op::StderrWrite => (0, Sink("stderr_write", "standard error")),
        Op::StderrAppend => (0, Sink("stderr_append", "standard error")),
        Op::FileWriteNew => (2, Sink("file_write_new", "a file")),
        Op::FileWriteAtomic => (2, Sink("file_write_atomic", "a file")),
        Op::FileWriteAtomicChecked => (2, Sink("file_write_atomic_checked", "a file")),
        Op::NetSend => (1, Sink("net_send", "the network")),
        Op::HttpsPost => (1, Sink("https_post", "the network")),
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
            for (binding, reads) in other {
                state.entry(binding).or_default().extend(reads);
            }
        }
    }
}

struct Walk<'a> {
    state: State,
    /// States at the `break` and `continue` statements of the open loops.
    loops: Vec<(State, State)>,
    /// The last state at each loop head. Starting from it again keeps the
    /// total work of nested loops bounded by the number of environment reads.
    heads: BTreeMap<Location, State>,
    flows: &'a mut BTreeMap<Location, Flow>,
}

impl Walk<'_> {
    fn bind(&mut self, binding: &ValueId, reads: Reads) {
        if let Some(state) = &mut self.state {
            if reads.is_empty() {
                state.remove(binding);
            } else {
                state.insert(binding.clone(), reads);
            }
        }
    }

    fn place(&self, place: &semaprax::hir::Place) -> Reads {
        if !place.projections.is_empty() {
            return Reads::new();
        }
        let state = self.state.as_ref();
        state
            .and_then(|state| state.get(&place.root))
            .cloned()
            .unwrap_or_default()
    }

    fn all(&mut self, arguments: &[ResolvedExpr]) -> Vec<Reads> {
        arguments.iter().map(|value| self.eval(value)).collect()
    }

    fn write(&mut self, span: Span, sink: Sink, reads: Option<&Reads>) {
        let Some(reads) = reads.filter(|reads| !reads.is_empty()) else {
            return;
        };
        let flow = self.flows.entry(location(span)).or_insert_with(|| Flow {
            span,
            sink,
            reads: Reads::new(),
        });
        flow.reads.extend(reads);
    }

    /// Run one of several alternatives that all start from `before`.
    fn branch(&mut self, before: &State, after: &mut State, body: &ResolvedExpr) -> Reads {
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

    /// The environment reads that the value of `expr` contains.
    fn eval(&mut self, expr: &ResolvedExpr) -> Reads {
        use ResolvedExprKind as E;
        match &expr.kind {
            E::Place(place) | E::BorrowPlace { place, .. } => return self.place(place),
            E::HostCommandCall(call) => {
                let arguments = self.all(&call.args);
                if let Some((index, sink)) = command_sink(call.operation) {
                    self.write(expr.span, sink, arguments.get(index));
                }
                return read_name(call.operation)
                    .map(|name| Read {
                        start: expr.span.start,
                        line: expr.span.line,
                        column: expr.span.column,
                        name,
                    })
                    .into_iter()
                    .collect();
            }
            E::Call { callee, args, .. } => {
                let arguments = self.all(args);
                if callee.as_str() == "core.host.stdout-write" {
                    let sink = Sink("stdout_write", "standard output");
                    self.write(expr.span, sink, arguments.first());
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
                let mut reads = Reads::new();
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
                if let Some(value) = value {
                    self.eval(value);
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
        Reads::new()
    }
}
