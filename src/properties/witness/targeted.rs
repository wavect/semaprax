//! Opt-in finite domains. This module does not alter the v1 witness stream.
use super::*;

#[derive(Clone, Debug)]
pub struct WitnessRange {
    pub parameter: String,
    pub min: i64,
    pub max: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetedMode {
    Range,
    Product,
}

pub struct TargetedOptions<'a> {
    pub seed: u64,
    pub max_cases: usize,
    pub max_probes: usize,
    pub ranges: &'a [WitnessRange],
    pub mode: TargetedMode,
    pub coupled: bool,
}

fn error(message: &str) -> Vec<Diagnostic> {
    vec![option_error(message.to_owned())]
}

fn in_bound(value: Value, bound: Option<(i64, i64)>) -> bool {
    match bound {
        None => true,
        Some((min, max)) => matches!(value, Value::Int(n) if n >= min && n <= max),
    }
}

fn reduce(
    failure: &mut Failure,
    a: &mut Analyzer<'_>,
    f: &Function,
    cap: usize,
    bounds: &[Option<(i64, i64)>],
    coupled: bool,
) -> &'static str {
    if cap == 0 {
        return "probe_budget";
    }
    let n = failure.arguments.len();
    for first in 0..n {
        let last = if coupled { n } else { first + 1 };
        for second in first..last {
            for bit in (0..64).rev() {
                let current = failure.arguments[first].1;
                if second != first {
                    match (current, failure.arguments[second].1) {
                        (Value::Int(x), Value::Int(y)) if x == y => {}
                        _ => break,
                    }
                }
                let Some(next) = smaller(current, bit) else {
                    continue;
                };
                if !in_bound(next, bounds[first])
                    || (second != first && !in_bound(next, bounds[second]))
                {
                    continue;
                }
                if failure.probes == cap {
                    return "probe_budget";
                }
                let mut candidate = failure.arguments.clone();
                candidate[first].1 = next;
                if second != first {
                    candidate[second].1 = next;
                }
                failure.probes += 1;
                match a.classify(f, candidate.clone()) {
                    Case::Failed(index, value) if index == failure.ordinal => {
                        failure.arguments = candidate;
                        failure.result = value;
                        failure.accepted += 1;
                    }
                    Case::Exhausted => return "step_budget",
                    Case::Unsupported(_) => return "unsupported",
                    _ => {}
                }
            }
        }
    }
    "pass_complete"
}

/// A new opt-in receipt, binding all requested bounds and search controls.
/// Product enumerates descending i64 domains and false/true bools, rightmost
/// parameter fastest. Range mode takes endpoints first, then seeded samples.
pub fn reduce_targeted(
    path: &Path,
    stable_id: &str,
    target: TargetedOptions<'_>,
) -> Result<String, Vec<Diagnostic>> {
    let TargetedOptions {
        seed,
        max_cases,
        max_probes,
        ranges,
        mode,
        coupled,
    } = target;
    let options =
        PropertyTestOptions::new(max_cases, 1, DEFAULT_MAX_BYTES, seed).map_err(|d| vec![d])?;
    if max_probes > MAX_PROBES {
        return Err(error("max probes exceeds limit"));
    }
    if ranges.len() > MAX_INPUTS {
        return Err(error("too many ranges"));
    }
    if mode == TargetedMode::Range && ranges.len() != 1 {
        return Err(error("range mode requires exactly one range"));
    }
    let canonical = patch::canonical_source_path(path)?;
    let snapshot = patch::read_source_snapshot(&canonical)?;
    let program = crate::check(snapshot.source(), path)?;
    let (index, f) = program
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.explicit_id && f.stable_id == stable_id)
        .ok_or_else(|| error("expected an explicit function ID"))?;
    if f.params.len() > MAX_INPUTS {
        return Err(error("property witness exceeds 64 parameters"));
    }
    let mut names = BTreeSet::new();
    for r in ranges {
        if r.min > r.max || !names.insert(r.parameter.as_str()) {
            return Err(error("invalid or duplicate range"));
        }
        if !f
            .params
            .iter()
            .any(|p| p.name == r.parameter && matches!(&p.ty, Type::I64))
        {
            return Err(error("range must name an i64 parameter"));
        }
    }
    let mut total: u64 = 1;
    if mode == TargetedMode::Product {
        for p in &f.params {
            let width = match &p.ty {
                Type::Bool => 2,
                Type::I64 => {
                    let r = ranges
                        .iter()
                        .find(|r| r.parameter == p.name)
                        .ok_or_else(|| error("product requires a range for each i64 parameter"))?;
                    let width = i128::from(r.max) - i128::from(r.min) + 1;
                    if width > 256 {
                        return Err(error("product range exceeds 256 values"));
                    }
                    width as u64
                }
                _ => {
                    return Err(error(
                        "product supports only bool and ranged i64 parameters",
                    ))
                }
            };
            total = total
                .checked_mul(width)
                .ok_or_else(|| error("product size overflow"))?;
        }
    }
    let bounds: Vec<_> = f
        .params
        .iter()
        .map(|p| {
            ranges
                .iter()
                .find(|r| r.parameter == p.name)
                .map(|r| (r.min, r.max))
        })
        .collect();
    let revision = graph::revision(&program);
    let mut a = Analyzer::new(&program);
    a.strict_nested = true;
    let mut streams: Vec<_> = (0..f.params.len())
        .map(|p| parameter_stream_seed(seed, index, p))
        .collect();
    let mut attempted = 0usize;
    let (mut passed, mut filtered, mut runtime) = (0usize, 0usize, 0usize);
    let mut first_nested = None;
    let mut observation = None;
    if let Some(reason) = Analyzer::admission(f).or_else(|| a.scan_function_contracts_and_body(f)) {
        observation = Some(json!({"outcome":"deferred","reason":reason}));
    } else {
        let count = if mode == TargetedMode::Product {
            (total.min(max_cases as u64)) as usize
        } else {
            max_cases
        };
        for i in 0..count {
            let mut product_index = i as u64;
            let mut env: Environment = Vec::with_capacity(f.params.len());
            // Decode in reverse, then restore parameter order.
            if mode == TargetedMode::Product {
                for p in f.params.iter().rev() {
                    let value = match &p.ty {
                        Type::Bool => {
                            let digit = product_index % 2;
                            product_index /= 2;
                            Value::Bool(digit != 0)
                        }
                        Type::I64 => {
                            let r = ranges
                                .iter()
                                .find(|r| r.parameter == p.name)
                                .expect("validated range");
                            let width = (i128::from(r.max) - i128::from(r.min) + 1) as u64;
                            let digit = product_index % width;
                            product_index /= width;
                            Value::Int((i128::from(r.max) - i128::from(digit)) as i64)
                        }
                        _ => unreachable!(),
                    };
                    env.push((p.name.clone(), value));
                }
                env.reverse();
            } else {
                for (p, stream) in f.params.iter().zip(&mut streams) {
                    let value = if let Some(r) = ranges.iter().find(|r| r.parameter == p.name) {
                        let width = (i128::from(r.max) - i128::from(r.min) + 1) as u128;
                        let offset = match i {
                            0 => 0,
                            1 => width - 1,
                            _ => u128::from(next_sample(stream)) % width,
                        };
                        Value::Int((i128::from(r.min) + offset as i128) as i64)
                    } else {
                        scalar_value(ScalarKind::of(&p.ty), stream, i)
                    };
                    env.push((p.name.clone(), value));
                }
            }
            attempted += 1;
            a.nested_failure = None;
            let case = a.classify(f, env.clone());
            if first_nested.is_none() {
                if let Some((id, clause)) = a.nested_failure {
                    first_nested =
                        Some(json!({"callee_id":id,"ensures_index":clause,"case_index":i}));
                }
            }
            match case {
                Case::Failed(ordinal, result) => {
                    let mut failure = Failure {
                        original: tuple(&env, result),
                        arguments: env,
                        result,
                        ordinal,
                        probes: 0,
                        accepted: 0,
                    };
                    let stop = reduce(&mut failure, &mut a, f, max_probes, &bounds, coupled);
                    observation = Some(
                        json!({"outcome":"counterexample","case_index":i,"ensures_index":ordinal,
                        "original":failure.original,"reduced":tuple(&failure.arguments,failure.result),
                        "probes":failure.probes,"accepted":failure.accepted,"stop":stop}),
                    );
                    break;
                }
                Case::Exhausted => {
                    observation = Some(json!({"outcome":"deferred","reason":"step_budget"}));
                    break;
                }
                Case::Unsupported(reason) => {
                    observation = Some(json!({"outcome":"deferred","reason":reason}));
                    break;
                }
                Case::Passed => passed += 1,
                Case::Filtered => filtered += 1,
                Case::Runtime(_) => runtime += 1,
            }
        }
    }
    let observation = with_nested(observation.unwrap_or_else(|| json!({"outcome":"no_counterexample_observed", "cases":attempted,"passed":passed,"filtered":filtered,"runtime":runtime,"ensures":f.ensures.len()})), &first_nested);
    let domains: Vec<_> = ranges
        .iter()
        .map(|r| json!({"parameter":r.parameter,"min":r.min.to_string(),"max":r.max.to_string()}))
        .collect();
    let report = json!({"schema":"semaprax.property-witness-targeted.v1","authority":"none",
        "source_sha256":source_digest(snapshot.source()),"revision":revision,"stable_id":stable_id,
        "seed":seed.to_string(),"max_cases":options.max_cases,"max_probes":max_probes,
        "mode":if mode == TargetedMode::Product {"product"} else {"range"},"ranges":domains,"coupled":coupled,
        "attempted":attempted,"total":if mode == TargetedMode::Product {Some(total.to_string())} else {None},
        "truncated":if mode == TargetedMode::Product {Some((attempted as u64) < total)} else {None},
        "steps":a.steps,"observation":observation}).to_string();
    patch::validate_source_unchanged(&canonical, path, &snapshot, &revision)?;
    if report.len() + 1 > DEFAULT_MAX_BYTES {
        return Err(error("property witness exceeds output limit"));
    }
    Ok(report)
}
