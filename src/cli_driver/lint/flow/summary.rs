//! What a caller has to know about each function of the module.
use super::{
    checks, read_name, unchecked, BTreeMap, BTreeSet, Class, Flow, Location, Origin, ResolvedExpr,
    ResolvedExprKind, ResolvedFunction, ResolvedProgram, Sources, Walk, Writes, STREAM_CHUNK,
};
use semaprax::ast::LexicalExitKind;
use semaprax::hir::{DeclarationId, FunctionInstanceId, ResolvedType};

/// Bounded by the parameters: the result keeps each parameter and the first
/// read of each kind, and a parameter keeps each operation once.
#[derive(Clone, Default, Eq, PartialEq)]
pub(super) struct Summary {
    pub(super) result: Sources,
    pub(super) writes: BTreeMap<usize, Writes>,
    /// The parameters that are checked whenever the function returns true.
    proves: BTreeSet<usize>,
}

impl Summary {
    fn settle(&mut self) {
        let mut kinds = BTreeSet::new();
        self.result.retain(|source| match source.origin {
            Origin::Read(read) => kinds.insert((read.name, source.checked)),
            Origin::Param(_) => true,
        });
    }
}

pub(super) struct Callees<'a> {
    functions: Vec<&'a ResolvedFunction>,
    by_id: BTreeMap<&'a str, usize>,
    by_instance: BTreeMap<&'a FunctionInstanceId, usize>,
    summaries: Vec<Summary>,
}

impl<'a> Callees<'a> {
    fn new(program: &'a ResolvedProgram) -> Self {
        let mut functions: Vec<_> = program.functions.iter().collect();
        let by_id = functions
            .iter()
            .enumerate()
            .map(|(index, function)| (function.id.as_str(), index))
            .collect();
        let mut by_instance = BTreeMap::new();
        for instance in &program.function_instances {
            by_instance.insert(&instance.id, functions.len());
            functions.push(&instance.function);
        }
        Self {
            summaries: vec![Summary::default(); functions.len()],
            functions,
            by_id,
            by_instance,
        }
    }

    pub(super) fn find(
        &self,
        callee: &DeclarationId,
        instance: Option<&FunctionInstanceId>,
    ) -> Option<usize> {
        match instance {
            Some(instance) => self.by_instance.get(instance).copied(),
            None => self.by_id.get(callee.as_str()).copied(),
        }
    }

    pub(super) fn summary(&self, function: usize) -> (&'a str, &Summary) {
        (&self.functions[function].name, &self.summaries[function])
    }

    /// The arguments that a true result of this call has checked.
    pub(super) fn proves(&self, call: &ResolvedExpr) -> Vec<usize> {
        let ResolvedExprKind::Call {
            callee, instance, ..
        } = &call.kind
        else {
            return Vec::new();
        };
        self.find(callee, instance.as_ref())
            .map(|function| self.summaries[function].proves.iter().copied().collect())
            .unwrap_or_default()
    }

    /// What a true result of this predicate says about its parameters. An early
    /// `return` could answer true without reaching the tail, so it proves nothing.
    fn predicate(&self, function: &ResolvedFunction) -> BTreeSet<usize> {
        let mut returns = false;
        semaprax::hir::function_value::walk(function, |expr| {
            returns |= matches!(
                &expr.kind,
                ResolvedExprKind::LexicalExit {
                    kind: LexicalExitKind::Return,
                    ..
                }
            );
        });
        if returns || function.return_type != ResolvedType::Bool {
            return BTreeSet::new();
        }
        let facts = checks::facts(&function.body, &|call| self.proves(call));
        let Some(known) = facts.when_true else {
            return BTreeSet::new();
        };
        let parameters = function.params.iter().enumerate();
        parameters
            .filter(|(_, param)| known.contains(&param.id))
            .map(|(index, _)| index)
            .collect()
    }

    /// Called functions of each function, and whether any reads input.
    fn calls(&self) -> (Vec<BTreeSet<usize>>, bool) {
        let mut reads = false;
        let calls = self.functions.iter().map(|function| {
            let mut called = BTreeSet::new();
            semaprax::hir::function_value::walk(function, |expr| match &expr.kind {
                ResolvedExprKind::HostCommandCall(call) => {
                    reads |= read_name(call.operation).is_some();
                }
                ResolvedExprKind::Call {
                    callee, instance, ..
                } => {
                    reads |= callee.as_str() == STREAM_CHUNK;
                    called.extend(self.find(callee, instance.as_ref()));
                }
                _ => {}
            });
            called
        });
        let calls = calls.collect();
        (calls, reads)
    }
}

/// Every function after the functions it calls, except inside call cycles.
fn order(calls: &[BTreeSet<usize>]) -> Vec<usize> {
    let mut seen = vec![false; calls.len()];
    let mut order = Vec::with_capacity(calls.len());
    for root in 0..calls.len() {
        if std::mem::replace(&mut seen[root], true) {
            continue;
        }
        let mut open = vec![(root, calls[root].iter())];
        while let Some((function, rest)) = open.last_mut() {
            match rest.next() {
                Some(&next) => {
                    if !std::mem::replace(&mut seen[next], true) {
                        open.push((next, calls[next].iter()));
                    }
                }
                None => {
                    order.push(*function);
                    open.pop();
                }
            }
        }
    }
    order
}

/// Every flow of the module. A function is walked again only while a callee's
/// summary still changes. A summary only gains entries or moves to an earlier
/// position within its bound, so recursion ends, and the fixed order makes the
/// result deterministic.
pub(in crate::cli_driver::lint) fn collect(
    program: &ResolvedProgram,
) -> BTreeMap<(Location, Class), Flow> {
    let mut callees = Callees::new(program);
    let (calls, reads) = callees.calls();
    if !reads {
        return BTreeMap::new();
    }
    let order = order(&calls);
    let mut rank = vec![0; order.len()];
    for (position, &function) in order.iter().enumerate() {
        rank[function] = position;
    }
    let mut callers = vec![Vec::new(); calls.len()];
    for (caller, called) in calls.iter().enumerate() {
        for &callee in called {
            callers[callee].push(rank[caller]);
        }
    }
    let mut found = vec![BTreeMap::new(); order.len()];
    let mut waiting: BTreeSet<usize> = (0..order.len()).collect();
    while let Some(position) = waiting.pop_first() {
        let index = order[position];
        let function = callees.functions[index];
        let parameters = function.params.iter().enumerate();
        let mut walk = Walk {
            state: Some(
                parameters
                    .map(|(index, param)| {
                        let source = unchecked(Origin::Param(index));
                        (param.id.clone(), [source].into())
                    })
                    .collect(),
            ),
            loops: Vec::new(),
            heads: BTreeMap::new(),
            callees: &callees,
            summary: Summary::default(),
            flows: BTreeMap::new(),
        };
        let result = walk.eval(&function.body);
        let (mut summary, flows) = (walk.summary, walk.flows);
        summary.result.extend(result);
        summary.settle();
        summary.proves = callees.predicate(function);
        found[index] = flows;
        if summary != callees.summaries[index] {
            callees.summaries[index] = summary;
            waiting.extend(&callers[index]);
        }
    }
    let mut merged: BTreeMap<(Location, Class), Flow> = BTreeMap::new();
    for (key, flow) in found.into_iter().flatten() {
        // Concrete instances of one generic function share their source.
        if let Some(known) = merged.get_mut(&key) {
            known.merge(flow);
        } else {
            merged.insert(key, flow);
        }
    }
    merged
}
