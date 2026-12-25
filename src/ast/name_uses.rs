//! Where a source uses a function by its name.
use super::{
    Expr, ExprKind, MatchPattern, Program, RecordMatchFieldPattern, RecordMatchPatternField,
    Statement, TypeDeclarationKind,
};
use std::collections::BTreeSet;

impl Program {
    /// The start of each call and each value that `name` gives to a function in
    /// bodies, contracts and invariant clauses. A local value of that name hides
    /// the function: a parameter, a binding, or a field in a clause. A call of
    /// such a value is included, so that a rename there is refused, not guessed.
    pub(crate) fn function_name_uses(&self, name: &str) -> BTreeSet<usize> {
        let mut uses = BTreeSet::new();
        let methods = self.types.iter().flat_map(|item| match &item.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
        for function in self.functions.iter().chain(methods) {
            let hidden = function.params.iter().any(|param| param.name == name);
            for clause in function.requires.iter().chain([&function.body]) {
                collect(clause, name, hidden, &mut uses);
            }
            for clause in &function.ensures {
                collect(clause, name, hidden || name == "result", &mut uses);
            }
        }
        for item in &self.types {
            let hidden = match &item.kind {
                TypeDeclarationKind::Record { fields } => {
                    fields.iter().any(|field| field.name == name)
                }
                _ => false,
            };
            for clause in item.invariants() {
                collect(clause, name, hidden, &mut uses);
            }
        }
        uses
    }
}

fn collect(root: &Expr, name: &str, hidden: bool, uses: &mut BTreeSet<usize>) {
    let mut pending = vec![(root, hidden)];
    while let Some((expression, hidden)) = pending.pop() {
        match &expression.kind {
            ExprKind::Var(used) if !hidden && used == name => {
                uses.insert(expression.span.start);
            }
            ExprKind::Call { name: used, .. } if used == name => {
                uses.insert(expression.span.start);
            }
            ExprKind::Closure { params, body, .. } => {
                let hidden = hidden || params.iter().any(|param| param.name == name);
                pending.push((&**body, hidden));
                continue;
            }
            ExprKind::Block { statements, tail } => {
                let mut hidden = hidden;
                for statement in statements {
                    match statement {
                        Statement::Let {
                            name: bound, value, ..
                        } => {
                            pending.push((value, hidden));
                            hidden |= bound == name;
                        }
                        Statement::Assign { value, .. } => pending.push((value, hidden)),
                        Statement::Unsafe { body, .. } => pending.push((&**body, hidden)),
                        Statement::While {
                            condition, body, ..
                        } => pending.extend([(&**condition, hidden), (&**body, hidden)]),
                        Statement::For {
                            item, values, body, ..
                        }
                        | Statement::ForOwn {
                            item, values, body, ..
                        } => {
                            let inner = hidden || item == name;
                            pending.extend([(&**values, hidden), (&**body, inner)]);
                        }
                        Statement::ForBorrow {
                            item,
                            index,
                            values,
                            body,
                            ..
                        } => {
                            let index = index.as_ref().is_some_and(|index| index.name == name);
                            let inner = hidden || item == name || index;
                            pending.extend([(&**values, hidden), (&**body, inner)]);
                        }
                    }
                }
                pending.push((&**tail, hidden));
                continue;
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push((&**scrutinee, hidden));
                for arm in arms {
                    let hidden = hidden || binds(&arm.pattern, name);
                    pending.extend(arm.guard.iter().map(|guard| (&**guard, hidden)));
                    pending.push((&arm.value, hidden));
                }
                continue;
            }
            _ => {}
        }
        expression.for_each_child(|child| pending.push((child, hidden)));
    }
}

fn binds(pattern: &MatchPattern, name: &str) -> bool {
    match pattern {
        MatchPattern::Variant { fields, .. } => fields.iter().any(|field| field.binding == name),
        MatchPattern::Record { fields, .. } => record_binds(fields, name),
        MatchPattern::Or { alternatives, .. } => alternatives.iter().any(|item| binds(item, name)),
        MatchPattern::Binding { name: bound, .. } => bound == name,
        MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => false,
    }
}

fn record_binds(fields: &[RecordMatchPatternField], name: &str) -> bool {
    fields.iter().any(|field| match &field.pattern {
        RecordMatchFieldPattern::Binding { name: bound, .. } => bound == name,
        RecordMatchFieldPattern::Record { fields, .. } => record_binds(fields, name),
        RecordMatchFieldPattern::Wildcard { .. } => false,
    })
}
