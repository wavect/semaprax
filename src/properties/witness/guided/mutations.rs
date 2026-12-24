//! Try distinct alternate results only after the actual call passed.
//! A surviving alternate is a concrete ambiguity, never a proof of intent.
use super::*;

fn alternatives(actual: &Value, env: &Environment) -> Vec<Value> {
    let n = match actual {
        Value::Bool(v) => return vec![Value::Bool(!*v)],
        Value::Int(n) => *n,
        _ => unreachable!("result type admitted before guided search"),
    };
    let mut values = Vec::new();
    let mut add = |v| {
        if v != n && !values.contains(&Value::Int(v)) {
            values.push(Value::Int(v));
        }
    };
    if let Some(v) = n.checked_sub(1) {
        add(v);
    }
    if let Some(v) = n.checked_add(1) {
        add(v);
    }
    for (_, value) in env {
        if let Value::Int(v) = value {
            add(*v);
        }
    }
    for v in [0, -1, 1, i64::MIN, i64::MAX] {
        add(v);
    }
    values
}

#[derive(Default)]
pub(super) struct Audit {
    pub(super) attempted: usize,
    by_clause: BTreeMap<usize, usize>,
    rejected: usize,
    survived: usize,
    inconclusive: usize,
    probe_limit: bool,
    first_survivor: Option<Json>,
    first_inconclusive: Option<Json>,
}

impl Audit {
    pub(super) fn observe(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        env: &Environment,
        actual: Value,
        case_index: usize,
        cap: usize,
    ) {
        if f.ensures.is_empty() || self.probe_limit {
            return;
        }
        for alternate in alternatives(&actual, env) {
            if self.attempted == cap {
                self.probe_limit = true;
                break;
            }
            self.attempted += 1;
            a.nested_failure = None;
            let witness = || {
                json!({
                    "case_index":case_index, "arguments":tuple(env,&actual)["arguments"],
                    "actual":actual.render(),"alternate":alternate.render()
                })
            };
            let reason = match a.postconditions(f, env.clone(), alternate.clone()) {
                Ok(_) => {
                    self.survived += 1;
                    self.first_survivor.get_or_insert_with(witness);
                    continue;
                }
                Err(Case::Failed(i, _)) => {
                    self.rejected += 1;
                    *self.by_clause.entry(i).or_default() += 1;
                    continue;
                }
                Err(Case::Runtime(r)) => r.text().to_owned(),
                Err(Case::Unsupported(r)) => r.to_owned(),
                Err(Case::Exhausted) => "step_budget".to_owned(),
                Err(Case::Passed | Case::Filtered) => unreachable!("only postconditions run"),
            };
            self.inconclusive += 1;
            self.first_inconclusive.get_or_insert_with(|| {
                let mut detail = witness();
                detail["reason"] = json!(reason);
                if let Some((id, i)) = &a.nested_failure {
                    detail["callee_id"] = json!(id);
                    detail["ensures_index"] = json!(i);
                }
                detail
            });
            if a.steps >= MAX_TOTAL_STEPS {
                break;
            }
        }
    }

    pub(super) fn report(&self) -> Json {
        json!({
            "attempted":self.attempted,"rejected":self.rejected,"survived":self.survived,
            "inconclusive":self.inconclusive,"by_clause":self.by_clause,
            "probe_limit":self.probe_limit,"first_survivor":self.first_survivor,
            "first_inconclusive":self.first_inconclusive
        })
    }
}
