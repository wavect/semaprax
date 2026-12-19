//! Evaluate the generator's typed tree directly, before it becomes source.
//! The sole shared vocabulary with the compiler lanes is their observation
//! format. In particular no production operator, binder or failure helper is used.
use super::grammar::{BinaryOp, Expr, Function, Module, Statement, Type};
use super::observe::{Finding, LaneReport, Observation};
use std::collections::BTreeMap;

pub(super) const MISMATCH: &str = "source_meaning_disagreement";
type Expected = BTreeMap<String, Observation>;
type Eval = Result<i128, Observation>;

// The grammar has lexical functions, no closures and no shadowing. An argument
// slot belongs to its own call frame even when caller and callee use p0.
use super::bindings::Frame;

fn fault(domain: &str, code: u32) -> Observation {
    Observation::Failed {
        domain: format!("semaprax.{domain}.v1"),
        code,
    }
}

fn binary(ty: Type, op: BinaryOp, a: i128, b: i128) -> Eval {
    use BinaryOp::*;
    let (min, max) = match ty {
        Type::I64 => (i128::from(i64::MIN), i128::from(i64::MAX)),
        Type::I32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
        Type::U8 => (0, 255),
        Type::Bool => (0, 1),
    };
    // Two in-range operands always fit in i128, including i64::MIN / -1.
    let (value, code) = match op {
        Add => (a + b, 1),
        Sub => (a - b, 2),
        Mul => (a * b, 3),
        Div if b == 0 => return Err(fault("arithmetic", 4)),
        Div => (a / b, 5),
        Rem if b == 0 => return Err(fault("arithmetic", 6)),
        Rem if a == min && b == -1 => return Err(fault("arithmetic", 7)),
        Rem => return Ok(a % b),
        Lt => return Ok(i128::from(a < b)),
        Le => return Ok(i128::from(a <= b)),
        Gt => return Ok(i128::from(a > b)),
        Ge => return Ok(i128::from(a >= b)),
        Eq => return Ok(i128::from(a == b)),
        Ne => return Ok(i128::from(a != b)),
        And | Or => return Ok(b), // the caller already short-circuited
    };
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(fault("arithmetic", code))
    }
}

fn invalid() -> Observation {
    // Deleting a binding during shrinking may invalidate a candidate.
    Observation::Aborted {
        detail: "invalid generated binding".into(),
    }
}

fn eval(module: &Module, env: &Frame, expr: &Expr) -> Eval {
    let read = |child| eval(module, env, child);
    match expr {
        Expr::IntLiteral(_, n) => Ok(i128::from(*n)),
        Expr::BoolLiteral(b) => Ok(i128::from(*b)),
        Expr::Variable(_, name) => env.get(name).copied().ok_or_else(invalid),
        Expr::Not(x) => Ok(1 - read(x)?),
        Expr::Conditional {
            condition,
            consequent,
            alternative,
            ..
        } => {
            if read(condition)? == 1 {
                read(consequent)
            } else {
                read(alternative)
            }
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            let a = read(left)?;
            match (op, a) {
                (BinaryOp::And, 0) | (BinaryOp::Or, 1) => Ok(a),
                _ => binary(left.result_type(), *op, a, read(right)?),
            }
        }
        Expr::Call {
            callee, arguments, ..
        } => {
            let function = module
                .helpers
                .iter()
                .find(|f| f.index == *callee)
                .ok_or_else(invalid)?;
            let args = arguments.iter().map(read).collect::<Result<Vec<_>, _>>()?;
            call(module, function, args)
        }
    }
}

fn call(module: &Module, f: &Function, args: Vec<i128>) -> Eval {
    if args.len() != f.parameters.len() {
        return Err(invalid());
    }
    let mut env = Frame::new(f, args);
    if let Some(pre) = &f.requires {
        if eval(module, &env, pre)? == 0 {
            return Err(fault("contract", 1));
        }
    }
    for statement in &f.body {
        match statement {
            Statement::Let { name, value, .. } | Statement::Assign { name, value } => {
                let v = eval(module, &env, value)?;
                env.insert(name.clone(), v);
            }
            Statement::While {
                counter,
                bound,
                accumulator,
                step,
            } => {
                env.insert(counter.clone(), i128::from(*bound));
                for remaining in (1..=*bound).rev() {
                    let v = eval(module, &env, step)?;
                    env.insert(accumulator.clone(), v);
                    env.insert(counter.clone(), i128::from(remaining - 1));
                }
            }
        }
    }
    let result = eval(module, &env, &f.tail)?;
    if let Some(post) = &f.ensures {
        env.insert("result".into(), result);
        if eval(module, &env, post)? == 0 {
            return Err(fault("contract", 2));
        }
    }
    Ok(result)
}

pub(super) fn evaluate(module: &Module) -> Expected {
    module
        .cases
        .iter()
        .map(|f| {
            let answer = match call(module, f, vec![]) {
                Ok(v) => Observation::Returned {
                    scalar: f.result.keyword(),
                    value: if f.result == Type::Bool {
                        (v == 1).to_string()
                    } else {
                        v.to_string()
                    },
                },
                Err(failure) => failure,
            };
            (f.stable_id.clone(), answer)
        })
        .collect()
}

pub(super) fn compare(expected: &Expected, lane: &LaneReport) -> Vec<Finding> {
    let Some(rows) = lane.observations() else {
        // Availability and missing lanes are handled by observe::compare.
        return vec![];
    };
    expected
        .iter()
        .filter(|(id, answer)| rows.get(*id) != Some(*answer))
        .map(|(id, answer)| Finding {
            class: MISMATCH,
            case: Some(id.clone()),
            lane: Some(lane.lane),
            expected: answer.render(),
            observed: rows
                .get(id)
                .map_or_else(|| "missing case".to_owned(), Observation::render),
        })
        .collect()
}

#[test]
fn arithmetic_limits_and_order_are_independent_of_host_width() {
    use BinaryOp::*;
    assert_eq!(
        binary(Type::I32, Div, i32::MIN.into(), -1),
        Err(fault("arithmetic", 5))
    );
    assert_eq!(
        binary(Type::I64, Rem, i64::MIN.into(), -1),
        Err(fault("arithmetic", 7))
    );
    assert_eq!(binary(Type::U8, Sub, 0, 1), Err(fault("arithmetic", 2)));
    assert_eq!(
        binary(Type::I64, Mul, i64::MAX.into(), 2),
        Err(fault("arithmetic", 3))
    );
    assert_eq!(binary(Type::I32, Rem, -5, 2), Ok(-1));
}

fn binding_module(first: &str, second: &str) -> Module {
    use Type::I64;
    let variable = |name: &str| Expr::Variable(I64, name.to_owned());
    let predicate = |op, left, right| {
        Some(Expr::Binary {
            result: Type::Bool,
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    };
    let helper = Function {
        index: 0,
        name: "helper0".into(),
        stable_id: "bind.project".into(),
        parameters: vec![(first.into(), I64), (second.into(), I64)],
        requires: predicate(BinaryOp::Ge, variable(first), Expr::IntLiteral(I64, 0)),
        ensures: predicate(BinaryOp::Eq, variable("result"), variable(first)),
        result: I64,
        body: vec![],
        tail: variable(first),
    };
    let case = Function {
        index: 1,
        name: "sample".into(),
        stable_id: "bind.sample".into(),
        parameters: vec![],
        result: I64,
        requires: None,
        ensures: None,
        body: vec![],
        tail: Expr::Call {
            result: I64,
            callee: 0,
            arguments: vec![Expr::IntLiteral(I64, 7), Expr::IntLiteral(I64, 3)],
        },
    };
    Module {
        seed: 0xb1ad,
        module_name: "test.bind".into(),
        helpers: vec![helper],
        cases: vec![case],
    }
}

#[test]
fn parameter_slots_and_contracts_survive_alpha_renaming_and_grouping() {
    let root = super::temporary_root("oracle-bindings");
    std::fs::create_dir_all(&root).unwrap();
    let expected = evaluate(&binding_module("p0", "p1"));
    for (a, b) in [("p0", "p1"), ("p1", "p0")] {
        let module = binding_module(a, b);
        assert_eq!(evaluate(&module), expected);
        let source = module
            .render()
            .replace(&format!("    {a}\n"), &format!("    (({a}))\n"));
        let path = root.join("alpha.spx");
        let program = semaprax::parse(&source, &path).unwrap();
        for text in [source, semaprax::format::canonical(&program)] {
            std::fs::write(&path, &text).unwrap();
            let parsed = semaprax::parse(&text, &path).unwrap();
            let graph: serde_json::Value =
                serde_json::from_str(&semaprax::graph::to_json(&parsed).unwrap()).unwrap();
            let node = graph["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["id"] == "bind.project")
                .unwrap();
            let param = &node["params"][0]["id"];
            assert!(param.is_string() && node["result_id"].is_string());
            assert_ne!(param, &node["params"][1]["id"]);
            assert_eq!(param, &node["requires_graph"][0]["left"]["place"]["root"]);
            assert_eq!(param, &node["ensures_graph"][0]["right"]["place"]["root"]);
            assert_eq!(
                node["result_id"],
                node["ensures_graph"][0]["left"]["place"]["root"]
            );
            assert_eq!(param, &node["body"]["tail"]["place"]["root"]);
            let (lane, _) = super::observe::observe_interpreter(
                &super::case_set(&module),
                &path,
                super::MAX_STEPS,
            );
            assert_eq!(lane.observations(), Some(&expected));
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn source_oracle_catches_shared_faults_before_backend_divergence() {
    let root = super::temporary_root("oracle-shared-fault");
    for mutation in ["wrong-slot", "inverted", "eager"] {
        let mut module = if mutation == "eager" {
            super::lazy_checked_failure_module()
        } else {
            binding_module("p0", "p1")
        };
        // Freeze the intended program before injecting the same bad lowering
        // into the source consumed by every production lane.
        let expected = evaluate(&module);
        match mutation {
            "wrong-slot" => module.helpers[0].tail = Expr::Variable(Type::I64, "p1".into()),
            "inverted" => {
                let Some(Expr::Binary { op, .. }) = &mut module.helpers[0].requires else {
                    unreachable!()
                };
                *op = BinaryOp::Lt;
            }
            _ => {
                let Expr::Binary { right, .. } = &module.cases[0].tail else {
                    unreachable!()
                };
                module.cases[0].tail = (**right).clone();
            }
        }
        let dir = root.join(mutation);
        std::fs::create_dir_all(&dir).unwrap();
        let observed = super::run_module(&module, &dir, super::Lanes::Every);
        assert!(
            observed.agrees(),
            "{mutation} {:?} {:?}",
            observed.frontend,
            observed.comparison.findings
        );
        assert!(observed.reference.observations().is_some());
        for lane in std::iter::once(&observed.reference).chain(&observed.lanes) {
            if lane.observations().is_some() {
                let findings = compare(&expected, lane);
                assert_eq!(findings.len(), 1, "{mutation} {:?}", lane.lane);
                assert_eq!(findings[0].class, MISMATCH);
            }
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn disputed_slot_is_preserved_even_if_a_wrong_read_returns_the_same_value() {
    let a = binding_module("p0", "p1");
    let b = binding_module("p1", "p0");
    assert!(super::bindings::retains(&a, &b, "bind.sample"));
    let mut wrong = b.clone();
    wrong.helpers[0].tail = Expr::Variable(Type::I64, "p0".into());
    assert!(!super::bindings::retains(&a, &wrong, "bind.sample"));
    if let Expr::Call { arguments, .. } = &mut wrong.cases[0].tail {
        arguments[1] = arguments[0].clone();
    }
    assert_eq!(evaluate(&a), evaluate(&wrong));
}

#[test]
#[ignore = "explicit Z3, instantiated source obligations"]
fn instantiated_slot_obligations() {
    use semaprax::assurance_manifest::smt_discharge as smt;
    let solver = smt::provision_from_env().unwrap();
    let mut checked = 0;
    for (a, b) in [("p0", "p1"), ("p1", "p0")] {
        for swapped in [false, true] {
            let mut module = binding_module(a, b);
            if swapped {
                module.helpers[0].tail = Expr::Variable(Type::I64, b.into());
            }
            let truth = (-2..=2)
                .flat_map(|x| (-2..=2).map(move |y| (x, y)))
                .map(|(x, y)| {
                    // A failed requires excludes the input from the implication.
                    let answer = call(&module, &module.helpers[0], vec![x, y]);
                    (x, y, answer.is_ok() || answer == Err(fault("contract", 1)))
                })
                .collect::<Vec<_>>();
            let program = semaprax::parse(&module.render(), "binding.spx").unwrap();
            let f = program
                .functions
                .iter()
                .find(|f| f.stable_id == "bind.project")
                .unwrap();
            let enc = smt::translate_function(f).unwrap();
            let script = smt::render_postcondition_script(&enc, 0, 5000);
            let literal = |v: i128| {
                if v < 0 {
                    format!("(- {})", -v)
                } else {
                    v.to_string()
                }
            };
            for (x, y, valid) in truth {
                let pin = format!(
                    "(assert (= {} {}))\n(assert (= {} {}))\n(check-sat)",
                    enc.parameter_symbols[0].symbol,
                    literal(x),
                    enc.parameter_symbols[1].symbol,
                    literal(y)
                );
                let ground = script.replace("(check-sat)", &pin);
                match smt::run(&solver, &ground, &smt::RunLimits::default()) {
                    smt::Verdict::Unsat => assert!(valid),
                    smt::Verdict::Sat(_) => assert!(!valid),
                    v => panic!("unsupported ground query: {v:?}"),
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 100);
}
