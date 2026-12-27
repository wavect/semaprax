use std::collections::BTreeSet;
use std::path::PathBuf;

use semaprax::hir::{ResolvedExpr, ResolvedExprKind};
use semaprax::{graph, parse};

pub(super) struct Fixture {
    pub directory: PathBuf,
    pub source: PathBuf,
    pub patch: PathBuf,
    pub evidence: PathBuf,
}

impl Fixture {
    fn create(label: &str, source: &str, patch_name: &str) -> Self {
        let directory = super::temp_dir::reserve_in(&std::env::temp_dir(), label);
        let fixture = Self {
            source: directory.join("module.spx"),
            patch: directory.join(patch_name),
            evidence: directory.join("evidence.json"),
            directory,
        };
        std::fs::write(&fixture.source, source).unwrap();
        fixture
    }

    pub fn repair(label: &str, source: &str) -> Self {
        Self::create(label, source, "repair.spatch")
    }

    pub fn with_revision(label: &str, source: &str) -> (Self, String) {
        let fixture = Self::create(label, source, "change.spatch");
        let revision = graph::revision(&parse(source, &fixture.source).unwrap());
        (fixture, revision)
    }

    pub fn from_source(label: &str, source: &str, patch: &str) -> Self {
        let fixture = Self::create(label, source, "change.spatch");
        std::fs::write(&fixture.patch, patch).unwrap();
        fixture
    }

    pub fn inventory(&self) -> BTreeSet<String> {
        std::fs::read_dir(&self.directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.directory).unwrap();
    }
}

pub(super) fn first_call<'a>(
    expression: &'a ResolvedExpr,
    template: &str,
) -> Option<&'a ResolvedExpr> {
    if matches!(&expression.kind, ResolvedExprKind::Call { callee, .. } if callee.as_str() == template)
    {
        return Some(expression);
    }
    match &expression.kind {
        ResolvedExprKind::FunctionReference { .. } => None,
        ResolvedExprKind::Closure { captures, body, .. } => captures
            .iter()
            .find_map(|capture| first_call(&capture.value, template))
            .or_else(|| first_call(body, template)),
        ResolvedExprKind::Invoke { callable, args } => std::iter::once(callable.as_ref())
            .chain(args.iter())
            .find_map(|arg| first_call(arg, template)),
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. } => None,
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => first_call(source, template)
            .or_else(|| first_call(start, template))
            .or_else(|| first_call(end, template)),
        ResolvedExprKind::Call { args, .. }
        | ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => args
            .iter()
            .find_map(|argument| first_call(argument, template)),
        ResolvedExprKind::NativeRustImportCall(call) => call
            .args
            .iter()
            .find_map(|argument| first_call(argument, template)),
        ResolvedExprKind::HostCommandCall(call) => call
            .args
            .iter()
            .find_map(|argument| first_call(argument, template)),
        ResolvedExprKind::LexicalExit { value, .. } => value
            .as_deref()
            .and_then(|value| first_call(value, template)),
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Yield { request: value } => first_call(value, template),
        ResolvedExprKind::Binary { left, right, .. } => {
            first_call(left, template).or_else(|| first_call(right, template))
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => statements
            .iter()
            .find_map(|statement| first_call(statement.value(), template))
            .or_else(|| first_call(tail, template)),
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => first_call(condition, template)
            .or_else(|| first_call(then_branch, template))
            .or_else(|| first_call(else_branch, template)),
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => fields
            .iter()
            .find_map(|field| first_call(&field.value, template)),
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => first_call(scrutinee, template)
            .or_else(|| arms.iter().find_map(|arm| first_call(&arm.value, template))),
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            first_call(base, template).or_else(|| {
                fields
                    .iter()
                    .find_map(|field| first_call(&field.value, template))
            })
        }
    }
}

pub(super) fn repair_id(base_revision: &str, target: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"semaprax.diagnostic-repair-id.v1\0");
    for value in [base_revision, "SPX-S103", "function", target] {
        hasher.update((value.len() as u64).to_le_bytes());
        hasher.update(value.as_bytes());
    }
    super::report_support::sha256_text(hasher.finalize().into())
}
