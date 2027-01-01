//! Save each selector once at its authored binding. All arms still go
//! through ordinary static specialization, effect checking and cleanup.
use super::*;

struct Selection<'a> {
    yes: &'a Function,
    no: &'a Function,
    end: usize,
    selector: Option<String>,
}

/// One saved selector of a call, with every callback slot that reads it.
struct Pick<'a> {
    binding: String,
    condition: Expr,
    yes: &'a Function,
    no: &'a Function,
    slots: Vec<usize>,
}

/// Template, its callbacks in the all-then arm, caller, binding and fact text.
type FactKey = (String, Vec<String>, String, String, String);

#[derive(Default)]
pub(super) struct Choices {
    nodes: usize,
    bytes: usize,
    facts: BTreeMap<FactKey, serde_json::Value>,
}

fn named(expr: &Expr) -> Option<&str> {
    let ExprKind::Block { statements, tail } = &expr.kind else {
        return None;
    };
    match &tail.kind {
        ExprKind::Var(v) if statements.is_empty() => Some(v),
        _ => None,
    }
}

/// Exactly one copy of the call runs, for the saved value of each selector.
fn branch(call: Expr, picks: &[Pick<'_>]) -> Expr {
    let Some((pick, rest)) = picks.split_first() else {
        return call;
    };
    Expr {
        span: call.span,
        kind: ExprKind::If {
            condition: Box::new(pick.condition.clone()),
            then_branch: arm(call.clone(), &pick.slots, pick.yes, rest),
            else_branch: arm(call, &pick.slots, pick.no, rest),
        },
    }
}

fn arm(mut call: Expr, slots: &[usize], target: &Function, rest: &[Pick<'_>]) -> Box<Expr> {
    let ExprKind::Call { args, .. } = &mut call.kind else {
        unreachable!()
    };
    for &slot in slots {
        args[slot].kind = ExprKind::Var(target.name.clone());
    }
    Box::new(Expr {
        span: call.span,
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(branch(call, rest)),
        },
    })
}

impl Choices {
    pub(super) fn expand(
        &mut self,
        program: &Program,
        f: &mut Function,
        locals: &mut Locals,
        functions: &BTreeMap<&str, &Function>,
        templates: &Templates<'_>,
        private: &mut impl Iterator<Item = String>,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Block { statements, .. } = &f.body.kind else {
            return Ok(());
        };
        let mut candidates = BTreeMap::new();
        for statement in statements {
            let Statement::Let {
                syntax: LetSyntax::Authored,
                mutable: false,
                declared: None,
                name,
                value:
                    Expr {
                        kind:
                            ExprKind::If {
                                then_branch,
                                else_branch,
                                ..
                            },
                        ..
                    },
                span,
                ..
            } = statement
            else {
                continue;
            };
            let direct = |branch: &Expr| {
                let v = named(branch)?;
                let target = *functions.get(v)?;
                (!locals.names.contains_key(v)
                    && ordinary(target)
                    && marker(program, target).is_none())
                .then_some(target)
            };
            let (Some(yes), Some(no)) = (direct(then_branch), direct(else_branch)) else {
                continue;
            };
            if locals.names.get(name) == Some(&1)
                && !functions.contains_key(name.as_str())
                && crate::source_verify::valid_local_name(name)
            {
                candidates.insert(
                    name.clone(),
                    Selection {
                        yes,
                        no,
                        end: span.end,
                        selector: None,
                    },
                );
            }
        }
        if candidates.is_empty() {
            return Ok(());
        }
        walk(&mut f.body, &mut |e| {
            let ExprKind::Call { name, args, .. } = &e.kind else {
                return Ok(());
            };
            let Some(&(template, ref slots)) = templates.get(name.as_str()) else {
                return Ok(());
            };
            let mut picks = Vec::<Pick<'_>>::new();
            let mut thens = Vec::<&Function>::new();
            let mut elses = Vec::<&Function>::new();
            for &slot in slots {
                // The ordinary pass refuses an argument that stays unresolved.
                let Some(Expr {
                    kind: ExprKind::Var(binding),
                    span,
                }) = args.get(slot)
                else {
                    continue;
                };
                let Some(choice) = candidates.get_mut(binding) else {
                    let target = locals.aliases.get(binding).map_or(binding, |(v, _)| v);
                    if let Some(&target) = functions.get(target.as_str()) {
                        thens.push(target);
                        elses.push(target);
                    }
                    continue;
                };
                if span.start < choice.end {
                    return Err(error(
                        program,
                        *span,
                        "a callback choice must precede its use",
                    ));
                }
                thens.push(choice.yes);
                elses.push(choice.no);
                // Two slots that read one binding always agree.
                if let Some(pick) = picks.iter_mut().find(|pick| pick.binding == *binding) {
                    pick.slots.push(slot);
                    continue;
                }
                let selector = choice
                    .selector
                    .get_or_insert_with(|| private.next().expect("unbounded private names"));
                picks.push(Pick {
                    binding: binding.clone(),
                    condition: Expr {
                        kind: ExprKind::Var(selector.clone()),
                        span: *span,
                    },
                    yes: choice.yes,
                    no: choice.no,
                    slots: vec![slot],
                });
            }
            if picks.is_empty() {
                return Ok(());
            }
            let effects = thens
                .iter()
                .chain(&elses)
                .flat_map(|target| target.effects.iter())
                .chain(own_effects(program, template))
                .collect::<BTreeSet<_>>();
            for pick in &picks {
                let mut fact = serde_json::json!({
                    "caller_id": f.stable_id, "binding": pick.binding,
                    "then_callback_id": pick.yes.stable_id, "else_callback_id": pick.no.stable_id,
                    "effects": effects,
                });
                if slots.len() > 1 {
                    fact["parameters"] = pick
                        .slots
                        .iter()
                        .map(|&slot| template.params[slot].name.as_str())
                        .collect::<Vec<_>>()
                        .into();
                }
                let key = (
                    template.stable_id.clone(),
                    thens
                        .iter()
                        .map(|target| target.stable_id.clone())
                        .collect(),
                    f.stable_id.clone(),
                    pick.binding.clone(),
                    fact.to_string(),
                );
                self.facts.insert(key, fact);
            }
            // Charge the already expanded subtree before cloning. Nested
            // choices cannot multiply an unbounded argument or literal.
            let copies = (1usize << picks.len()) - 1;
            walk(e, &mut |child| {
                self.nodes += copies;
                self.bytes = self.bytes.saturating_add(
                    child
                        .span
                        .end
                        .saturating_sub(child.span.start)
                        .saturating_mul(copies),
                );
                if self.nodes > 16384 || self.bytes > 1024 * 1024 {
                    return Err(error(
                        program,
                        child.span,
                        "callback choices exceed 16384 copied expressions or 1 MiB of cumulative spans",
                    ));
                }
                Ok(())
            })?;
            let span = e.span;
            let call = std::mem::replace(
                e,
                Expr {
                    kind: ExprKind::Bool(false),
                    span,
                },
            );
            *e = branch(call, &picks);
            Ok(())
        })?;
        let ExprKind::Block { statements, .. } = &mut f.body.kind else {
            unreachable!()
        };
        for s in statements {
            let Statement::Let {
                name,
                value,
                declared,
                ..
            } = s
            else {
                continue;
            };
            let Some(selector) = candidates.get_mut(name).and_then(|c| c.selector.take()) else {
                continue;
            };
            // finish() rejects any residual use of the original identifier.
            locals.erased.insert(std::mem::replace(name, selector));
            let ExprKind::If { condition, .. } = &mut value.kind else {
                unreachable!()
            };
            *value = std::mem::replace(
                condition.as_mut(),
                Expr {
                    kind: ExprKind::Bool(false),
                    span: value.span,
                },
            );
            *declared = Some(Type::Bool);
        }
        Ok(())
    }

    pub(super) fn annotate(self, rows: &mut [serde_json::Value]) {
        for ((template, callbacks, ..), fact) in self.facts {
            if let Some(row) = rows
                .iter_mut()
                .find(|row| row["template_id"] == template && callback_ids(row) == callbacks)
            {
                row.as_object_mut()
                    .expect("effect instance")
                    .entry("choices")
                    .or_insert_with(|| serde_json::json!([]))
                    .as_array_mut()
                    .expect("choices")
                    .push(fact);
            }
        }
    }
}

fn callback_ids(row: &serde_json::Value) -> Vec<&str> {
    match row["callbacks"].as_array() {
        Some(callbacks) => callbacks
            .iter()
            .filter_map(|callback| callback["callback_id"].as_str())
            .collect(),
        None => row["callback_id"].as_str().into_iter().collect(),
    }
}
