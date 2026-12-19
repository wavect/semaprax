//! Straight-line checked-summary composition draft for LAW-06.
//!
//! All proof state is derived from retained HIR in one invocation. The
//! dependency plan and every callee's postconditions are checked before any
//! summary is consumed; caller preconditions are proved in evaluation order,
//! with only earlier summaries in each query.

use std::collections::{BTreeMap, BTreeSet};

use crate::assurance_manifest::obligation::{obligation_id, ObligationKind};
use crate::assurance_manifest::smt_discharge::{
    self as smt, DischargeOutcome, Provisioning, RunLimits,
};
use crate::ast::{BinaryOp, Expr, ExprKind, Function, Param, ParamMode, Span, Type};
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedType, ValueId};
use crate::project::ProjectRevision;

use super::{
    collect, functions, inline::inline_subject, plan, prove::ProvedClause, CallOccurrence, Plan,
    Refusal,
};

pub(super) const GUARD_DEPTH: usize = 2;
pub(super) const GUARD_CALLS: usize = 16;
pub(super) const GUARD_QUERY_BYTES: usize = 262144;

type Scope = BTreeMap<ValueId, Expr>;
fn node(kind: ExprKind) -> Expr {
    Expr {
        kind,
        span: Span::default(),
    }
}
fn var(name: &str) -> Expr {
    node(ExprKind::Var(name.to_owned()))
}
fn unsupported(id: &str) -> Refusal {
    Refusal::UnsupportedExpr { owner: id.into() }
}

fn ast_type(ty: &ResolvedType) -> Result<Type, Refusal> {
    Ok(match ty {
        ResolvedType::I64 => Type::I64,
        ResolvedType::I32 => Type::I32,
        ResolvedType::U8 => Type::U8,
        ResolvedType::Usize => Type::Usize,
        ResolvedType::Bool => Type::Bool,
        _ => {
            return Err(Refusal::NonScalar {
                id: "summary result".into(),
            })
        }
    })
}

#[derive(Clone)]
struct Frame {
    path: Vec<(Expr, bool)>,
    edges: Vec<(String, bool)>,
    callee: ResolvedFunction,
    args: Vec<Expr>,
    output: String,
    expression_id: String,
}

struct Symbolic<'a> {
    guarded: bool,
    path: Vec<(Expr, bool)>,
    edges: Vec<(String, bool)>,
    functions: BTreeMap<String, &'a ResolvedFunction>,
    reserved: BTreeSet<String>,
    frames: Vec<Frame>,
}

// Build a lazy implication as nested conditionals. Even evaluating an
// inner guard can fail, so testing a conjunction eagerly would be unsound.
fn under(path: &[(Expr, bool)], fact: Expr) -> Expr {
    path.iter().rev().fold(fact, |fact, (test, positive)| {
        let skip = node(ExprKind::Bool(true));
        let (yes, no) = if *positive {
            (fact, skip)
        } else {
            (skip, fact)
        };
        node(ExprKind::If {
            condition: Box::new(test.clone()),
            then_branch: Box::new(yes),
            else_branch: Box::new(no),
        })
    })
}

impl Symbolic<'_> {
    fn branch(
        &mut self,
        branch_id: &str,
        test: &Expr,
        positive: bool,
        expr: &ResolvedExpr,
        scope: &Scope,
        owner: &str,
    ) -> Result<Expr, Refusal> {
        if self.path.len() >= GUARD_DEPTH {
            return Err(Refusal::Capacity);
        }
        self.edges.push((branch_id.into(), positive));
        self.path.push((test.clone(), positive));
        let answer = self.expression(expr, scope, owner);
        self.path.pop();
        self.edges.pop();
        answer
    }

    fn expression(
        &mut self,
        expr: &ResolvedExpr,
        scope: &Scope,
        owner: &str,
    ) -> Result<Expr, Refusal> {
        let kind = match &expr.kind {
            ResolvedExprKind::Int(v) => ExprKind::Int(*v),
            ResolvedExprKind::Int32(v) => ExprKind::Int32(*v),
            ResolvedExprKind::Uint8(v) => ExprKind::Uint8(*v),
            ResolvedExprKind::Usize(v) => ExprKind::Usize(*v),
            ResolvedExprKind::Bool(v) => ExprKind::Bool(*v),
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                return scope
                    .get(&place.root)
                    .cloned()
                    .ok_or_else(|| unsupported(owner))
            }
            ResolvedExprKind::Unary { op, value } => ExprKind::Unary {
                op: *op,
                value: Box::new(self.expression(value, scope, owner)?),
            },
            ResolvedExprKind::Block { statements, tail } if statements.is_empty() => {
                return self.expression(tail, scope, owner)
            }
            ResolvedExprKind::Binary { op, left, right } => {
                let lazy = matches!(op, BinaryOp::And | BinaryOp::Or);
                if lazy && !self.guarded {
                    return Err(Refusal::LazySummary {
                        owner: owner.into(),
                    });
                }
                let left = self.expression(left, scope, owner)?;
                let right = if lazy {
                    self.branch(
                        expr.id.as_str(),
                        &left,
                        *op == BinaryOp::And,
                        right,
                        scope,
                        owner,
                    )?
                } else {
                    self.expression(right, scope, owner)?
                };
                ExprKind::Binary {
                    op: *op,
                    left: Box::new(left),
                    right: Box::new(right),
                }
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } if self.guarded => {
                let condition = self.expression(condition, scope, owner)?;
                let yes = self.branch(
                    expr.id.as_str(),
                    &condition,
                    true,
                    then_branch,
                    scope,
                    owner,
                )?;
                let no = self.branch(
                    expr.id.as_str(),
                    &condition,
                    false,
                    else_branch,
                    scope,
                    owner,
                )?;
                ExprKind::If {
                    condition: Box::new(condition),
                    then_branch: Box::new(yes),
                    else_branch: Box::new(no),
                }
            }
            ResolvedExprKind::Call {
                callee,
                type_arguments,
                instance,
                args,
            } if type_arguments.is_empty() && instance.is_none() => {
                let id = callee.as_str();
                let callee = self
                    .functions
                    .get(id)
                    .ok_or_else(|| Refusal::Missing { id: id.into() })?;
                let callee = (*callee).clone();
                if callee.params.len() != args.len() {
                    return Err(unsupported(id));
                }
                let args = args
                    .iter()
                    .map(|arg| self.expression(arg, scope, owner))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut index = self.frames.len();
                let output = loop {
                    let candidate = format!("spx_summary_output_{index}");
                    if self.reserved.insert(candidate.clone()) {
                        break candidate;
                    }
                    index += 1;
                };
                if self.guarded && self.frames.len() >= GUARD_CALLS {
                    return Err(Refusal::Capacity);
                }
                self.frames.push(Frame {
                    path: self.path.clone(),
                    edges: self.edges.clone(),
                    callee,
                    args,
                    output: output.clone(),
                    expression_id: expr.id.as_str().to_owned(),
                });
                return Ok(var(&output));
            }
            ResolvedExprKind::If { .. } => {
                return Err(Refusal::BranchingSummary {
                    owner: owner.into(),
                })
            }
            _ => return Err(unsupported(owner)),
        };
        Ok(node(kind))
    }
}

fn instantiate(expr: &ResolvedExpr, scope: &Scope, owner: &str) -> Result<Expr, Refusal> {
    let kind = match &expr.kind {
        ResolvedExprKind::Int(v) => ExprKind::Int(*v),
        ResolvedExprKind::Int32(v) => ExprKind::Int32(*v),
        ResolvedExprKind::Uint8(v) => ExprKind::Uint8(*v),
        ResolvedExprKind::Usize(v) => ExprKind::Usize(*v),
        ResolvedExprKind::Bool(v) => ExprKind::Bool(*v),
        ResolvedExprKind::Place(place) if place.projections.is_empty() => {
            return scope
                .get(&place.root)
                .cloned()
                .ok_or_else(|| unsupported(owner))
        }
        ResolvedExprKind::Unary { op, value } => ExprKind::Unary {
            op: *op,
            value: Box::new(instantiate(value, scope, owner)?),
        },
        ResolvedExprKind::Binary { op, left, right } => ExprKind::Binary {
            op: *op,
            left: Box::new(instantiate(left, scope, owner)?),
            right: Box::new(instantiate(right, scope, owner)?),
        },
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => ExprKind::If {
            condition: Box::new(instantiate(condition, scope, owner)?),
            then_branch: Box::new(instantiate(then_branch, scope, owner)?),
            else_branch: Box::new(instantiate(else_branch, scope, owner)?),
        },
        _ => return Err(unsupported(owner)),
    };
    Ok(node(kind))
}

#[derive(Clone, Debug)]
pub struct ModularProof {
    pub plan: Plan,
    pub checked_callee_clauses: Vec<ProvedClause>,
    pub caller_precondition_obligation_ids: Vec<String>,
    pub caller_precondition_scripts: Vec<String>,
    pub caller_postcondition_obligation_ids: Vec<String>,
    pub caller_postcondition_scripts: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ModularFailure {
    Refused(Refusal),
    CalleeProof(String),
    Precondition { callee: String, reason: String },
    Postcondition { reason: String },
}

pub(super) struct Query {
    pub function: Function,
    pub index: usize,
    pub obligation_id: String,
    pub declaration_id: String,
    pub summary_digest: String,
}

pub(super) struct Prepared {
    pub paths: Vec<serde_json::Value>,
    pub plan: Plan,
    pub callees: Vec<Query>,
    pub preconditions: Vec<Query>,
    pub caller: Vec<Query>,
}

fn boolean_subject(
    template: &Function,
    params: &[Param],
    assumptions: &[Expr],
    predicate: Expr,
) -> Function {
    let mut subject = template.clone();
    subject.params = params.to_vec();
    subject.return_type = Type::Bool;
    subject.requires = assumptions.to_vec();
    subject.body = predicate;
    subject.ensures = vec![var("result")];
    subject
}

/// Admission and query preparation have no solver/process authority. Query
/// order is the proof order: dependencies, staged call checks, then caller.
/// A consumer must stop at the first non-proof and must not use later
/// summaries to justify an earlier precondition.
pub(super) fn prepare(revision: &ProjectRevision, target: &str) -> Result<Prepared, Refusal> {
    prepare_profile(revision, target, false)
}

pub(super) fn prepare_profile(
    revision: &ProjectRevision,
    target: &str,
    guarded: bool,
) -> Result<Prepared, Refusal> {
    let mut plan = plan(revision, target)?;
    if guarded {
        plan.profile = "semaprax.modular-scalar-guarded.v1";
    }
    let target_fn = functions(revision)
        .get(target)
        .copied()
        .ok_or_else(|| Refusal::Missing { id: target.into() })?
        .clone();
    let mut template = None;
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let parsed =
            crate::parse(source.source(), source.path()).map_err(|_| Refusal::MissingSource {
                id: source.path().into(),
            })?;
        for function in &parsed.functions {
            if function.stable_id == target && template.replace(function.clone()).is_some() {
                return Err(Refusal::MissingSource { id: target.into() });
            }
        }
    }
    let mut template = template.ok_or_else(|| Refusal::MissingSource { id: target.into() })?;
    if template.ensures.is_empty() || template.params.len() != target_fn.params.len() {
        return Err(unsupported(target));
    }
    for contract in target_fn.requires.iter().chain(&target_fn.ensures) {
        let mut calls = Vec::<CallOccurrence>::new();
        collect(contract, target, &mut calls)?;
        if !calls.is_empty() {
            return Err(unsupported(target));
        }
    }
    let mut scope = Scope::new();
    let mut reserved = BTreeSet::new();
    reserved.insert("result".into());
    for (source_param, resolved_param) in template.params.iter().zip(&target_fn.params) {
        reserved.insert(source_param.name.clone());
        scope.insert(resolved_param.id.clone(), var(&source_param.name));
    }
    let mut symbolic = Symbolic {
        guarded,
        path: Vec::new(),
        edges: Vec::new(),
        functions: functions(revision),
        reserved,
        frames: Vec::new(),
    };
    let body = symbolic.expression(&target_fn.body, &scope, target)?;
    let frames = symbolic.frames;
    if frames.is_empty() {
        return Err(unsupported(target));
    }

    let mut callees = Vec::new();
    for summary in plan
        .summaries
        .iter()
        .take(plan.summaries.len().saturating_sub(1))
    {
        let function = inline_subject(revision, &summary.declaration_id)?;
        if function.ensures.is_empty() {
            return Err(unsupported(&summary.declaration_id));
        }
        for index in 0..function.ensures.len() {
            callees.push(Query {
                function: function.clone(),
                index,
                obligation_id: smt::postcondition_obligation_id(&summary.declaration_id, index),
                declaration_id: summary.declaration_id.clone(),
                summary_digest: summary.digest.clone(),
            });
        }
    }
    let mut params = template.params.clone();
    for frame in &frames {
        params.push(Param {
            name: frame.output.clone(),
            mode: ParamMode::Value,
            ty: ast_type(&frame.callee.return_type)?,
            span: Span::default(),
        });
    }
    let mut assumptions = template.requires.clone();
    let mut paths = Vec::new();
    let mut preconditions = Vec::new();
    for frame in &frames {
        let id = frame.callee.id.as_str();
        let first = preconditions.len();
        // An argument or precondition query must establish that evaluating
        // the guard is defined before any guarded postcondition is assumed.
        if !frame.path.is_empty() && frame.args.is_empty() && frame.callee.requires.is_empty() {
            return Err(unsupported(id));
        }
        let mut call_scope = Scope::new();
        for (arg_index, (formal, actual)) in frame.callee.params.iter().zip(&frame.args).enumerate()
        {
            call_scope.insert(formal.id.clone(), actual.clone());
            let tautology = node(ExprKind::Binary {
                op: BinaryOp::Eq,
                left: Box::new(actual.clone()),
                right: Box::new(actual.clone()),
            });
            preconditions.push(Query {
                function: boolean_subject(
                    &template,
                    &params,
                    &assumptions,
                    under(&frame.path, tautology),
                ),
                index: 0,
                obligation_id: obligation_id(
                    ObligationKind::Precondition,
                    target,
                    &format!("call:{}:arg:{arg_index}", frame.expression_id),
                ),
                declaration_id: id.into(),
                summary_digest: String::new(),
            });
        }
        for (require_index, require) in frame.callee.requires.iter().enumerate() {
            let instantiated = under(&frame.path, instantiate(require, &call_scope, id)?);
            preconditions.push(Query {
                function: boolean_subject(&template, &params, &assumptions, instantiated.clone()),
                index: 0,
                obligation_id: obligation_id(
                    ObligationKind::Precondition,
                    target,
                    &format!("call:{}:requires:{require_index}", frame.expression_id),
                ),
                declaration_id: id.into(),
                summary_digest: String::new(),
            });
            assumptions.push(instantiated);
        }
        if guarded {
            let occurrence = paths.len();
            paths.push(serde_json::json!({
                "path_id": format!("{target}/call/{occurrence}"),
                "expression":frame.expression_id,"occurrence":occurrence,"callee":id,
                "guards":frame.edges,
                "obligations":preconditions[first..].iter().map(|q|&q.obligation_id).collect::<Vec<_>>(),
            }));
        }
        call_scope.insert(frame.callee.result_id.clone(), var(&frame.output));
        for ensure in &frame.callee.ensures {
            assumptions.push(under(&frame.path, instantiate(ensure, &call_scope, id)?));
        }
    }
    template.params = params;
    template.requires = assumptions;
    template.body = body;
    let caller_digest = plan
        .summaries
        .last()
        .map(|row| row.digest.clone())
        .unwrap_or_default();
    let caller = (0..template.ensures.len())
        .map(|index| Query {
            function: template.clone(),
            index,
            obligation_id: smt::postcondition_obligation_id(target, index),
            declaration_id: target.into(),
            summary_digest: caller_digest.clone(),
        })
        .collect();
    Ok(Prepared {
        paths,
        plan,
        callees,
        preconditions,
        caller,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum QueryKind {
    Callee,
    Precondition,
    Caller,
}

/// Execute an already prepared dependency-ordered query inventory. The cache
/// path and uncached path share this exact acceptance loop.
pub(super) fn prove_prepared<F>(
    prepared: Prepared,
    mut discharge: F,
) -> Result<ModularProof, ModularFailure>
where
    F: FnMut(QueryKind, &Query) -> Result<DischargeOutcome, String>,
{
    let mut checked_callee_clauses = Vec::new();
    for query in &prepared.callees {
        match discharge(QueryKind::Callee, query).map_err(ModularFailure::CalleeProof)? {
            DischargeOutcome::Proved {
                script_digest,
                solver_identity,
                solver_version,
            } => {
                checked_callee_clauses.push(ProvedClause {
                    declaration_id: query.declaration_id.clone(),
                    obligation_id: query.obligation_id.clone(),
                    summary_digest: query.summary_digest.clone(),
                    ensures_index: query.index,
                    script_digest,
                    solver_identity,
                    solver_version,
                });
            }
            DischargeOutcome::Refuted { .. } => {
                return Err(ModularFailure::CalleeProof("callee refuted".into()))
            }
            DischargeOutcome::Inconclusive { reason } => {
                return Err(ModularFailure::CalleeProof(reason))
            }
        }
    }
    let mut precondition_obligation_ids = Vec::new();
    let mut precondition_scripts = Vec::new();
    for query in &prepared.preconditions {
        let explain = |reason: String| {
            if let Some(path) = prepared.paths.iter().find(|p| {
                p["obligations"]
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == &query.obligation_id))
            }) {
                format!("{} {} {reason}", path["path_id"], query.obligation_id)
            } else {
                reason
            }
        };
        match discharge(QueryKind::Precondition, query).map_err(|reason| {
            ModularFailure::Precondition {
                callee: query.declaration_id.clone(),
                reason: explain(reason),
            }
        })? {
            DischargeOutcome::Proved { script_digest, .. } => {
                precondition_obligation_ids.push(query.obligation_id.clone());
                precondition_scripts.push(script_digest)
            }
            DischargeOutcome::Refuted { .. } => {
                return Err(ModularFailure::Precondition {
                    callee: query.declaration_id.clone(),
                    reason: explain(
                        "abstract counterexample; no real caller witness established".into(),
                    ),
                })
            }
            DischargeOutcome::Inconclusive { reason } => {
                return Err(ModularFailure::Precondition {
                    callee: query.declaration_id.clone(),
                    reason: explain(reason),
                })
            }
        }
    }
    let mut caller_postcondition_obligation_ids = Vec::new();
    let mut caller_postcondition_scripts = Vec::new();
    for query in &prepared.caller {
        match discharge(QueryKind::Caller, query)
            .map_err(|reason| ModularFailure::Postcondition { reason })?
        {
            DischargeOutcome::Proved { script_digest, .. } => {
                caller_postcondition_obligation_ids.push(query.obligation_id.clone());
                caller_postcondition_scripts.push(script_digest)
            }
            DischargeOutcome::Refuted { .. } => {
                return Err(ModularFailure::Postcondition {
                    reason: "abstract counterexample; summary may be too weak".into(),
                })
            }
            DischargeOutcome::Inconclusive { reason } => {
                return Err(ModularFailure::Postcondition { reason })
            }
        }
    }
    Ok(ModularProof {
        plan: prepared.plan,
        checked_callee_clauses,
        caller_precondition_obligation_ids: precondition_obligation_ids,
        caller_precondition_scripts: precondition_scripts,
        caller_postcondition_obligation_ids,
        caller_postcondition_scripts,
    })
}

pub(super) fn prove_with<F>(
    revision: &ProjectRevision,
    target: &str,
    mut discharge: F,
) -> Result<ModularProof, ModularFailure>
where
    F: FnMut(&Function, usize) -> Result<DischargeOutcome, String>,
{
    let prepared = prepare(revision, target).map_err(ModularFailure::Refused)?;
    prove_prepared(prepared, |_, query| discharge(&query.function, query.index))
}

/// Prove a straight-line caller using exact, separately checked callee
/// summaries and the explicit Z3 path. The installed Project route uses the
/// same prepared queries through its registered process provider.
pub fn prove_straight_line(
    revision: &ProjectRevision,
    target: &str,
    provisioning: Option<&Provisioning>,
    limits: &RunLimits,
) -> Result<ModularProof, ModularFailure> {
    prove_with(revision, target, |function, index| {
        Ok(smt::discharge_postcondition(
            function,
            index,
            provisioning,
            limits,
        ))
    })
}

impl Prepared {
    /// Count all rendered obligation scripts before a guarded proof starts.
    pub(super) fn guard_inventory(&self, timeout_ms: u64) -> Result<serde_json::Value, Refusal> {
        let mut bytes = 0usize;
        let mut queries = 0;
        for q in self
            .callees
            .iter()
            .chain(&self.preconditions)
            .chain(&self.caller)
        {
            let encoding =
                smt::translate_function(&q.function).map_err(|_| unsupported(&q.declaration_id))?;
            if q.index >= encoding.ensures.len() {
                return Err(unsupported(&q.declaration_id));
            }
            bytes = bytes.saturating_add(
                smt::render_postcondition_script(&encoding, q.index, timeout_ms).len(),
            );
            if bytes > GUARD_QUERY_BYTES {
                return Err(Refusal::Capacity);
            }
            queries += 1;
        }
        Ok(
            serde_json::json!({"paths":self.paths,"queries":queries,"query_bytes":bytes,
            "max_depth":GUARD_DEPTH,"max_calls":GUARD_CALLS,"max_query_bytes":GUARD_QUERY_BYTES}),
        )
    }
}
