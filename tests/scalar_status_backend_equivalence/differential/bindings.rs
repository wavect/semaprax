//! Identity belongs to a declaration and a lexical slot, independent of spelling.
use super::grammar::{Expr, Function, Module, Statement};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Slot {
    Parameter(usize),
    Local(usize),
    Counter(usize),
    Result,
}
pub(super) struct Frame {
    names: BTreeMap<String, Slot>,
    values: BTreeMap<Slot, i128>,
}
impl Frame {
    pub(super) fn new(f: &Function, args: Vec<i128>) -> Self {
        let mut names = BTreeMap::new();
        for (i, (name, _)) in f.parameters.iter().enumerate() {
            names.insert(name.clone(), Slot::Parameter(i));
        }
        for (i, statement) in f.body.iter().enumerate() {
            match statement {
                Statement::Let { name, .. } => {
                    names.insert(name.clone(), Slot::Local(i));
                }
                Statement::While { counter, .. } => {
                    names.insert(counter.clone(), Slot::Counter(i));
                }
                _ => {}
            }
        }
        names.insert("result".into(), Slot::Result);
        Self {
            names,
            values: args
                .into_iter()
                .enumerate()
                .map(|(i, v)| (Slot::Parameter(i), v))
                .collect(),
        }
    }
    pub(super) fn get(&self, name: &str) -> Option<&i128> {
        self.values.get(self.names.get(name)?)
    }
    pub(super) fn insert(&mut self, name: String, value: i128) {
        self.values.insert(self.names[&name].clone(), value);
    }
}

type Edges = Vec<(String, String, Slot)>;
fn walk(f: &Function, m: &Module, seen: &mut BTreeSet<String>, edges: &mut Edges) -> Option<()> {
    if !seen.insert(f.stable_id.clone()) {
        return Some(());
    }
    let frame = Frame::new(f, vec![]);
    fn visit(x: &Expr, path: String, f: &Function, frame: &Frame, edges: &mut Edges) -> Option<()> {
        if let Expr::Variable(_, name) = x {
            edges.push((
                f.stable_id.clone(),
                path.clone(),
                frame.names.get(name)?.clone(),
            ));
        }
        for (i, child) in x.children().into_iter().enumerate() {
            visit(child, format!("{path}/{i}"), f, frame, edges)?;
        }
        Some(())
    }
    for (role, e) in [
        ("requires", f.requires.as_ref()),
        ("tail", Some(&f.tail)),
        ("ensures", f.ensures.as_ref()),
    ] {
        if let Some(x) = e {
            visit(x, role.into(), f, &frame, edges)?;
        }
    }
    for (i, stmt) in f.body.iter().enumerate() {
        for e in stmt.expressions() {
            visit(e, format!("statement/{i}"), f, &frame, edges)?;
        }
    }
    for index in f.calls() {
        walk(m.helpers.iter().find(|h| h.index == index)?, m, seen, edges)?;
    }
    Some(())
}
pub(super) fn edges(m: &Module, id: &str) -> Option<Edges> {
    let mut edges = Vec::new();
    walk(
        m.cases.iter().find(|c| c.stable_id == id)?,
        m,
        &mut BTreeSet::new(),
        &mut edges,
    )?;
    Some(edges)
}
pub(super) fn retains(a: &Module, b: &Module, id: &str) -> bool {
    edges(a, id).is_some_and(|before| edges(b, id).as_ref() == Some(&before))
}
