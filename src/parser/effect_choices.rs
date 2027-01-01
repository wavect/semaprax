//! Save a single selector at the authored binding. Both arms still go
//! through ordinary static specialization, effect checking and cleanup.
use super::*;

struct Selection<'a> {
    yes: &'a Function,
    no: &'a Function,
    end: usize,
    selector: Option<String>,
}

#[derive(Default)]
pub(super) struct Choices {
    nodes: usize,
    bytes: usize,
    facts: BTreeMap<(String, String, String, String), serde_json::Value>,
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

fn arm(mut call: Expr, slot: usize, target: &Function) -> Box<Expr> {
    let ExprKind::Call { args, .. } = &mut call.kind else {
        unreachable!()
    };
    args[slot].kind = ExprKind::Var(target.name.clone());
    Box::new(Expr {
        span: call.span,
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(call),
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
        templates: &BTreeMap<&str, (&Function, usize)>,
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
            let Some(&(template, slot)) = templates.get(name.as_str()) else {
                return Ok(());
            };
            let Some(Expr {
                kind: ExprKind::Var(binding),
                span,
            }) = args.get(slot)
            else {
                return Ok(());
            };
            let Some(choice) = candidates.get_mut(binding) else {
                return Ok(());
            };
            if span.start < choice.end {
                return Err(error(
                    program,
                    *span,
                    "a callback choice must precede its use",
                ));
            }
            let selector = choice
                .selector
                .get_or_insert_with(|| private.next().expect("unbounded private names"));
            let condition = Box::new(Expr {
                kind: ExprKind::Var(selector.clone()),
                span: *span,
            });
            let key = (
                template.stable_id.clone(),
                choice.yes.stable_id.clone(),
                f.stable_id.clone(),
                binding.clone(),
            );
            self.facts.entry(key).or_insert_with(|| serde_json::json!({
                "caller_id": f.stable_id, "binding": binding,
                "then_callback_id": choice.yes.stable_id, "else_callback_id":choice.no.stable_id,
                "effects":choice.yes.effects.iter().chain(&choice.no.effects).chain(own_effects(program, template)).collect::<BTreeSet<_>>()
            }));
            // Charge the already expanded subtree before cloning. Nested
            // choices cannot multiply an unbounded argument or literal.
            walk(e, &mut |child| {
                self.nodes += 1;
                self.bytes = self
                    .bytes
                    .saturating_add(child.span.end.saturating_sub(child.span.start));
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
            let first = e.clone();
            let second = std::mem::replace(
                e,
                Expr {
                    kind: ExprKind::Bool(false),
                    span,
                },
            );
            e.kind = ExprKind::If {
                condition,
                then_branch: arm(first, slot, choice.yes),
                else_branch: arm(second, slot, choice.no),
            };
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
        for ((template, callback, _, _), fact) in self.facts {
            if let Some(row) = rows
                .iter_mut()
                .find(|r| r["template_id"] == template && r["callback_id"] == callback)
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
