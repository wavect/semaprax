//! `match`: the arms are tried in order, each taking the paths on which its
//! pattern and guard hold and leaving the rest to the following arms. The
//! checker makes a match exhaustive, so paths that no arm takes do not occur.
use super::{assume, constant, eval, within, Path, Paths, Range, Term, Value, Walk, PATHS};
use semaprax::ast::BinaryOp as B;
use semaprax::hir::{
    PatternValue, ResolvedExpr, ResolvedMatchArm, ResolvedMatchPattern as P,
    ResolvedRecordMatchFieldPattern as F, ResolvedRecordMatchPatternField,
};

pub(super) fn arms(
    walk: &mut Walk,
    scrutinee: &ResolvedExpr,
    arms: &[ResolvedMatchArm],
    path: Path,
    clause: bool,
) -> Option<Paths> {
    let mut found = Vec::new();
    for (path, value) in eval(walk, scrutinee, path, clause)? {
        let mut open = vec![path];
        for arm in arms {
            let mut rest = Vec::new();
            for path in open {
                let (hit, missed) = matched(walk, path, value, &arm.pattern)?;
                rest.extend(missed);
                for path in hit {
                    let Some(guard) = &arm.guard else {
                        found.extend(eval(walk, &arm.value, path, clause)?);
                        continue;
                    };
                    for (path, truth) in eval(walk, guard, path, clause)? {
                        if truth.offset == 1 {
                            found.extend(eval(walk, &arm.value, path, clause)?);
                        } else {
                            rest.push(path);
                        }
                    }
                }
                if rest.len() > PATHS || found.len() > PATHS {
                    return None;
                }
            }
            open = rest;
        }
    }
    Some(found)
}

/// The paths on which `value` has the shape of `pattern`, with its bindings,
/// and the paths on which it has not.
fn matched(
    walk: &mut Walk,
    mut path: Path,
    value: Value,
    pattern: &P,
) -> Option<(Vec<Path>, Vec<Path>)> {
    Some(match pattern {
        P::Wildcard => (vec![path], Vec::new()),
        P::Binding(binding) => {
            path.env.insert(binding.id.clone(), value);
            (vec![path], Vec::new())
        }
        P::Literal(literal) => {
            let literal = constant(match *literal {
                PatternValue::Int(value) => value.into(),
                PatternValue::Int32(value) => value.into(),
                PatternValue::Uint8(value) => value.into(),
                PatternValue::Usize(value) => value.into(),
                PatternValue::Char(value) => value.into(),
                PatternValue::Bool(value) => value.into(),
            });
            (
                assume(walk, &path, B::Eq, value, literal, true),
                assume(walk, &path, B::Eq, value, literal, false),
            )
        }
        P::Or(alternatives) => {
            let mut hit = Vec::new();
            let mut open = vec![path];
            for alternative in alternatives {
                let mut rest = Vec::new();
                for path in open {
                    let (taken, missed) = matched(walk, path, value, alternative)?;
                    hit.extend(taken);
                    rest.extend(missed);
                }
                if hit.len() > PATHS || rest.len() > PATHS {
                    return None;
                }
                open = rest;
            }
            (hit, open)
        }
        P::Variant { case, fields, .. } => {
            let built = match value.name.checked_sub(1).map(|at| &walk.terms[at]) {
                Some(Term::Case(built, _)) => Some(built.clone()),
                _ => None,
            };
            let known = built.or_else(|| path.cases.get(&value).cloned());
            let other = known.as_ref().is_some_and(|known| known != case);
            if other || path.ruled_out.contains(&(value, case.clone())) {
                return Some((Vec::new(), vec![path]));
            }
            let mut hit = path.clone();
            hit.cases.insert(value, case.clone());
            for field in fields {
                let part = walk.field(value, &field.field);
                if let Some(every) = Range::of(&field.binding.ty) {
                    within(&mut hit, part, every);
                }
                hit.env.insert(field.binding.id.clone(), part);
            }
            let hit = walk.feasible(&hit).then_some(hit).into_iter().collect();
            let missed = if known.is_some() {
                Vec::new()
            } else {
                path.ruled_out.insert((value, case.clone()));
                vec![path]
            };
            (hit, missed)
        }
        P::Record { fields, .. } => {
            bind(walk, &mut path, value, fields);
            let hit = walk.feasible(&path).then_some(path);
            (hit.into_iter().collect(), Vec::new())
        }
    })
}

/// A record pattern always matches.
fn bind(walk: &mut Walk, path: &mut Path, of: Value, fields: &[ResolvedRecordMatchPatternField]) {
    for field in fields {
        let part = walk.field(of, &field.field);
        match &field.pattern {
            F::Wildcard => {}
            F::Binding(binding) => {
                if let Some(every) = Range::of(&binding.ty) {
                    within(path, part, every);
                }
                path.env.insert(binding.id.clone(), part);
            }
            F::Record { fields, .. } => bind(walk, path, part, fields),
        }
    }
}
