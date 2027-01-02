//! Conservative preflight: every source read taints the remaining invocation.
use super::{Denial, Policy, Sink, Source};
use crate::hir::{
    ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedHostCommandOperation as H,
    ResolvedProgram, ResolvedStatement as S,
};
use std::collections::BTreeSet;

pub(super) fn check(
    program: &ResolvedProgram,
    entry: &str,
    policy: &Policy,
    revision: &str,
) -> Result<(), Denial> {
    let mut walk = Walk {
        program,
        policy,
        entry,
        revision,
        active: Vec::new(),
        budget: 50_000,
    };
    walk.function(entry, &mut BTreeSet::new(), 0)
}

struct Walk<'a> {
    program: &'a ResolvedProgram,
    policy: &'a Policy,
    entry: &'a str,
    revision: &'a str,
    active: Vec<String>,
    budget: usize,
}

impl Walk<'_> {
    fn spend(&mut self) -> Result<(), Denial> {
        self.budget = self.budget.checked_sub(1).ok_or(Denial::Incomplete)?;
        Ok(())
    }

    fn function(
        &mut self,
        id: &str,
        labels: &mut BTreeSet<Source>,
        depth: usize,
    ) -> Result<(), Denial> {
        self.spend()?;
        if self.active.len() >= 32 || self.active.iter().any(|seen| seen == id) {
            return Err(Denial::Incomplete);
        }
        let found: Vec<&ResolvedFunction> = self
            .program
            .functions
            .iter()
            .filter(|f| f.id.as_str() == id)
            .chain(
                self.program
                    .function_instances
                    .iter()
                    .filter(|f| f.id.as_str() == id)
                    .map(|f| &f.function),
            )
            .collect();
        if found.len() != 1 {
            return Err(Denial::Incomplete);
        }
        let f = found[0];
        self.active.push(id.to_owned());
        let result = (|| {
            for clause in &f.requires {
                self.expr(clause, labels, depth)?;
            }
            self.expr(&f.body, labels, depth)?;
            for clause in &f.ensures {
                self.expr(clause, labels, depth)?;
            }
            Ok(())
        })();
        self.active.pop();
        result
    }

    fn sink(&self, labels: &BTreeSet<Source>, sink: Sink) -> Result<(), Denial> {
        self.policy
            .check_sink(labels, sink, self.entry, self.revision)
    }

    fn host(&self, op: H, labels: &mut BTreeSet<Source>) -> Result<(), Denial> {
        match op {
            H::ArgsLen | H::ArgUtf8 => {
                labels.insert(Source::Args);
            }
            H::StdinRead | H::StdinStreamOpen | H::StdinStreamNext => {
                labels.insert(Source::Stdin);
            }
            H::FileRead | H::FileStat | H::FileList | H::FileListChecked => {
                labels.insert(Source::File);
            }
            H::EnvLen | H::EnvNameUtf8 | H::EnvValueUtf8 => {
                labels.insert(Source::Environment);
            }
            H::NetRecv | H::NetWait => {
                labels.insert(Source::Network);
            }
            H::StdoutAppend => self.sink(labels, Sink::Stdout)?,
            H::StderrWrite | H::StderrAppend => self.sink(labels, Sink::Stderr)?,
            H::FileWriteNew
            | H::FileWriteAtomic
            | H::FileWriteAtomicChecked
            | H::FileCreateDir
            | H::FileRemove => self.sink(labels, Sink::File)?,
            H::NetSend | H::NetListen | H::NetClose | H::NetCloseListener => {
                self.sink(labels, Sink::Network)?
            }
            H::NetConnect | H::NetTlsConnect | H::NetAccept | H::NetTlsAccept => {
                self.sink(labels, Sink::Network)?;
                labels.insert(Source::Network);
            }
            H::NetStreamStdout => {
                labels.insert(Source::Network);
                self.sink(labels, Sink::Stdout)?;
            }
            H::HttpsGet | H::HttpsPost | H::HttpsGetRedirect | H::HttpsGetPublic => {
                self.sink(labels, Sink::Network)?;
                labels.insert(Source::Network);
            }

            H::ProcessRun
            | H::ProcessRunChecked
            | H::ClockRead
            | H::HostRandomBytes
            | H::HostUuidV4 => return Err(Denial::Incomplete),
        }
        Ok(())
    }

    fn expr(
        &mut self,
        e: &ResolvedExpr,
        labels: &mut BTreeSet<Source>,
        depth: usize,
    ) -> Result<(), Denial> {
        self.spend()?;
        if depth > 128 {
            return Err(Denial::Incomplete);
        }
        let next = depth + 1;
        match &e.kind {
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
            | E::RepeatArrayU8 { .. }
            | E::Place(_)
            | E::BorrowPlace { .. }
            | E::FunctionReference { .. } => {}
            E::ByteRange {
                source, start, end, ..
            } => {
                self.expr(source, labels, next)?;
                self.expr(start, labels, next)?;
                self.expr(end, labels, next)?;
            }
            E::Unary { value, .. }
            | E::Project { base: value, .. }
            | E::Upcast { source: value } => self.expr(value, labels, next)?,
            // Either lazy path may run. The right-hand path starts with
            // the left-hand labels and can only add to that set.
            E::Binary { left, right, .. } => {
                self.expr(left, labels, next)?;
                self.expr(right, labels, next)?;
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expr(condition, labels, next)?;
                let mut other = labels.clone();
                self.expr(then_branch, labels, next)?;
                self.expr(else_branch, &mut other, next)?;
                labels.extend(other);
            }
            E::Block { statements, tail }
            | E::VecConstructor {
                statements, tail, ..
            } => {
                for statement in statements {
                    match statement {
                        S::CopyDiscard { value, .. }
                        | S::Let { value, .. }
                        | S::Assign { value, .. } => self.expr(value, labels, next)?,
                        _ => return Err(Denial::Incomplete),
                    }
                }
                self.expr(tail, labels, next)?;
            }
            E::Call {
                callee,
                instance,
                args,
                ..
            } => {
                for arg in args {
                    self.expr(arg, labels, next)?;
                }
                let id = callee.as_str();
                if let Some(instance) = instance {
                    self.function(instance.as_str(), labels, next)?;
                } else if self.program.functions.iter().any(|f| f.id.as_str() == id) {
                    self.function(id, labels, next)?;
                } else if let Some(op) = crate::command_io_ops::by_id(id) {
                    self.host(op, labels)?;
                } else if crate::host_io_ops::by_id(id).is_some() {
                    self.sink(labels, Sink::Stdout)?;
                } else if matches!(
                    id,
                    crate::string_ops::FILE_READ_TEXT_ID | crate::string_ops::FILE_STATUS_ID
                ) {
                    labels.insert(Source::File);
                } else if crate::byte_ops::by_id(id).is_none()
                    && crate::string_ops::by_id(id).is_none()
                {
                    return Err(Denial::Incomplete);
                }
            }
            E::Invoke { callable, args } => {
                let E::FunctionReference { target } = &callable.kind else {
                    return Err(Denial::Incomplete);
                };
                for arg in args {
                    self.expr(arg, labels, next)?;
                }
                self.function(target.as_str(), labels, next)?;
            }
            E::HostCommandCall(call) => {
                for arg in &call.args {
                    self.expr(arg, labels, next)?;
                }
                self.host(call.operation, labels)?;
            }
            E::LiteralFormat { args, .. } => {
                for arg in args {
                    self.expr(arg, labels, next)?;
                }
            }
            _ => return Err(Denial::Incomplete),
        }
        Ok(())
    }
}
