//! What a caller has to know about each function.
use super::value::{whole, Fields, Path};
use super::{
    checks, At, BTreeMap, BTreeSet, Flow, Flows, Location, Module, ResolvedExpr, ResolvedExprKind,
    ResolvedFunction, Rule, Source, Sources, Walk, Writes, ENVIRONMENT, INPUT,
};
use semaprax::ast::LexicalExitKind;
use semaprax::hir::{DeclarationId, FunctionInstanceId, ResolvedStatement, ResolvedType, ValueId};

/// Bounded by the parameters and the fields of their types: each part of the
/// result keeps its parameters and the first read of each kind, and each part
/// of a parameter keeps each sink once.
#[derive(Clone, Default, Eq, PartialEq)]
pub(super) struct Summary {
    pub(super) result: Sources,
    pub(super) writes: BTreeMap<(usize, Path), Writes>,
    /// The parameters that are checked whenever the function returns true.
    proves: BTreeSet<usize>,
    /// The parameter parts that go into a container or closure.
    pub(super) ends: BTreeSet<(usize, Path)>,
}

impl Summary {
    fn settle(&mut self) {
        let mut kinds = BTreeSet::new();
        self.result.retain(|(at, source)| match source {
            Source::Read(read) => kinds.insert((at.clone(), read.kind)),
            Source::Param(..) => true,
        });
    }
}

pub(super) struct Callees<'a> {
    /// Each function with the index of the module that declares it.
    functions: Vec<(&'a ResolvedFunction, usize)>,
    by_id: BTreeMap<&'a str, usize>,
    by_instance: BTreeMap<&'a FunctionInstanceId, usize>,
    pub(super) fields: Fields<'a>,
    summaries: Vec<Summary>,
}

impl<'a> Callees<'a> {
    fn new(modules: &[Module<'a>]) -> Self {
        let mut functions = Vec::new();
        let mut by_id = BTreeMap::new();
        let mut by_instance = BTreeMap::new();
        for (index, module) in modules.iter().enumerate() {
            for function in &module.functions {
                by_id.insert(function.id.as_str(), functions.len());
                functions.push((*function, index));
            }
            for instance in &module.instances {
                by_instance.insert(&instance.id, functions.len());
                functions.push((&instance.function, index));
            }
        }
        Self {
            summaries: vec![Summary::default(); functions.len()],
            functions,
            by_id,
            by_instance,
            fields: Fields::new(modules),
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
        (&self.functions[function].0.name, &self.summaries[function])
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
    fn predicate(&self, function: &ResolvedFunction, rule: &Rule) -> BTreeSet<usize> {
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
        let proves = |call: &ResolvedExpr| self.proves(call);
        let facts = checks::facts(&function.body, &rule.sanitizers, &proves);
        let Some(known) = facts.when_true else {
            return BTreeSet::new();
        };
        let parameters = function.params.iter().enumerate();
        parameters
            .filter(|(_, param)| known.contains(&(param.id.clone(), Path::new())))
            .map(|(index, _)| index)
            .collect()
    }

    /// Called functions of each function, and whether any reads a source.
    fn calls(&self, rule: &Rule) -> (Vec<BTreeSet<usize>>, bool) {
        let mut reads = false;
        let source = |at| rule.sources.iter().any(|source| source.at == at);
        let calls = self.functions.iter().map(|(function, _)| {
            let mut called = BTreeSet::new();
            semaprax::hir::function_value::walk(function, |expr| match &expr.kind {
                ResolvedExprKind::HostCommandCall(call) => {
                    reads |= source(At::Host(call.operation));
                }
                ResolvedExprKind::BorrowPlace { operation, .. } => {
                    reads |= source(At::Function(operation.as_str()));
                }
                ResolvedExprKind::Call {
                    callee, instance, ..
                } => {
                    reads |= source(At::Function(callee.as_str()));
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

/// The bindings that a statement of `function` assigns, whole or by field.
fn assigned(function: &ResolvedFunction) -> BTreeSet<ValueId> {
    let mut assigned = BTreeSet::new();
    semaprax::hir::function_value::walk(function, |expr| {
        let (ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. }) = &expr.kind
        else {
            return;
        };
        for statement in statements {
            if let ResolvedStatement::Assign { binding, .. } = statement {
                assigned.insert(binding.id.clone());
            }
        }
    });
    assigned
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

/// Every flow of one standalone file.
pub(in crate::cli_driver::lint) fn alone(module: Module<'_>) -> Flows {
    collect_all(&[module]).pop().unwrap_or_default()
}

/// The flows of every rule in each module.
pub(in crate::cli_driver::lint) fn collect_all(modules: &[Module<'_>]) -> Vec<Flows> {
    let mut merged = vec![Flows::default(); modules.len()];
    let mut ends = vec![BTreeSet::new(); modules.len()];
    for rule in [&ENVIRONMENT, &INPUT] {
        for (module, flows) in merged.iter_mut().zip(collect(modules, rule, &mut ends)) {
            let flows = flows.into_iter();
            module
                .found
                .extend(flows.map(|(key, flow)| ((key, rule.code), flow)));
        }
    }
    for (module, ends) in merged.iter_mut().zip(ends) {
        module.ends = ends;
    }
    merged
}

/// The flows of `rule` in each module. A function is walked again only while a
/// callee's summary still changes. A summary only gains entries or moves to an
/// earlier position within its bound, so recursion ends, and the fixed order
/// makes the result deterministic.
fn collect(
    modules: &[Module<'_>],
    rule: &'static Rule,
    ends: &mut [BTreeSet<Location>],
) -> Vec<BTreeMap<Location, Flow>> {
    let mut merged: Vec<BTreeMap<Location, Flow>> = vec![BTreeMap::new(); modules.len()];
    let mut callees = Callees::new(modules);
    let (calls, reads) = callees.calls(rule);
    if !reads {
        return merged;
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
    let mut found = vec![(BTreeMap::new(), BTreeSet::new()); order.len()];
    let mut waiting: BTreeSet<usize> = (0..order.len()).collect();
    while let Some(position) = waiting.pop_first() {
        let index = order[position];
        let (function, module) = callees.functions[index];
        let parameters = function.params.iter().enumerate();
        let mut walk = Walk {
            rule,
            module,
            state: Some(
                parameters
                    .map(|(index, param)| {
                        (param.id.clone(), whole(Source::Param(index, Path::new())))
                    })
                    .collect(),
            ),
            loops: Vec::new(),
            heads: BTreeMap::new(),
            assigned: assigned(function),
            aliases: BTreeMap::new(),
            ends: BTreeSet::new(),
            callees: &callees,
            summary: Summary::default(),
            flows: BTreeMap::new(),
        };
        let result = walk.eval(&function.body);
        let (mut summary, flows, reached) = (walk.summary, walk.flows, walk.ends);
        summary.result.extend(result);
        summary.settle();
        summary.proves = callees.predicate(function, rule);
        found[index] = (flows, reached);
        if summary != callees.summaries[index] {
            callees.summaries[index] = summary;
            waiting.extend(&callers[index]);
        }
    }
    for ((_, module), (flows, reached)) in callees.functions.iter().zip(found) {
        ends[*module].extend(reached);
        for (key, flow) in flows {
            // Concrete instances of one generic function share their source.
            if let Some(known) = merged[*module].get_mut(&key) {
                known.merge(flow);
            } else {
                merged[*module].insert(key, flow);
            }
        }
    }
    merged
}
