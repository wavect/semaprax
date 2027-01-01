//! Flows of text from outside the program to a place where it takes effect.
//!
//! The walk follows evaluation order over resolved bindings. A binding carries
//! the sources of its current value, field by field; an assignment replaces
//! them, branches join them and loops repeat until nothing changes. A parameter
//! is a source too, so one walk yields a [`Summary`] of its function: what the
//! result contains and which parameters reach a sink. A call applies the summary
//! of its callee, also across the modules of a Project. Arithmetic, collections
//! and closures end a flow, and so does a check that the rule accepts as a
//! sanitizer. Which operations and checks count is data: see [`rules`].
use super::{location, Diagnostic, Location, Span};
use semaprax::ast::{
    AuditedCall, BinaryOp, ExprKind, LetSyntax, LexicalExitKind, Program, Statement,
};
use semaprax::hir::{
    DeclarationId, PlaceProjection, ResolvedExpr, ResolvedExprKind, ResolvedFieldInitializer,
    ResolvedFunction, ResolvedHostCommandOperation as Op, ResolvedMatchPattern,
    ResolvedRecordMatchFieldPattern as FieldPattern, ResolvedRecordMatchPatternField,
    ResolvedStatement, ValueId,
};
use semaprax::project::CheckedModule as Module;
use std::collections::{BTreeMap, BTreeSet};

#[path = "checks.rs"]
mod checks;
#[path = "flow/rules.rs"]
mod rules;
#[path = "flow/summary.rs"]
mod summary;
#[path = "flow/value.rs"]
mod value;
use rules::{At, Rule};
pub(super) use rules::{ENVIRONMENT, INPUT};
pub(super) use summary::{alone, collect_all};
use summary::{Callees, Summary};
use value::{inside, mixed, part, whole, Fields, Path, Read, Source, Sources};

/// The flows of every rule in one module.
#[derive(Clone, Default)]
pub(super) struct Flows {
    /// By call and rule code.
    pub(super) found: BTreeMap<(Location, &'static str), Flow>,
    /// Where text went into a container or closure.
    pub(super) ends: BTreeSet<Location>,
}

impl Flows {
    /// Count the lines that messages name from the start of each module.
    /// `before` has the line breaks in front of each module of a joined
    /// program; the span of a flow keeps its place there.
    pub(super) fn relocate(&mut self, before: &[usize]) {
        let own = |module: usize, line: usize| {
            line.saturating_sub(before.get(module).copied().unwrap_or_default())
        };
        for flow in self.found.values_mut() {
            let reads = std::mem::take(&mut flow.reads).into_iter();
            flow.reads = reads
                .map(|read| Read {
                    line: own(read.module, read.line),
                    ..read
                })
                .collect();
            for write in flow.writes.values_mut() {
                write.line = own(write.module, write.line);
            }
        }
    }
}

/// Bindings whose current value came from a source. `None` is a point that no
/// execution reaches.
type State = Option<BTreeMap<ValueId, Sources>>;

/// The first position of a sink.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Write {
    module: usize,
    line: usize,
    column: usize,
}

/// Every reached sink once, by its index in the rule.
type Writes = BTreeMap<usize, Write>;

#[derive(Clone)]
pub(super) struct Flow {
    rule: &'static Rule,
    module: usize,
    pub(super) span: Span,
    /// The called function that writes, unless the call itself is the sink.
    through: Option<String>,
    writes: Writes,
    reads: BTreeSet<Read>,
}

impl Flow {
    /// `paths` names the modules in the order passed to [`collect_all`].
    pub(super) fn warning(&self, paths: &[&str]) -> Diagnostic {
        let position = |module: usize, line: usize, column: usize| {
            if module == self.module {
                format!("{line}:{column}")
            } else {
                format!("{}:{line}:{column}", paths[module])
            }
        };
        let sinks = &self.rule.sinks;
        let mut message = String::new();
        let mut help = "";
        if let Some(read) = self.reads.first() {
            let source = &self.rule.sources[read.kind];
            let targets: BTreeSet<_> = self.writes.keys().map(|sink| sinks[*sink].target).collect();
            let targets: Vec<_> = targets.into_iter().collect();
            message = format!(
                "{} from `{}` at {} reaches {} through ",
                source.what,
                source.name,
                position(read.module, read.line, read.column),
                targets.join(" and ")
            );
            help = source.help;
        }
        let write = |(sink, at): (&usize, &Write)| match &self.through {
            None => format!("`{}`", sinks[*sink].name),
            Some(_) => format!(
                "`{}` at {}",
                sinks[*sink].name,
                position(at.module, at.line, at.column)
            ),
        };
        let writes: BTreeSet<_> = self.writes.iter().map(write).collect();
        let writes: Vec<_> = writes.into_iter().collect();
        if let Some(function) = &self.through {
            message.push_str(&format!("`{function}`, which leads to "));
        }
        message.push_str(&writes.join(" and "));
        if self.reads.len() > 1 {
            message.push_str(&format!(" (and {} more)", self.reads.len() - 1));
        }
        Diagnostic::warning(self.rule.code, message, self.span).with_help(help)
    }

    /// Names only, so that a comparison of two reviews survives moved lines.
    pub(super) fn subject(&self) -> String {
        let sources = self.reads.iter();
        let sources = sources.map(|read| self.rule.sources[read.kind].name);
        let sinks = self.writes.keys().map(|sink| self.rule.sinks[*sink].name);
        let join = |names: BTreeSet<&str>| names.into_iter().collect::<Vec<_>>().join("+");
        format!("{} to {}", join(sources.collect()), join(sinks.collect()))
    }

    fn merge(&mut self, other: Self) {
        self.reads.extend(other.reads);
        for (sink, write) in other.writes {
            add_write(&mut self.writes, sink, write);
        }
    }
}

fn add_write(writes: &mut Writes, sink: usize, write: Write) {
    let first = writes.entry(sink).or_insert(write);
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

/// `value` with nothing from a source in the part at `path`.
fn without(fields: &Fields<'_>, value: Sources, path: &[DeclarationId]) -> Sources {
    let Some((first, rest)) = path.split_first() else {
        return Sources::new();
    };
    let inner = part(&value, std::slice::from_ref(first));
    let inner = without(fields, inner, rest);
    fields.replace(value, first, inner)
}

struct Walk<'a> {
    rule: &'static Rule,
    module: usize,
    state: State,
    /// States at the `break` and `continue` statements of the open loops.
    loops: Vec<(State, State)>,
    /// The last state at each loop head. Starting from it again keeps the
    /// total work of nested loops bounded by the number of sources.
    heads: BTreeMap<Location, State>,
    /// Bindings that some statement of the function assigns.
    assigned: BTreeSet<ValueId>,
    /// A binding that holds the same text as a place for as long as it lives:
    /// a view or a copy, where neither side is ever assigned.
    aliases: BTreeMap<ValueId, (ValueId, Path)>,
    /// Calls and closures where text went somewhere that is not followed.
    ends: BTreeSet<Location>,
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
        let state = self.state.as_ref();
        let Some(value) = state.and_then(|state| state.get(&place.root)) else {
            return Sources::new();
        };
        let fields = place.projections.iter().map(|projection| {
            let (PlaceProjection::Field(field) | PlaceProjection::VariantField { field, .. }) =
                projection;
            field.clone()
        });
        part(value, &fields.collect::<Vec<_>>())
    }

    /// Bind the names of a record pattern to the parts they take.
    fn bind_fields(&mut self, fields: &[ResolvedRecordMatchPatternField], value: &Sources) {
        for field in fields {
            let taken = part(value, std::slice::from_ref(&field.field));
            match &field.pattern {
                FieldPattern::Binding(binding) => self.bind(&binding.id, taken),
                FieldPattern::Record { fields, .. } => self.bind_fields(fields, &taken),
                FieldPattern::Wildcard => {}
            }
        }
    }

    fn construct(&mut self, fields: &[ResolvedFieldInitializer]) -> Sources {
        let mut result = Sources::new();
        for field in fields {
            let value = self.eval(&field.value);
            result.extend(inside(std::slice::from_ref(&field.field), value));
        }
        result
    }

    /// Text from `sources` goes where no rule follows it.
    fn end(&mut self, span: Span, sources: &Sources) {
        for (_, source) in sources {
            match source {
                Source::Read(_) => {
                    self.ends.insert(location(span));
                }
                Source::Param(index, path) => {
                    self.summary.ends.insert((*index, path.clone()));
                }
            }
        }
    }

    fn remember_alias(&mut self, binding: &ValueId, value: &ResolvedExpr) {
        if let Some((root, path)) = checks::text_root(value) {
            if !self.assigned.contains(binding) && !self.assigned.contains(&root) {
                self.aliases.insert(binding.clone(), (root, path));
            }
        }
    }

    /// The checked places and every other place with the same text.
    fn same_text(&self, known: &checks::Places) -> checks::Places {
        let mut places = known.clone();
        loop {
            let mut found = Vec::new();
            for (alias, (root, path)) in &self.aliases {
                for (binding, fields) in &places {
                    if binding == alias {
                        found.push((root.clone(), [path.as_slice(), fields].concat()));
                    }
                    if binding == root {
                        if let Some(rest) = fields.strip_prefix(path.as_slice()) {
                            found.push((alias.clone(), rest.to_vec()));
                        }
                    }
                }
            }
            let before = places.len();
            places.extend(found);
            if places.len() == before {
                return places;
            }
        }
    }

    fn all(&mut self, arguments: &[ResolvedExpr]) -> Vec<Sources> {
        arguments.iter().map(|value| self.eval(value)).collect()
    }

    /// Text from `sources` reaches a sink at `span`, here or in `through`.
    fn write(
        &mut self,
        span: Span,
        through: Option<&str>,
        sink: usize,
        write: Write,
        sources: &Sources,
    ) {
        for (_, source) in sources {
            match source {
                Source::Param(index, path) => {
                    let key = (*index, path.clone());
                    let writes = self.summary.writes.entry(key).or_default();
                    add_write(writes, sink, write);
                }
                Source::Read(read) => {
                    let flow = self.flows.entry(location(span)).or_insert_with(|| Flow {
                        rule: self.rule,
                        module: self.module,
                        span,
                        through: through.map(str::to_owned),
                        writes: Writes::new(),
                        reads: BTreeSet::new(),
                    });
                    flow.reads.insert(*read);
                    add_write(&mut flow.writes, sink, write);
                }
            }
        }
    }

    /// Report the operation if it is a sink; its text if it is a source.
    fn operation(&mut self, span: Span, at: At<'_>, arguments: &[Sources]) -> Option<Sources> {
        let rule = self.rule;
        for (index, sink) in rule.sinks.iter().enumerate() {
            if let (true, Some(sources)) = (sink.at == at, arguments.get(sink.argument)) {
                let write = Write {
                    module: self.module,
                    line: span.line,
                    column: span.column,
                };
                self.write(span, None, index, write, sources);
            }
        }
        let kind = rule.sources.iter().position(|source| source.at == at)?;
        Some(whole(Source::Read(Read {
            kind,
            module: self.module,
            start: span.start,
            line: span.line,
            column: span.column,
        })))
    }

    /// The sources in the result of a call to a function with a summary.
    fn call(&mut self, span: Span, function: usize, arguments: &[Sources]) -> Sources {
        let callees = self.callees;
        let (name, summary) = callees.summary(function);
        let argument = |index: &usize, path: &[DeclarationId]| {
            arguments.get(*index).map(|value| part(value, path))
        };
        for (index, path) in &summary.ends {
            let sources = argument(index, path).unwrap_or_default();
            self.end(span, &sources);
        }
        for ((index, path), writes) in &summary.writes {
            let sources = argument(index, path).unwrap_or_default();
            for (sink, write) in writes {
                self.write(span, Some(name), *sink, *write, &sources);
            }
        }
        let mut result = Sources::new();
        for (at, source) in &summary.result {
            match source {
                Source::Read(_) => {
                    result.insert((at.clone(), source.clone()));
                }
                Source::Param(index, path) => {
                    result.extend(inside(at, argument(index, path).unwrap_or_default()));
                }
            }
        }
        result
    }

    fn facts(&self, condition: &ResolvedExpr) -> checks::Facts {
        let sanitizers = &self.rule.sanitizers;
        checks::facts(condition, sanitizers, &|call| self.callees.proves(call))
    }

    /// Record that a check holds for these places from here on: their text no
    /// longer comes from a source.
    fn assume(&mut self, known: &Option<checks::Places>) {
        let Some(known) = known else { return };
        let places = self.same_text(known);
        let fields = &self.callees.fields;
        let Some(state) = &mut self.state else { return };
        for (binding, path) in &places {
            if let Some(value) = state.remove(binding) {
                let kept = without(fields, value, path);
                if !kept.is_empty() {
                    state.insert(binding.clone(), kept);
                }
            }
        }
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
                ResolvedStatement::Let { binding, value, .. } => {
                    let reads = self.eval(value);
                    self.bind(&binding.id, reads);
                    self.remember_alias(&binding.id, value);
                }
                ResolvedStatement::Assign {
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
                ResolvedStatement::Assign {
                    binding,
                    field: Some(field),
                    value,
                    ..
                } => {
                    let new = self.eval(value);
                    let state = self.state.as_ref();
                    let old = state.and_then(|state| state.get(&binding.id)).cloned();
                    let fields = &self.callees.fields;
                    let value = fields.replace(old.unwrap_or_default(), field, new);
                    self.bind(&binding.id, value);
                }
                ResolvedStatement::CopyDiscard { value, .. } => {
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
            E::Place(place) => return self.place(place),
            // A stdin chunk is a loan of a reader, so it is read here.
            E::BorrowPlace { operation, place } => {
                let at = At::Function(operation.as_str());
                return self
                    .operation(expr.span, at, &[])
                    .unwrap_or_else(|| self.place(place));
            }
            E::HostCommandCall(call) => {
                let arguments = self.all(&call.args);
                return self
                    .operation(expr.span, At::Host(call.operation), &arguments)
                    .unwrap_or_default();
            }
            E::Call {
                callee,
                instance,
                args,
                ..
            } => {
                let arguments = self.all(args);
                let at = At::Function(callee.as_str());
                if let Some(read) = self.operation(expr.span, at, &arguments) {
                    return read;
                }
                if let Some(function) = self.callees.find(callee, instance.as_ref()) {
                    return self.call(expr.span, function, &arguments);
                }
                // A parse admits nothing but a number.
                if self.rule.sanitizers.parse.contains(&at) {
                    return Sources::new();
                }
                if rules::STORES.iter().any(|store| {
                    let id = callee.as_str();
                    id == *store || (store.ends_with('.') && id.starts_with(store))
                }) {
                    for sources in &arguments {
                        self.end(expr.span, sources);
                    }
                }
                let carried = arguments
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| carries(callee.as_str(), *index))
                    .flat_map(|(_, sources)| sources);
                return mixed(carried.collect());
            }
            E::LiteralFormat { args, .. } => {
                return mixed(self.all(args).into_iter().flatten().collect())
            }
            E::ByteRange {
                source, start, end, ..
            } => {
                let reads = self.eval(source);
                self.eval(start);
                self.eval(end);
                return reads;
            }
            E::Try {
                operand,
                ok_field,
                err_field,
                ..
            } => {
                let value = self.eval(operand);
                // `?` may return the error to the caller.
                let error = std::slice::from_ref(err_field);
                let returned = inside(error, part(&value, error));
                if self.state.is_some() {
                    self.summary.result.extend(returned);
                }
                return part(&value, std::slice::from_ref(ok_field));
            }
            E::TryOption {
                operand,
                some_field,
                ..
            } => return part(&self.eval(operand), std::slice::from_ref(some_field)),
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
                // Each branch starts from what its own outcome establishes.
                let facts = self.facts(condition);
                let tested = self.state.clone();
                self.assume(&facts.when_true);
                let when_true = std::mem::replace(&mut self.state, tested);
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
                                let taken = part(&matched, std::slice::from_ref(&field.field));
                                self.bind(&field.binding.id, taken);
                            }
                        }
                        ResolvedMatchPattern::Record { fields, .. } => {
                            self.bind_fields(fields, &matched);
                        }
                        _ => {}
                    }
                    let sanitizers = &self.rule.sanitizers;
                    let parsed = checks::parsed(scrutinee, &arm.pattern, sanitizers);
                    self.assume(&Some(parsed.into_iter().collect()));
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
            E::Project { base, field } => {
                return part(&self.eval(base), std::slice::from_ref(field));
            }
            // An ancestor has the first fields of its descendant.
            E::Upcast { source } => return self.eval(source),
            E::Unary { value, .. } | E::Yield { request: value } => {
                self.eval(value);
            }
            E::Invoke { callable, args } => {
                self.eval(callable);
                for sources in self.all(args) {
                    self.end(expr.span, &sources);
                }
            }
            // A closure body is a separate function.
            E::Closure { captures, .. } => {
                for capture in captures {
                    let sources = self.eval(&capture.value);
                    self.end(expr.span, &sources);
                }
            }
            E::VecFieldRead { args, .. } | E::RowLoan { args, .. } => {
                self.all(args);
            }
            E::NativeRustImportCall(call) => {
                self.all(&call.args);
            }
            E::ConstructRecord { fields, .. } | E::ConstructVariant { fields, .. } => {
                return self.construct(fields);
            }
            E::UpdateRecord { base, fields, .. } => {
                let mut value = self.eval(base);
                for field in fields {
                    let new = self.eval(&field.value);
                    value = self.callees.fields.replace(value, &field.field, new);
                }
                return value;
            }
            // The rest has no operands.
            E::FunctionReference { .. }
            | E::Int(_)
            | E::Int32(_)
            | E::Uint32(_)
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
