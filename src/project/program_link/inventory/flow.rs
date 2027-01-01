//! Bounded flow of callable values over checked HIR.
//!
//! Every alternative owns a whole environment, so two uses of one binding
//! stay correlated. Nothing here is inferred from a compatible signature: a
//! value that the analysis cannot follow is an explicit unknown.
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::{exhausted, intrinsic, refusal, Error};
use crate::ast::LexicalExitKind;
use crate::hir::{
    self, DeclarationId, FunctionInstanceId, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedFunctionInstance, ResolvedProgram, ResolvedStatement, ResolvedType, ValueId,
};

const MAX_EVENTS: usize = 131_072;
/// Alternatives of one value, one block or one argument vector.
const MAX_ALTERNATIVES: usize = 256;
const MAX_DEPTH: usize = 128;

pub(super) type Environment = BTreeMap<ValueId, Flow>;
type Shared = Rc<Environment>;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Target {
    Function(String),
    Closure(String),
    Unknown(&'static str),
}

/// A call whose result carried the value, in joined source coordinates.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Producer {
    pub(super) callee: String,
    pub(super) instance: Option<String>,
    pub(super) line: usize,
    pub(super) column: usize,
}

// `target` stays first: `join` counts distinct targets in sorted order.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Flow {
    pub(super) target: Target,
    /// Another target was available where this one was selected.
    pub(super) possible: bool,
    /// Innermost call first.
    pub(super) producers: Vec<Producer>,
}

impl Flow {
    fn direct(target: Target) -> Self {
        Self {
            target,
            possible: false,
            producers: Vec::new(),
        }
    }

    pub(super) fn unknown(reason: &'static str) -> Self {
        Self::direct(Target::Unknown(reason))
    }

    pub(super) fn resolution(&self) -> &'static str {
        match self.target {
            Target::Unknown(_) => "unknown",
            _ if self.possible => "possible",
            _ => "exact",
        }
    }
}

pub(super) fn callable(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Function { .. })
}

/// Merge the outcomes of one selection.
fn join(mut flows: Vec<Flow>) -> Result<Vec<Flow>, Error> {
    flows.sort();
    flows.dedup();
    if flows
        .windows(2)
        .any(|pair| pair[0].target != pair[1].target)
    {
        for flow in &mut flows {
            flow.possible = true;
        }
        flows.sort();
        flows.dedup();
    }
    if flows.len() > MAX_ALTERNATIVES {
        return Err(exhausted());
    }
    Ok(flows)
}

pub(super) struct Analysis<'a> {
    functions: BTreeMap<&'a str, &'a ResolvedFunction>,
    instances: BTreeMap<&'a str, &'a ResolvedFunctionInstance>,
    closures: BTreeMap<String, &'a ResolvedExpr>,
    returns: BTreeMap<(String, Shared), Vec<Flow>>,
    events: usize,
}

impl<'a> Analysis<'a> {
    pub(super) fn new(program: &'a ResolvedProgram) -> Result<Self, Error> {
        let functions: BTreeMap<_, _> = program
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect();
        let instances: BTreeMap<_, _> = program
            .function_instances
            .iter()
            .map(|instance| (instance.id.as_str(), instance))
            .collect();
        let sites = hir::closure::inventory(program);
        let count = sites.len();
        let closures: BTreeMap<_, _> = sites
            .into_iter()
            .map(|site| (hir::closure::identity_text(&site.id), site))
            .collect();
        let forged = program.function_instances.iter().any(|instance| {
            instance.function.id != instance.template
                || FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
                    != instance.id
        });
        if forged
            || functions.len() != program.functions.len()
            || instances.len() != program.function_instances.len()
            || closures.len() != count
            || instances.keys().any(|id| functions.contains_key(id))
            || closures.keys().any(|id| {
                functions.contains_key(id.as_str()) || instances.contains_key(id.as_str())
            })
        {
            return Err(refusal());
        }
        Ok(Self {
            functions,
            instances,
            closures,
            returns: BTreeMap::new(),
            events: 0,
        })
    }

    pub(super) fn instance(&self, id: &str) -> Option<&'a ResolvedFunctionInstance> {
        self.instances.get(id).copied()
    }

    /// The expressions that run when `id` is called.
    pub(super) fn roots(&self, id: &str) -> Result<Vec<&'a ResolvedExpr>, Error> {
        if let Some(site) = self.closures.get(id).copied() {
            let ResolvedExprKind::Closure { body, .. } = &site.kind else {
                return Err(refusal());
            };
            return Ok(vec![&**body]);
        }
        let function = match self.instances.get(id) {
            Some(instance) => &instance.function,
            None => self.functions.get(id).copied().ok_or_else(refusal)?,
        };
        Ok(function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .collect())
    }

    /// The checked body of a direct call. `None` is a compiler operation.
    pub(super) fn callee(
        &self,
        callee: &DeclarationId,
        instance: Option<&FunctionInstanceId>,
    ) -> Result<Option<(&'a str, &'a ResolvedFunction)>, Error> {
        if let Some(id) = instance {
            let found = self.instance(id.as_str()).ok_or_else(refusal)?;
            if found.template != *callee {
                return Err(refusal());
            }
            return Ok(Some((found.id.as_str(), &found.function)));
        }
        match self.functions.get(callee.as_str()).copied() {
            Some(function) => Ok(Some((function.id.as_str(), function))),
            None if intrinsic(callee.as_str()) => Ok(None),
            None => Err(refusal()),
        }
    }

    fn charge(&mut self, depth: usize) -> Result<(), Error> {
        self.events += 1;
        if self.events > MAX_EVENTS || depth > MAX_DEPTH {
            return Err(exhausted());
        }
        Ok(())
    }

    fn fits(&self, flow: &Flow, ty: &ResolvedType) -> bool {
        match &flow.target {
            Target::Function(id) => {
                self.functions
                    .get(id.as_str())
                    .and_then(|function| hir::function_value::signature(function))
                    .as_ref()
                    == Some(ty)
            }
            Target::Closure(id) => self.closures.get(id).is_some_and(|site| site.ty == *ty),
            Target::Unknown(_) => true,
        }
    }

    /// Every target `expr` may evaluate to. Empty when it does not complete.
    pub(super) fn value(
        &mut self,
        expr: &'a ResolvedExpr,
        env: &Shared,
        depth: usize,
    ) -> Result<Vec<Flow>, Error> {
        self.charge(depth)?;
        let flows = match &expr.kind {
            ResolvedExprKind::FunctionReference { target } => {
                vec![Flow::direct(Target::Function(target.as_str().to_owned()))]
            }
            ResolvedExprKind::Closure { .. } => {
                vec![Flow::direct(Target::Closure(hir::closure::identity_text(
                    &expr.id,
                )))]
            }
            ResolvedExprKind::Place(place) if place.projections.is_empty() => vec![env
                .get(&place.root)
                .cloned()
                .unwrap_or_else(|| Flow::unknown("untracked_binding"))],
            ResolvedExprKind::Block { statements, tail } => {
                let scopes = self.block(statements, env, depth + 1)?;
                let mut flows = Vec::new();
                for env in &scopes[statements.len()] {
                    flows.extend(self.value(tail, env, depth + 1)?);
                }
                flows
            }
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let mut flows = self.value(then_branch, env, depth + 1)?;
                flows.extend(self.value(else_branch, env, depth + 1)?);
                flows
            }
            ResolvedExprKind::Match { arms, .. } => {
                let mut flows = Vec::new();
                for arm in arms {
                    flows.extend(self.value(&arm.value, env, depth + 1)?);
                }
                flows
            }
            ResolvedExprKind::LexicalExit { .. } => Vec::new(),
            ResolvedExprKind::Call {
                callee,
                instance,
                args,
                ..
            } => match self.callee(callee, instance.as_ref())? {
                None => vec![Flow::unknown("compiler_operation_result")],
                Some((id, function)) => {
                    if function.return_type != expr.ty {
                        return Err(refusal());
                    }
                    let producer = Producer {
                        callee: callee.as_str().to_owned(),
                        instance: instance.as_ref().map(|id| id.as_str().to_owned()),
                        line: expr.span.line,
                        column: expr.span.column,
                    };
                    let mut flows = Vec::new();
                    for next in self.arguments(function, args, env, depth + 1)? {
                        for mut flow in self.returned(id, function, next, depth + 1)? {
                            flow.producers.push(producer.clone());
                            flows.push(flow);
                        }
                    }
                    flows
                }
            },
            _ => vec![Flow::unknown("unsupported_expression")],
        };
        if flows.iter().any(|flow| !self.fits(flow, &expr.ty)) {
            return Err(refusal());
        }
        join(flows)
    }

    /// The targets a function returns, through its tail or an early `return`.
    fn returned(
        &mut self,
        id: &str,
        function: &'a ResolvedFunction,
        env: Shared,
        depth: usize,
    ) -> Result<Vec<Flow>, Error> {
        let key = (id.to_owned(), env.clone());
        if let Some(known) = self.returns.get(&key) {
            return Ok(known.clone());
        }
        let mut flows = self.value(&function.body, &env, depth)?;
        for (expr, env) in self.scan([&function.body], &env, depth)? {
            if let ResolvedExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(value),
                ..
            } = &expr.kind
            {
                flows.extend(self.value(value, &env, depth + 1)?);
            }
        }
        let flows = join(flows)?;
        self.returns.insert(key, flows.clone());
        Ok(flows)
    }

    /// The callback environments a call may pass. Each is one whole vector.
    pub(super) fn arguments(
        &mut self,
        function: &'a ResolvedFunction,
        args: &'a [ResolvedExpr],
        env: &Shared,
        depth: usize,
    ) -> Result<Vec<Shared>, Error> {
        if function.params.len() != args.len() {
            return Err(refusal());
        }
        let mut vectors = vec![Environment::new()];
        for (param, arg) in function.params.iter().zip(args) {
            if !callable(&param.ty) {
                continue;
            }
            if arg.ty != param.ty {
                return Err(refusal());
            }
            let flows = self.value(arg, env, depth)?;
            if vectors.len() * flows.len() > MAX_ALTERNATIVES {
                return Err(exhausted());
            }
            vectors = vectors
                .iter()
                .flat_map(|vector| {
                    flows.iter().map(move |flow| {
                        let mut next = vector.clone();
                        next.insert(param.id.clone(), flow.clone());
                        next
                    })
                })
                .collect();
        }
        Ok(vectors.into_iter().map(Rc::new).collect())
    }

    /// The environments before each statement, then those of the tail.
    fn block(
        &mut self,
        statements: &'a [ResolvedStatement],
        env: &Shared,
        depth: usize,
    ) -> Result<Vec<Vec<Shared>>, Error> {
        let mut current = vec![env.clone()];
        let mut scopes = Vec::with_capacity(statements.len() + 1);
        for statement in statements {
            scopes.push(current.clone());
            let ResolvedStatement::Let {
                binding,
                mutable,
                value,
                ..
            } = statement
            else {
                continue;
            };
            if !callable(&binding.ty) {
                continue;
            }
            let mut next = BTreeSet::new();
            for env in &current {
                let flows = if *mutable {
                    vec![Flow::unknown("mutable_binding")]
                } else {
                    self.value(value, env, depth + 1)?
                };
                for flow in flows {
                    if !self.fits(&flow, &binding.ty) {
                        return Err(refusal());
                    }
                    let mut scope = (**env).clone();
                    scope.insert(binding.id.clone(), flow);
                    next.insert(Rc::new(scope));
                    if next.len() > MAX_ALTERNATIVES {
                        return Err(exhausted());
                    }
                }
            }
            current = next.into_iter().collect();
        }
        scopes.push(current);
        Ok(scopes)
    }

    /// Calls, invocations and exits under `roots`, each with its environment.
    /// A closure body is a separate scope and runs only where it is invoked.
    pub(super) fn scan(
        &mut self,
        roots: impl IntoIterator<Item = &'a ResolvedExpr>,
        env: &Shared,
        depth: usize,
    ) -> Result<Vec<(&'a ResolvedExpr, Shared)>, Error> {
        let mut found = Vec::new();
        let mut pending: Vec<_> = roots.into_iter().map(|root| (root, env.clone())).collect();
        while let Some((expr, env)) = pending.pop() {
            self.charge(depth)?;
            match &expr.kind {
                ResolvedExprKind::Block { statements, tail }
                | ResolvedExprKind::VecConstructor {
                    statements, tail, ..
                } => {
                    let scopes = self.block(statements, &env, depth + 1)?;
                    for (statement, scopes) in statements.iter().zip(&scopes) {
                        for env in scopes {
                            for index in 0..statement.child_count() {
                                if let Some(child) = statement.child(index) {
                                    pending.push((child, env.clone()));
                                }
                            }
                        }
                    }
                    for env in &scopes[statements.len()] {
                        pending.push((&**tail, env.clone()));
                    }
                    continue;
                }
                ResolvedExprKind::Call { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::LexicalExit { .. } => found.push((expr, env.clone())),
                _ => {}
            }
            let mut children = Vec::new();
            hir::push_resolved_expression_children_in_authored_order(expr, &mut children);
            pending.extend(children.into_iter().map(|child| (child, env.clone())));
        }
        Ok(found)
    }
}
