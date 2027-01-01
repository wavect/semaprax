//! Closures that capture one runtime-selected callable with its environment.
//!
//! The carrier keeps its eight cells. Scalar snapshots fill the first cells in
//! capture order. The callable follows them: one cell names its target and the
//! cells behind it hold its own environment, so nothing points into the frame
//! of the creator. A whole-program flow finds every target a capture can hold,
//! which bounds the nested environment and gives the invocation exact edges.
use super::*;
use crate::hir::function_value;
use crate::hir::lexical_exit::ControlTarget;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type CaptureTargets = BTreeMap<ValueId, BTreeSet<DeclarationId>>;

/// The first environment cell of each capture, in capture order.
pub(crate) fn capture_cells<'a>(types: impl Iterator<Item = &'a ResolvedType>) -> Vec<usize> {
    let callable = types
        .map(|ty| matches!(ty, ResolvedType::Function { .. }))
        .collect::<Vec<_>>();
    let scalars = callable.iter().filter(|callable| !**callable).count();
    let mut next = 0;
    callable
        .into_iter()
        .map(|callable| {
            if callable {
                scalars
            } else {
                next += 1;
                next - 1
            }
        })
        .collect()
}

fn callable_capture(site: &ResolvedExpr) -> Option<&ResolvedClosureCapture> {
    let ResolvedExprKind::Closure { captures, .. } = &site.kind else {
        return None;
    };
    captures
        .iter()
        .find(|capture| matches!(capture.binding.ty, ResolvedType::Function { .. }))
}

/// The captured binding that `callable` reads, if it is one.
pub(crate) fn captured_root<'a>(
    program: &ResolvedProgram,
    callable: &'a ResolvedExpr,
) -> Option<&'a ValueId> {
    let ResolvedExprKind::Place(place) = &callable.kind else {
        return None;
    };
    super::inventory(program)
        .into_iter()
        .filter_map(callable_capture)
        .any(|capture| capture.binding.id == place.root)
        .then_some(&place.root)
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
enum Node {
    Value(ValueId),
    Return(FunctionExecutionId),
}

#[derive(Default)]
struct Flow {
    targets: BTreeMap<Node, BTreeSet<DeclarationId>>,
    edges: BTreeMap<Node, BTreeSet<Node>>,
    work: usize,
}

impl Flow {
    fn spend(&mut self, amount: usize) -> Result<(), Diagnostic> {
        self.work = self
            .work
            .checked_add(amount)
            .ok_or_else(|| hir_error("captured callable flow exceeds its work bound"))?;
        if self.work > 1_000_000 {
            return Err(hir_error("captured callable flow exceeds its work bound"));
        }
        Ok(())
    }

    fn target(&mut self, node: &Node, target: DeclarationId) {
        self.targets.entry(node.clone()).or_default().insert(target);
    }

    fn edge(&mut self, from: Node, to: &Node) {
        self.edges.entry(from).or_default().insert(to.clone());
    }

    /// Every callable that `source` can evaluate to reaches `to`.
    fn connect(&mut self, source: &ResolvedExpr, to: &Node) -> Result<(), Diagnostic> {
        let mut pending = vec![source];
        while let Some(expression) = pending.pop() {
            self.spend(1)?;
            if expression.ty == ResolvedType::Never {
                continue;
            }
            match &expression.kind {
                ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                    self.edge(Node::Value(place.root.clone()), to);
                }
                ResolvedExprKind::FunctionReference { target } => self.target(to, target.clone()),
                ResolvedExprKind::Closure { .. } => {
                    self.target(to, super::closure_id(&expression.id));
                }
                ResolvedExprKind::Call {
                    callee, instance, ..
                } => self.edge(Node::Return(execution(callee, instance.as_ref())), to),
                ResolvedExprKind::Block { tail, .. }
                | ResolvedExprKind::VecConstructor { tail, .. } => pending.push(tail),
                ResolvedExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => pending.extend([then_branch.as_ref(), else_branch.as_ref()]),
                ResolvedExprKind::Match { arms, .. } => {
                    pending.extend(arms.iter().map(|arm| &arm.value));
                }
                // Control leaves here. A `return` connects to its function.
                ResolvedExprKind::LexicalExit { .. } => {}
                _ => {
                    return Err(hir_error(
                        "a captured callable comes from an expression whose targets are not known",
                    ));
                }
            }
        }
        Ok(())
    }

    fn solve(&mut self) -> Result<(), Diagnostic> {
        let mut pending = self.targets.keys().cloned().collect::<Vec<_>>();
        while let Some(node) = pending.pop() {
            let Some(targets) = self.targets.get(&node).cloned() else {
                continue;
            };
            let next_nodes = self.edges.get(&node).cloned().unwrap_or_default();
            for next in next_nodes {
                self.spend(targets.len().max(1))?;
                let known = self.targets.entry(next.clone()).or_default();
                let before = known.len();
                known.extend(targets.iter().cloned());
                if known.len() != before {
                    pending.push(next);
                }
            }
        }
        Ok(())
    }
}

fn execution(callee: &DeclarationId, instance: Option<&FunctionInstanceId>) -> FunctionExecutionId {
    instance.map_or_else(
        || FunctionExecutionId::Monomorphic(callee.clone()),
        |id| FunctionExecutionId::Generic(id.clone()),
    )
}

fn is_function(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Function { .. })
}

/// Every target each captured callable can hold. Empty without such a capture.
/// Fails if a target has another signature, or if an environment needs more
/// than the eight cells, which a closure that reaches itself always does.
pub(crate) fn capture_targets(program: &ResolvedProgram) -> Result<CaptureTargets, Diagnostic> {
    let sites = super::inventory(program);
    if !sites.iter().any(|site| callable_capture(site).is_some()) {
        return Ok(BTreeMap::new());
    }
    let functions = program
        .functions
        .iter()
        .map(|function| {
            (
                FunctionExecutionId::Monomorphic(function.id.clone()),
                function,
            )
        })
        .chain(program.function_instances.iter().map(|instance| {
            (
                FunctionExecutionId::Generic(instance.id.clone()),
                &instance.function,
            )
        }))
        .collect::<BTreeMap<_, _>>();
    let mut flow = Flow::default();
    for (owner, function) in &functions {
        if is_function(&function.return_type) {
            flow.connect(&function.body, &Node::Return(owner.clone()))?;
        }
        let mut expressions = Vec::new();
        function_value::walk(function, |expression| expressions.push(expression));
        for expression in expressions {
            match &expression.kind {
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. } => {
                    for statement in statements {
                        if let ResolvedStatement::Let { binding, value, .. }
                        | ResolvedStatement::Assign { binding, value, .. } = statement
                        {
                            if is_function(&value.ty) {
                                flow.connect(value, &Node::Value(binding.id.clone()))?;
                            }
                        }
                    }
                }
                ResolvedExprKind::LexicalExit {
                    target: ControlTarget::Function(target),
                    value: Some(value),
                    ..
                } if is_function(&value.ty) => {
                    flow.connect(value, &Node::Return(target.clone()))?;
                }
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    args,
                    ..
                } => {
                    if let Some(called) = functions.get(&execution(callee, instance.as_ref())) {
                        for (parameter, argument) in called.params.iter().zip(args) {
                            if is_function(&parameter.ty) {
                                flow.connect(argument, &Node::Value(parameter.id.clone()))?;
                            }
                        }
                    }
                }
                ResolvedExprKind::Closure { .. } => {
                    if let Some(capture) = callable_capture(expression) {
                        flow.connect(&capture.value, &Node::Value(capture.binding.id.clone()))?;
                    }
                }
                _ => {}
            }
        }
    }
    flow.solve()?;

    let named = program
        .functions
        .iter()
        .map(|function| (&function.id, function))
        .collect::<BTreeMap<_, _>>();
    let closures = sites
        .iter()
        .map(|site| (super::closure_id(&site.id), *site))
        .collect::<BTreeMap<_, _>>();
    let mut found = CaptureTargets::new();
    let mut cells = BTreeMap::new();
    for (id, site) in &closures {
        let ResolvedExprKind::Closure { captures, .. } = &site.kind else {
            unreachable!()
        };
        cells.insert(id.clone(), captures.len());
        let Some(capture) = callable_capture(site) else {
            continue;
        };
        let targets = flow
            .targets
            .remove(&Node::Value(capture.binding.id.clone()))
            .unwrap_or_default();
        if targets.is_empty() {
            return Err(hir_error("a captured callable has no authenticated target"));
        }
        for target in &targets {
            let matches = match closures.get(target) {
                Some(inner) => inner.ty == capture.binding.ty,
                None => named
                    .get(target)
                    .and_then(|function| function_value::signature(function))
                    .is_some_and(|ty| ty == capture.binding.ty),
            };
            if !matches {
                return Err(hir_error(
                    "a captured callable can hold a target with another signature",
                ));
            }
        }
        found.insert(capture.binding.id.clone(), targets);
    }
    // Each pass that changes a size adds a cell to it, so the bound ends this.
    loop {
        let mut changed = false;
        for (id, site) in &closures {
            let (ResolvedExprKind::Closure { captures, .. }, Some(capture)) =
                (&site.kind, callable_capture(site))
            else {
                continue;
            };
            let nested = found[&capture.binding.id]
                .iter()
                .filter_map(|target| cells.get(target))
                .max()
                .copied()
                .unwrap_or(0);
            let size = captures.len() + nested;
            if size > MAX_CAPTURES {
                return Err(hir_error(
                    "a captured callable and its environment need more than eight closure cells",
                ));
            }
            changed |= cells.insert(id.clone(), size) != Some(size);
        }
        if !changed {
            return Ok(found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callable_flow_work_is_bounded() {
        let mut flow = Flow::default();
        assert!(flow.spend(1_000_000).is_ok());
        assert!(flow.spend(1).is_err());
        let mut overflow = Flow {
            work: usize::MAX,
            ..Flow::default()
        };
        assert!(overflow.spend(1).is_err());
    }
}
