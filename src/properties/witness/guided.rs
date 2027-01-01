//! Checked preconditions restrict the candidate set. They never replace evaluation.
use super::*;
mod mutations;

struct Domain<'a> {
    name: &'a str,
    ty: &'a Type,
    boolean: bool,
    // Strict inequalities at either i64 endpoint can produce an empty interval.
    low: i128,
    high: i128,
    holes: Vec<i128>,
    // For each sorted hole, how many admitted values precede it?
    gaps: Vec<u128>,
}

impl Domain<'_> {
    fn constrain(&mut self, op: BinaryOp, n: i128) -> bool {
        match op {
            BinaryOp::Eq => {
                self.low = self.low.max(n);
                self.high = self.high.min(n);
            }
            BinaryOp::Ne => self.holes.push(n),
            BinaryOp::Lt => self.high = self.high.min(n - 1),
            BinaryOp::Le => self.high = self.high.min(n),
            BinaryOp::Gt => self.low = self.low.max(n + 1),
            BinaryOp::Ge => self.low = self.low.max(n),
            _ => return false,
        }
        true
    }

    fn finish(&mut self) {
        self.holes.retain(|n| self.low <= *n && *n <= self.high);
        self.holes.sort_unstable();
        self.holes.dedup();
        self.gaps = self
            .holes
            .iter()
            .enumerate()
            .map(|(i, n)| (*n - self.low) as u128 - i as u128)
            .collect();
    }

    fn size(&self) -> u128 {
        (self.high - self.low + 1).max(0) as u128 - self.holes.len() as u128
    }

    fn at(&self, rank: u128) -> Value {
        debug_assert!(rank < self.size());
        let index = self.gaps.partition_point(|&gap| gap <= rank);
        let n = self.low + rank as i128 + index as i128;
        match self.ty {
            Type::Bool => Value::Bool(n != 0),
            Type::I32 => Value::Int32(n as i32),
            Type::U8 => Value::Uint8(n as u8),
            Type::Usize => Value::Usize(n as u64),
            _ => Value::Int(n as i64),
        }
    }

    fn describe(&self) -> Json {
        let size = self.size();
        let excluded = self
            .holes
            .iter()
            .map(|n| {
                if self.boolean {
                    (*n != 0).to_string()
                } else {
                    n.to_string()
                }
            })
            .collect::<Vec<_>>();
        json!({"parameter":self.name,"type":data::result_type_text(self.ty),
            "min":(size>0).then(||self.at(0).render()),"max":(size>0).then(||self.at(size-1).render()),
            "excluded":excluded,"size":size.to_string()})
    }
}

fn literal(expr: &Expr) -> Option<i128> {
    match &expr.kind {
        ExprKind::Int(n) => Some(i128::from(*n)),
        ExprKind::Int32(n) => Some(i128::from(*n)),
        ExprKind::Uint8(n) => Some(i128::from(*n)),
        ExprKind::Usize(n) => Some(i128::from(*n)),
        ExprKind::Bool(b) => Some(i128::from(*b)),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => match &value.kind {
            ExprKind::Int(n) => n.checked_neg().map(i128::from),
            ExprKind::Int32(n) => n.checked_neg().map(i128::from),
            _ => None,
        },
        _ => None,
    }
}

fn atom(expr: &Expr) -> Option<(&str, BinaryOp, i128)> {
    use BinaryOp::*;
    match &expr.kind {
        ExprKind::Var(name) => Some((name, Eq, 1)),
        ExprKind::Unary {
            op: UnaryOp::Not,
            value,
        } => match &value.kind {
            ExprKind::Var(name) => Some((name, Eq, 0)),
            _ => None,
        },
        ExprKind::Binary { op, left, right } => match (&left.kind, &right.kind) {
            (ExprKind::Var(name), _) => Some((name, *op, literal(right)?)),
            (_, ExprKind::Var(name)) => Some((
                name,
                match op {
                    Lt => Gt,
                    Le => Ge,
                    Gt => Lt,
                    Ge => Le,
                    Eq => Eq,
                    Ne => Ne,
                    _ => return None,
                },
                literal(left)?,
            )),
            _ => None,
        },
        _ => None,
    }
}

fn infer(f: &Function) -> (Vec<Domain<'_>>, usize) {
    let mut domains: Vec<_> = f
        .params
        .iter()
        .map(|p| {
            let boolean = p.ty == Type::Bool;
            let (low, high) = match &p.ty {
                Type::Bool => (0, 1),
                Type::I32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
                Type::U8 => (0, i128::from(u8::MAX)),
                Type::Usize => (0, i128::from(u64::MAX)),
                _ => (i128::from(i64::MIN), i128::from(i64::MAX)),
            };
            Domain {
                name: &p.name,
                ty: &p.ty,
                boolean,
                low,
                high,
                holes: Vec::new(),
                gaps: Vec::new(),
            }
        })
        .collect();
    let mut stack: Vec<_> = f.requires.iter().collect();
    let mut residual = 0;
    while let Some(expr) = stack.pop() {
        if let ExprKind::Binary {
            op: BinaryOp::And,
            left,
            right,
        } = &expr.kind
        {
            stack.push(right);
            stack.push(left);
            continue;
        }
        if let Some((name, op, n)) = atom(expr) {
            if let Some(domain) = domains.iter_mut().find(|d| d.name == name) {
                if domain.constrain(op, n) {
                    continue;
                }
            }
        }
        residual += 1;
    }
    for domain in &mut domains {
        domain.finish();
    }
    (domains, residual)
}

/// Mixed-radix counting, last parameter varies fastest.
fn product(domains: &[Domain<'_>], mut ordinal: u128) -> Vec<u128> {
    let mut ranks = vec![0; domains.len()];
    for (rank, d) in ranks.iter_mut().zip(domains).rev() {
        *rank = ordinal % d.size();
        ordinal /= d.size();
    }
    ranks
}

fn samples(domains: &[Domain<'_>], options: &PropertyTestOptions, index: usize) -> Vec<Vec<u128>> {
    let cap = options.max_cases;
    let low = vec![0; domains.len()];
    let high: Vec<_> = domains.iter().map(|d| d.size() - 1).collect();
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    let mut add = |row: Vec<u128>| {
        if seen.insert(row.clone()) {
            rows.push(row);
        }
        rows.len() == cap
    };
    if add(low.clone()) || add(high.clone()) {
        return rows;
    }
    for (i, d) in domains.iter().enumerate() {
        if d.size() == 1 {
            continue;
        }
        let mut row = low.clone();
        row[i] = high[i];
        if add(row) {
            return rows;
        }
        let mut row = high.clone();
        row[i] = 0;
        if add(row) {
            return rows;
        }
    }
    for (i, d) in domains.iter().enumerate() {
        let mut axis = |rank: u128| {
            let mut row = low.clone();
            row[i] = rank;
            add(row)
        };
        // Visit the two surviving neighbors even for a run of excluded values.
        for &gap in &d.gaps {
            if (gap > 0 && axis(gap - 1)) || (gap < d.size() && axis(gap)) {
                return rows;
            }
        }
        for n in [0, -1, 1, d.low + 1, d.high - 1] {
            if n < d.low || n > d.high {
                continue;
            }
            if let Err(holes) = d.holes.binary_search(&n) {
                if axis((n - d.low) as u128 - holes as u128) {
                    return rows;
                }
            }
        }
    }
    let mut streams: Vec<_> = (0..domains.len())
        .map(|p| parameter_stream_seed(options.seed, index, p))
        .collect();
    // Bound retries even with a degenerate seed or a nearly exhausted domain.
    let mut fallback = 0;
    while rows.len() < cap {
        let mut candidate: Vec<_> = domains
            .iter()
            .zip(&mut streams)
            .map(|(d, s)| u128::from(splitmix64(s)) % d.size())
            .collect();
        while !seen.insert(candidate.clone()) {
            candidate = product(domains, fallback);
            fallback += 1;
        }
        rows.push(candidate);
    }
    rows
}

#[derive(Default)]
struct Counts {
    attempted: usize,
    passed: usize,
    filtered: usize,
    runtime: usize,
    first_runtime: Option<Json>,
    first_nested: Option<Json>,
    audit: Option<mutations::Audit>,
}

impl Counts {
    fn observe(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        env: Environment,
        cap: usize,
    ) -> Option<Json> {
        let i = self.attempted;
        self.attempted += 1;
        a.nested_failure = None;
        // The mutation audit needs the result as a scalar; every other search
        // takes the evaluator that `admit` chose.
        let case = if self.audit.is_some() {
            a.checked_result(f, env.clone()).map(Some)
        } else {
            match a.classify(f, env.clone()) {
                Case::Passed => Ok(None),
                other => Err(other),
            }
        };
        if let Some((id, clause)) = a.nested_failure.take() {
            self.first_nested.get_or_insert_with(
                || json!({"callee_id":id,"ensures_index":clause,"case_index":i}),
            );
        }
        match case {
            Ok(actual) => {
                self.passed += 1;
                if let (Some(audit), Some(actual)) = (&mut self.audit, actual) {
                    audit.observe(a, f, &env, actual, i, cap);
                }
            }
            Err(Case::Passed) => unreachable!("passing cases carry their result"),
            Err(Case::Filtered) => self.filtered += 1,
            Err(Case::Runtime(reason)) => {
                self.runtime += 1;
                self.first_runtime.get_or_insert_with(||json!({"case_index":i,"reason":reason.text(),
                    "arguments":env.iter().map(|(name,v)|json!({"name":name,"value":v.render()})).collect::<Vec<_>>() }));
            }
            Err(Case::Failed(ordinal, result)) => {
                let mut failure = Failure::new(env, result, ordinal);
                let spent = self.audit.as_ref().map_or(0, |audit| audit.attempted);
                let stop = failure.reduce(a, f, cap - spent);
                return Some(
                    json!({"outcome":"counterexample","case_index":i,"ensures_index":ordinal,
                    "original":failure.original,"reduced":tuple(&failure.arguments,&failure.result),
                    "probes":failure.probes,"accepted":failure.accepted,"stop":stop}),
                );
            }
            Err(Case::Exhausted) => {
                return Some(json!({"outcome":"deferred","reason":"step_budget"}))
            }
            Err(Case::Unsupported(reason)) => {
                return Some(json!({"outcome":"deferred","reason":reason}))
            }
        }
        None
    }
}

pub(super) fn search<'a>(
    a: &mut Analyzer<'a>,
    index: usize,
    f: &'a Function,
    options: &PropertyTestOptions,
    cap: usize,
    mutate: bool,
) -> Json {
    let mut counts = Counts {
        audit: mutate.then(mutations::Audit::default),
        ..Counts::default()
    };
    let deferred = if mutate {
        Analyzer::admission(f)
            .or_else(|| {
                f.params
                    .iter()
                    .any(|p| !matches!(p.ty, Type::I64 | Type::Bool))
                    .then_some(REASON_UNSUPPORTED_PARAMETER_TYPE)
            })
            .or_else(|| {
                (!matches!(f.return_type, Type::I64 | Type::Bool))
                    .then_some(REASON_UNSUPPORTED_RESULT_TYPE)
            })
            .or_else(|| a.scan_function_contracts_and_body(f))
    } else if optional::Shape::select(a.program, f).is_some() {
        a.admit(f)
    } else {
        // The admission of the bulk report: `match`, `?`, variants and a
        // `Result` or `Option` result go to the reference interpreter.
        f.params
            .iter()
            .any(|p| {
                p.mode != ParamMode::Value
                    || !matches!(
                        p.ty,
                        Type::I64 | Type::I32 | Type::U8 | Type::Usize | Type::Bool
                    )
            })
            .then_some(REASON_UNSUPPORTED_PARAMETER_TYPE)
            .or_else(|| a.admit(f))
    };
    let mut result = json!({"mode":"deferred","domains":[],"residual_guards":0,"total":null,"complete":false,
        "attempted":0,"passed":0,"runtime":0,"filtered":0,"ensures":f.ensures.len(),"first_runtime":null});
    if let Some(audit) = &counts.audit {
        result["mutations"] = audit.report();
    }
    if let Some(reason) = deferred {
        result["observation"] = json!({"outcome":"deferred","reason":reason});
        return result;
    }
    if let Some(shape) = a.calling.as_ref().and_then(|c| c.optional.clone()) {
        // This is one original parameter, irrespective of how many scalar
        // slots the checked caller uses to construct it.
        let product = shape.boolean_product();
        let param = &f.params[shape.position()];
        let mut cases = options.max_cases;
        result["mode"] = json!("sample");
        if let Some((size, at)) = &product {
            cases = cases.min(*size);
            result["domains"] = json!([{
                "parameter": param.name, "type": data::result_type_text(&param.ty),
                "min": at(0).render(), "max": at(size - 1).render(),
                "excluded": [], "size": size.to_string()
            }]);
            result["total"] = json!(size.to_string());
            if cases == *size {
                result["mode"] = json!("product");
            }
        }
        let mut streams: Vec<_> = (0..f.params.len())
            .map(|position| parameter_stream_seed(options.seed, index, position))
            .collect();
        let mut observation = json!({"outcome":"no_counterexample_observed"});
        for i in 0..cases {
            let env = match &product {
                Some((size, at)) => {
                    // For a smaller budget spread distinct ranks across both
                    // endpoints. One case takes rank zero. A full pass uses i.
                    let rank = i * (size - 1) / (cases - 1).max(1);
                    vec![(param.name.clone(), at(rank))]
                }
                None => streams
                    .iter_mut()
                    .enumerate()
                    .map(|(position, stream)| a.input(f, position, stream, i))
                    .collect(),
            };
            if let Some(detail) = counts.observe(a, f, env, cap) {
                observation = detail;
                break;
            }
        }
        result["complete"] = json!(
            product.is_some_and(|(size, _)| counts.attempted == size)
                && observation["outcome"] != "deferred"
        );
        return finish(counts, result, observation);
    }
    let (domains, residual) = infer(f);
    let total = if domains.iter().any(|d| d.size() == 0) {
        Some(0)
    } else {
        domains
            .iter()
            .try_fold(1u128, |prod, d| prod.checked_mul(d.size()))
    };
    result["domains"] = Json::Array(domains.iter().map(Domain::describe).collect());
    result["residual_guards"] = json!(residual);
    result["total"] = json!(total.map(|n| n.to_string()));
    if total == Some(0) {
        result["mode"] = json!("empty");
        result["observation"] = json!({"outcome":"empty_domain"});
        return result;
    }
    let exhaustive = total.filter(|&n| n <= options.max_cases as u128);
    let rows = if let Some(size) = exhaustive {
        result["mode"] = json!("product");
        (0..size).map(|i| product(&domains, i)).collect()
    } else {
        result["mode"] = json!("sample");
        samples(&domains, options, index)
    };
    let mut observation = json!({"outcome":"no_counterexample_observed"});
    for ranks in rows {
        let env = domains
            .iter()
            .zip(ranks)
            .map(|(d, r)| (d.name.to_owned(), d.at(r)))
            .collect();
        if let Some(detail) = counts.observe(a, f, env, cap) {
            observation = detail;
            break;
        }
    }
    result["complete"] =
        json!(exhaustive == Some(counts.attempted as u128) && observation["outcome"] != "deferred");
    finish(counts, result, observation)
}

fn finish(counts: Counts, mut result: Json, observation: Json) -> Json {
    if let Some(audit) = &counts.audit {
        result["mutations"] = audit.report();
    }
    result["attempted"] = json!(counts.attempted);
    result["passed"] = json!(counts.passed);
    result["runtime"] = json!(counts.runtime);
    result["filtered"] = json!(counts.filtered);
    result["first_runtime"] = json!(counts.first_runtime);
    result["observation"] = with_nested(observation, &counts.first_nested);
    result
}
