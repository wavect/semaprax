//! What a caller has to know about each function.
use super::value::{whole, Fields, Path};
use super::{
    At, BTreeMap, BTreeSet, Flow, Location, Module, ResolvedExprKind, ResolvedFunction, Rule,
    Source, Sources, Walk, Writes, ENVIRONMENT,
};
use semaprax::hir::{DeclarationId, FunctionInstanceId};

/// Bounded by the parameters and the fields of their types: each part of the
/// result keeps its parameters and the first read of each kind, and each part
/// of a parameter keeps each sink once.
#[derive(Clone, Default, Eq, PartialEq)]
pub(super) struct Summary {
    pub(super) result: Sources,
    pub(super) writes: BTreeMap<(usize, Path), Writes>,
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

/// The environment text of one standalone file.
pub(in crate::cli_driver::lint) fn alone(module: Module<'_>) -> BTreeMap<Location, Flow> {
    collect(&[module], &ENVIRONMENT).pop().unwrap_or_default()
}

/// The flows of `rule` in each module. A function is walked again only while a
/// callee's summary still changes. A summary only gains entries or moves to an
/// earlier position within its bound, so recursion ends, and the fixed order
/// makes the result deterministic.
pub(in crate::cli_driver::lint) fn collect(
    modules: &[Module<'_>],
    rule: &'static Rule,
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
    let mut found = vec![BTreeMap::new(); order.len()];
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
            callees: &callees,
            summary: Summary::default(),
            flows: BTreeMap::new(),
        };
        let result = walk.eval(&function.body);
        let (mut summary, flows) = (walk.summary, walk.flows);
        summary.result.extend(result);
        summary.settle();
        found[index] = flows;
        if summary != callees.summaries[index] {
            callees.summaries[index] = summary;
            waiting.extend(&callers[index]);
        }
    }
    for ((_, module), flows) in callees.functions.iter().zip(found) {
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
