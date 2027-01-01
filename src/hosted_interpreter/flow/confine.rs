//! Value-level preflight for redactor-confined release. Each value carries the
//! protected sources that influenced it, including through control decisions.
//! Only an approved redactor relabels its result, and only an exact sink site
//! accepts that label. Every unlisted operation or shape is refused.
use super::{Confine, Denial, Policy, Sink, Source};
use crate::ast::{BinaryOp, Program};
use crate::byte_ops::ByteOp;
use crate::hir::{
    push_resolved_expression_children_in_authored_order, ResolvedExpr, ResolvedExprKind as E,
    ResolvedFunction, ResolvedHostCommandOperation as H, ResolvedMatchPattern as P,
    ResolvedProgram, ResolvedRecordMatchFieldPattern as F, ResolvedRecordMatchPatternField,
    ResolvedStatement as S, ValueId,
};
use crate::string_ops::StringOp as T;
use std::collections::{BTreeMap, BTreeSet};

/// `Redacted` names the redactor by its index in `Walk::redactors`.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Atom {
    Raw(Source),
    Redacted(Source, usize),
}

type Labels = BTreeSet<Atom>;
type Env = BTreeMap<ValueId, Value>;

/// `target` is the one function a callable value must denote, when known.
#[derive(Clone, Default, Eq, PartialEq)]
struct Value {
    labels: Labels,
    target: Option<String>,
}

impl Value {
    fn of(labels: Labels) -> Self {
        Self {
            labels,
            target: None,
        }
    }

    fn join(&mut self, other: Self) {
        self.labels.extend(other.labels);
        if self.target != other.target {
            self.target = None;
        }
    }
}

fn union(left: &Labels, right: &Labels) -> Labels {
    left.union(right).copied().collect()
}

fn merge(env: &mut Env, other: Env) {
    for (id, value) in other {
        match env.get_mut(&id) {
            Some(existing) => existing.join(value),
            None => {
                env.insert(id, value);
            }
        }
    }
}

pub(super) struct Report {
    pub(super) result: Result<(), Denial>,
    /// Program identities and digests only. Never input or program values.
    pub(super) notes: Vec<String>,
}

pub(super) fn check(
    source: &Program,
    program: &ResolvedProgram,
    entry: &str,
    policy: &Policy,
    rows: &[Confine],
    revision: &str,
) -> Report {
    let mut notes = Vec::new();
    let mut redactors = Vec::new();
    let mut digests = Vec::new();
    let names: BTreeSet<&str> = rows
        .iter()
        .filter(|row| row.entry == entry)
        .map(|row| row.redactor.as_str())
        .collect();
    for name in names {
        match digest(source, program, name) {
            Some(digest) => {
                notes.push(format!("redactor {name} digest {digest}"));
                redactors.push(name.to_owned());
                digests.push(digest);
            }
            // Its result keeps raw labels, so no row can release it.
            None => notes.push(format!("redactor {name} is not an admitted pure function")),
        }
    }
    let mut walk = Walk {
        program,
        policy,
        rows: rows
            .iter()
            .filter(|row| row.entry == entry && row.revision == revision)
            .filter(|row| {
                redactors
                    .iter()
                    .zip(&digests)
                    .any(|(name, digest)| *name == row.redactor && *digest == row.redactor_digest)
            })
            .collect(),
        redactors,
        active: Vec::new(),
        budget: 50_000,
        denied: false,
        sites: BTreeMap::new(),
    };
    let result = walk
        .call(entry, Vec::new(), &Labels::new(), 0)
        .and_then(|value| {
            // The result decides completion, and completion is observable.
            if !value.labels.is_empty() {
                walk.denied = true;
                notes.push("the entry result carries protected input".to_owned());
            }
            if walk.denied {
                Err(Denial::Denied)
            } else {
                Ok(())
            }
        });
    for ((site, sink), raw) in &walk.sites {
        let sink = match sink {
            Sink::Stdout => "process.stdout.write",
            _ => "process.stderr.write",
        };
        let kind = if *raw { "raw" } else { "redacted" };
        notes.push(format!("site {site} sink {sink} carries {kind} input"));
    }
    Report { result, notes }
}

fn find<'a>(program: &'a ResolvedProgram, id: &str) -> Option<&'a ResolvedFunction> {
    let mut found = program
        .functions
        .iter()
        .filter(|f| f.id.as_str() == id)
        .chain(
            program
                .function_instances
                .iter()
                .filter(|f| f.id.as_str() == id)
                .map(|f| &f.function),
        );
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// Digest the canonical source of a pure redactor and every function it can
/// reach, together with the module's types and selected prelude. A callable
/// parameter would leave part of the meaning to the caller, so refuse it.
pub(super) fn digest(source: &Program, program: &ResolvedProgram, id: &str) -> Option<String> {
    let root = program.functions.iter().find(|f| f.id.as_str() == id)?;
    if !root.effects.is_empty()
        || root.yields.is_some()
        || root.params.iter().any(|p| p.ty.is_callable())
        // The formatter locates agent operations by position in the full list.
        || !source.agents.is_empty()
        || !source.functions.iter().any(|f| f.stable_id == id)
    {
        return None;
    }
    let mut kept = BTreeSet::from([id.to_owned()]);
    let mut seen = BTreeSet::from([id.to_owned()]);
    let mut functions = vec![root];
    while let Some(function) = functions.pop() {
        let mut pending: Vec<&ResolvedExpr> = function.requires.iter().collect();
        pending.extend(&function.ensures);
        pending.push(&function.body);
        while let Some(e) = pending.pop() {
            push_resolved_expression_children_in_authored_order(e, &mut pending);
            let (declaration, body) = match &e.kind {
                E::Call {
                    callee, instance, ..
                } => (
                    callee.as_str(),
                    instance.as_ref().map_or(callee.as_str(), |i| i.as_str()),
                ),
                E::FunctionReference { target } => (target.as_str(), target.as_str()),
                _ => continue,
            };
            // Compiler-owned operations have no body and belong to the prelude.
            if let Some(next) = find(program, body) {
                kept.insert(declaration.to_owned());
                if seen.insert(body.to_owned()) {
                    functions.push(next);
                }
            }
        }
    }
    let mut slice = source.clone();
    slice.functions.retain(|f| kept.contains(&f.stable_id));
    Some(crate::graph::revision(&slice))
}

/// Operations whose result depends only on their operands and which change no
/// other value. Listed one by one so a new operation starts out refused.
fn pure(id: &str) -> bool {
    use ByteOp as B;
    crate::byte_ops::by_id(id).is_some_and(|op| {
        matches!(
            op,
            B::Len
                | B::Get
                | B::ReadLe
                | B::ZeroPrefix
                | B::PrefixClass
                | B::Range
                | B::Copy
                | B::BytesAsSlice
                | B::ArrayAsSlice
                | B::StrAsBytes
                | B::StringAsStr
                | B::Zeroed
                | B::ZeroedBounded
                | B::Set
                | B::Set5
        )
    }) || crate::string_ops::by_id(id).is_some_and(|op| {
        matches!(
            op,
            T::Take
                | T::Len
                | T::Concat
                | T::IsEmpty
                | T::StartsWith
                | T::Contains
                | T::LenChars
                | T::FromChar
                | T::FromI64
                | T::FromUsize
                | T::Slice
                | T::Find
                | T::ToI64
                | T::Trim
                | T::ByteAt
                | T::Compare
                | T::FromStr
                | T::FromUtf8
                | T::UsizeFromI64
                | T::I64FromUsize
                | T::I64FromU8
                | T::UsizeFromU8
                | T::U8FromI64
                | T::CharFromU8
        )
    })
}

struct Walk<'a> {
    program: &'a ResolvedProgram,
    policy: &'a Policy,
    /// Only rows whose entry, revision and redactor digest already match.
    rows: Vec<&'a Confine>,
    redactors: Vec<String>,
    active: Vec<String>,
    budget: usize,
    denied: bool,
    sites: BTreeMap<(String, Sink), bool>,
}

impl Walk<'_> {
    fn spend(&mut self) -> Result<(), Denial> {
        self.budget = self.budget.checked_sub(1).ok_or(Denial::Incomplete)?;
        Ok(())
    }

    fn call(
        &mut self,
        id: &str,
        args: Vec<Value>,
        pc: &Labels,
        depth: usize,
    ) -> Result<Value, Denial> {
        self.spend()?;
        if self.active.len() >= 32 || self.active.iter().any(|seen| seen == id) {
            return Err(Denial::Incomplete);
        }
        let program = self.program;
        let f = find(program, id).ok_or(Denial::Incomplete)?;
        if f.params.len() != args.len() {
            return Err(Denial::Incomplete);
        }
        let mut env: Env = f.params.iter().map(|p| p.id.clone()).zip(args).collect();
        self.active.push(id.to_owned());
        for clause in &f.requires {
            self.expr(clause, &mut env, pc, depth)?;
        }
        let mut out = self.expr(&f.body, &mut env, pc, depth)?;
        env.insert(f.result_id.clone(), out.clone());
        for clause in &f.ensures {
            self.expr(clause, &mut env, pc, depth)?;
        }
        self.active.pop();
        if let Some(index) = self.redactors.iter().position(|name| name == id) {
            out = Value::of(
                out.labels
                    .into_iter()
                    .map(|atom| match atom {
                        Atom::Raw(source) => Atom::Redacted(source, index),
                        other => other,
                    })
                    .collect(),
            );
        }
        // Added after relabelling: a redactor never releases the decision to
        // call it.
        out.labels.extend(pc);
        Ok(out)
    }

    fn sink(&mut self, e: &ResolvedExpr, sink: Sink, labels: &Labels, pc: &Labels) {
        // A release of a value never authorizes the decision to execute a sink.
        self.denied |= !pc.is_empty();
        if labels.is_empty() {
            return;
        }
        let site = e.id.as_str();
        let mut raw = false;
        for atom in labels {
            let approved = match *atom {
                Atom::Raw(_) => {
                    raw = true;
                    false
                }
                Atom::Redacted(source, index) => self.rows.iter().any(|row| {
                    row.source == source
                        && row.sink == sink
                        && row.site == site
                        && row.redactor == self.redactors[index]
                }),
            };
            self.denied |= !approved;
        }
        *self.sites.entry((site.to_owned(), sink)).or_default() |= raw;
    }

    fn read(&self, source: Source, mut labels: Labels) -> Labels {
        if self.policy.protect.contains(&source) {
            labels.insert(Atom::Raw(source));
        }
        labels
    }

    fn host(
        &mut self,
        e: &ResolvedExpr,
        op: H,
        labels: Labels,
        pc: &Labels,
    ) -> Result<Labels, Denial> {
        let all = union(&labels, pc);
        Ok(match op {
            H::ArgsLen | H::ArgUtf8 => self.read(Source::Args, all),
            // Consuming stdin changes what a later read returns. Refuse when
            // protected input decides whether or how much to consume.
            H::StdinRead if all.is_empty() => self.read(Source::Stdin, all),
            H::FileRead => self.read(Source::File, all),
            H::EnvLen | H::EnvNameUtf8 | H::EnvValueUtf8 => self.read(Source::Environment, all),
            H::StdoutAppend => {
                self.sink(e, Sink::Stdout, &all, pc);
                all
            }
            H::StderrWrite | H::StderrAppend => {
                self.sink(e, Sink::Stderr, &all, pc);
                all
            }
            _ => return Err(Denial::Incomplete),
        })
    }

    fn all<'e>(
        &mut self,
        items: impl IntoIterator<Item = &'e ResolvedExpr>,
        env: &mut Env,
        pc: &Labels,
        depth: usize,
    ) -> Result<Labels, Denial> {
        let mut labels = Labels::new();
        for item in items {
            labels.extend(self.expr(item, env, pc, depth)?.labels);
        }
        Ok(labels)
    }

    fn args(
        &mut self,
        items: &[ResolvedExpr],
        env: &mut Env,
        pc: &Labels,
        depth: usize,
    ) -> Result<Vec<Value>, Denial> {
        items
            .iter()
            .map(|item| self.expr(item, env, pc, depth))
            .collect()
    }

    fn statement(
        &mut self,
        statement: &S,
        env: &mut Env,
        pc: &Labels,
        depth: usize,
    ) -> Result<(), Denial> {
        match statement {
            S::CopyDiscard { value, .. } => {
                self.expr(value, env, pc, depth)?;
            }
            S::Let { binding, value, .. } => {
                let mut value = self.expr(value, env, pc, depth)?;
                value.labels.extend(pc);
                env.insert(binding.id.clone(), value);
            }
            S::Assign {
                binding,
                field,
                value,
                ..
            } => {
                let mut value = self.expr(value, env, pc, depth)?;
                value.labels.extend(pc);
                let slot = env.get_mut(&binding.id).ok_or(Denial::Incomplete)?;
                if field.is_some() {
                    // The other fields keep what they already carried.
                    slot.labels.extend(value.labels);
                } else {
                    *slot = value;
                }
            }
            S::While {
                condition, body, ..
            } => {
                // Repeat until labels stop growing. Each later evaluation of
                // the condition is itself controlled by the previous one.
                let mut control = pc.clone();
                loop {
                    self.spend()?;
                    let before = env.clone();
                    let test = self.expr(condition, env, &control, depth)?;
                    let next = union(&control, &test.labels);
                    self.expr(body, env, &next, depth)?;
                    merge(env, before.clone());
                    if *env == before && next == control {
                        break;
                    }
                    control = next;
                }
            }
            _ => return Err(Denial::Incomplete),
        }
        Ok(())
    }

    fn expr(
        &mut self,
        e: &ResolvedExpr,
        env: &mut Env,
        pc: &Labels,
        depth: usize,
    ) -> Result<Value, Denial> {
        self.spend()?;
        if depth > 128 {
            return Err(Denial::Incomplete);
        }
        let next = depth + 1;
        let labels = match &e.kind {
            E::Int(_)
            | E::Int32(_)
            | E::Uint32(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::Char(_)
            | E::Float32(_)
            | E::Float64(_)
            | E::Bool(_)
            | E::String(_)
            | E::BorrowedUtf8Literal(_)
            | E::ArrayU8(_)
            | E::RepeatArrayU8 { .. } => Labels::new(),
            E::FunctionReference { target } => {
                return Ok(Value {
                    labels: Labels::new(),
                    target: Some(target.as_str().to_owned()),
                })
            }
            // A view or projection carries everything its whole root carries.
            E::Place(place) | E::BorrowPlace { place, .. } => {
                let mut value = env.get(&place.root).cloned().ok_or(Denial::Incomplete)?;
                if !place.projections.is_empty() {
                    value.target = None;
                }
                return Ok(value);
            }
            E::ByteRange {
                source, start, end, ..
            } => self.all([&**source, &**start, &**end], env, pc, next)?,
            E::Unary { value, .. }
            | E::Project { base: value, .. }
            | E::Upcast { source: value } => self.expr(value, env, pc, next)?.labels,
            E::LiteralFormat { args, .. } => self.all(args, env, pc, next)?,
            E::ConstructRecord { fields, .. } | E::ConstructVariant { fields, .. } => {
                self.all(fields.iter().map(|f| &f.value), env, pc, next)?
            }
            E::Binary { op, left, right } => {
                let mut labels = self.expr(left, env, pc, next)?.labels;
                if matches!(op, BinaryOp::And | BinaryOp::Or) {
                    // The left operand decides whether the right one runs.
                    let skipped = env.clone();
                    let control = union(pc, &labels);
                    labels.extend(self.expr(right, env, &control, next)?.labels);
                    merge(env, skipped);
                } else {
                    labels.extend(self.expr(right, env, pc, next)?.labels);
                }
                labels
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let test = self.expr(condition, env, pc, next)?;
                let control = union(pc, &test.labels);
                let mut other = env.clone();
                let mut out = self.expr(then_branch, env, &control, next)?;
                out.join(self.expr(else_branch, &mut other, &control, next)?);
                merge(env, other);
                out.labels.extend(test.labels);
                return Ok(out);
            }
            E::Match {
                scrutinee, arms, ..
            } => {
                let subject = self.expr(scrutinee, env, pc, next)?.labels;
                let mut control = union(pc, &subject);
                let mut joined: Option<(Env, Value)> = None;
                for arm in arms {
                    let mut local = env.clone();
                    bind(&arm.pattern, &subject, pc, &mut local)?;
                    if let Some(guard) = &arm.guard {
                        // A false guard falls through to the following arms.
                        let test = self.expr(guard, &mut local, &control, next)?;
                        control.extend(test.labels);
                        merge(env, local.clone());
                    }
                    let value = self.expr(&arm.value, &mut local, &control, next)?;
                    match &mut joined {
                        Some((all, out)) => {
                            merge(all, local);
                            out.join(value);
                        }
                        None => joined = Some((local, value)),
                    }
                }
                let (after, mut out) = joined.ok_or(Denial::Incomplete)?;
                *env = after;
                out.labels.extend(control);
                return Ok(out);
            }
            E::Block { statements, tail } => {
                for statement in statements {
                    self.statement(statement, env, pc, next)?;
                }
                return self.expr(tail, env, pc, next);
            }
            E::Invoke { callable, args } => {
                let callable = self.expr(callable, env, pc, next)?;
                let target = callable.target.ok_or(Denial::Incomplete)?;
                let args = self.args(args, env, pc, next)?;
                let control = union(pc, &callable.labels);
                return self.call(&target, args, &control, next);
            }
            E::Call {
                callee,
                instance,
                args,
                ..
            } => {
                let args = self.args(args, env, pc, next)?;
                let id = callee.as_str();
                if let Some(instance) = instance {
                    return self.call(instance.as_str(), args, pc, next);
                }
                if self.program.functions.iter().any(|f| f.id.as_str() == id) {
                    return self.call(id, args, pc, next);
                }
                let labels: Labels = args.into_iter().flat_map(|v| v.labels).collect();
                if let Some(op) = crate::command_io_ops::by_id(id) {
                    self.host(e, op, labels, pc)?
                } else if crate::host_io_ops::by_id(id).is_some() {
                    self.host(e, H::StdoutAppend, labels, pc)?
                } else if id == crate::string_ops::FILE_READ_TEXT_ID {
                    self.host(e, H::FileRead, labels, pc)?
                } else if pure(id) {
                    labels
                } else {
                    return Err(Denial::Incomplete);
                }
            }
            E::HostCommandCall(call) => {
                let labels = self.all(&call.args, env, pc, next)?;
                self.host(e, call.operation, labels, pc)?
            }
            _ => return Err(Denial::Incomplete),
        };
        Ok(Value::of(labels))
    }
}

/// Every name a pattern introduces carries the whole scrutinee's labels.
fn bind(pattern: &P, subject: &Labels, pc: &Labels, env: &mut Env) -> Result<(), Denial> {
    let value = Value::of(union(subject, pc));
    match pattern {
        P::Variant { fields, .. } => {
            for field in fields {
                env.insert(field.binding.id.clone(), value.clone());
            }
        }
        P::Record { fields, .. } => bind_record(fields, &value, env, 0)?,
        P::Binding(binding) => {
            env.insert(binding.id.clone(), value);
        }
        P::Or(alternatives) => {
            for alternative in alternatives {
                if !matches!(alternative, P::Literal(_))
                    && !matches!(alternative, P::Variant { fields, .. } if fields.is_empty())
                {
                    return Err(Denial::Incomplete);
                }
            }
        }
        P::Wildcard | P::Literal(_) => {}
    }
    Ok(())
}

fn bind_record(
    fields: &[ResolvedRecordMatchPatternField],
    value: &Value,
    env: &mut Env,
    depth: usize,
) -> Result<(), Denial> {
    if depth > 128 {
        return Err(Denial::Incomplete);
    }
    for field in fields {
        match &field.pattern {
            F::Binding(binding) => {
                env.insert(binding.id.clone(), value.clone());
            }
            F::Wildcard => {}
            F::Record { fields, .. } => bind_record(fields, value, env, depth + 1)?,
        }
    }
    Ok(())
}
