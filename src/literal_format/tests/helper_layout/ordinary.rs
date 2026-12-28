//! #3303. Separate, source-checked programs. No synthetic declaration enters
//! production. The ordinary worker is handwritten independently of the scan.
use super::{construct, Render, Step};
use crate::cleanup_plan::{
    CleanupTerminator, CleanupTransition as T, EdgeCondition, StatusCase, StorageId,
};
use crate::hir::{self, ResolvedExprKind as E, ResolvedFunction};
use crate::interpreter::{
    evaluate_resolved_profile_i64_entry, ResolvedEvaluationOutcome as Outcome,
    ResolvedFunctionProfile,
};
use crate::literal_format::moving_string_operands;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Form {
    Literal,
    Read,
    Take,
}

const WORKER: &str = r#"
@id("probe.join") fn joined(a:string, number:i64, b:string, byte:u8,
    count:usize, flag:bool, last:i64) -> string {
    let t0 = string_concat("", "é\u{0}{}");
    let t1 = string_concat(string_take(t0), string_take(a));
    let t2 = string_concat(string_take(t1), string_from_i64(number));
    let t3 = string_concat(string_take(t2), string_take(b));
    let t4 = string_concat(string_take(t3), string_from_i64(i64_from_u8(byte)));
    let t5 = string_concat(string_take(t4), string_from_usize(count));
    let t6 = string_concat(string_take(t5), if flag { "true" } else { "false" });
    string_concat(string_take(t6), string_from_i64(last))
}
"#;

fn source(form: Form, values: &str, output: Option<&str>) -> String {
    // Match the exact expected bytes without admitting effects or exporting
    // either helper. Failure is required before this check on the third row.
    let bytes = output.unwrap_or_default().len();
    let expected = output.unwrap_or_default().replace('\0', r"\u{0}");
    let worker = if form == Form::Literal { "" } else { WORKER };
    let start = match form {
        Form::Literal => r#"string_format("é\u{0}{{}}{}{}{}{}{}{}{}", a, n, b"#,
        Form::Read => "joined(a, n, b",
        Form::Take => "joined(string_take(a), n, string_take(b)",
    };
    format!(
        r#"module probe.ordinary;
{worker}
@id("probe.render") fn render(a:string, b:string, number:i64, byte:u8,
    count:usize, flag:bool, divisor:i64) -> string {{
    let mut n = number;
    {start}, byte, count, {{ n = 72; flag }}, n / divisor)
}}
@id("app.main") fn main() -> i64 {{
    let rendered = render("左", "🙂", {values});
    if string_len(rendered) == {bytes} && string_starts_with(rendered, "{expected}") {{ 0 }} else {{ 1 }}
}}
"#
    )
}

fn inspect(form: Form, f: &ResolvedFunction) {
    let E::Block { tail, .. } = &f.body.kind else {
        panic!()
    };
    let args = match &tail.kind {
        E::LiteralFormat { template, args } if form == Form::Literal => {
            let layout = construct(tail.id.as_str(), template, args).unwrap();
            assert_eq!(layout.steps[0], Step::EmptyAccumulator);
            assert_eq!(layout.steps[1], Step::Literal("é\0{}".to_owned()));
            let fields = [
                Render::TakeString,
                Render::Signed,
                Render::TakeString,
                Render::WidenByte,
                Render::Unsigned,
                Render::ChooseBool,
                Render::Signed,
            ];
            assert_eq!(layout.steps.len(), 17);
            for (i, render) in fields.into_iter().enumerate() {
                assert_eq!(
                    layout.steps[3 + i * 2],
                    Step::Field {
                        source_index: i + 1,
                        expression: args[i].id.as_str().to_owned(),
                        render,
                    }
                );
            }
            assert!(layout.steps[2..]
                .iter()
                .step_by(2)
                .all(|s| s == &Step::Join));
            args
        }
        E::Call {
            callee,
            args,
            type_arguments,
            instance: None,
        } if form != Form::Literal => {
            assert_eq!(callee.as_str(), "probe.join");
            assert!(type_arguments.is_empty());
            args
        }
        _ => panic!("wrong call form"),
    };
    assert_eq!(args.len(), 7);
    let p = &f.cleanup_plan;
    let transitions = || p.blocks.iter().flat_map(|b| &b.transitions);
    let mut groups = transitions().filter_map(|t| match t {
        T::CallCommit { call, arguments } if call == &tail.id => Some(arguments),
        _ => None,
    });
    let group = groups.next().unwrap();
    assert!(groups.next().is_none());
    assert_eq!(group.len(), 2);
    let moves = moving_string_operands(f);
    let mut originals = Vec::new();
    for (transfer, i) in group.iter().zip([0, 2]) {
        let arg = &args[i];
        let named = if form == Form::Take {
            crate::string_ops::take::operand(arg).unwrap()
        } else {
            arg
        };
        let E::Place(place) = &named.kind else {
            panic!()
        };
        let owner = StorageId::Value(place.root.clone());
        assert_eq!(moves.contains(&named.id), form != Form::Read);
        assert_eq!(
            transitions()
                .filter(|t| matches!(t,
                    T::Initialize { at, destination } if at == &named.id &&
                    destination.storage == StorageId::Temporary(named.id.clone())
                ))
                .count(),
            usize::from(form == Form::Read)
        );
        assert_eq!(transfer.parameter_index, i as u32);
        assert_eq!(
            transfer.source.storage,
            StorageId::CallArgument {
                call: tail.id.clone(),
                parameter_index: i as u32,
                value_expression: arg.id.clone()
            }
        );
        let staged = if form == Form::Literal {
            owner.clone()
        } else {
            StorageId::Temporary(arg.id.clone())
        };
        assert_eq!(
            transitions()
                .filter(|t| matches!(t, T::Transfer { at, source, destination }
            if at == &arg.id && source.storage == staged && destination == &transfer.source))
                .count(),
            1
        );
        if form == Form::Take {
            assert!(transitions().any(|t| matches!(t, T::Transfer { at, source, destination }
                if at == &named.id && source.storage == owner &&
                matches!(&destination.storage, StorageId::CallArgument { call, .. } if call == &arg.id))));
        }
        originals.push(owner);
    }
    // A failure in the last operand sees both staged epochs. A plain read
    // also leaves the original parameters live, unlike either moving form.
    let edge = p
        .edges
        .iter()
        .find(|e| {
            matches!(&e.condition,
        EdgeCondition::StatusNonzero(id) if id.expression == args[6].id)
        })
        .unwrap();
    let CleanupTerminator::Exit(exit) = &p.blocks[edge.to.0 as usize].terminator else {
        panic!()
    };
    let drops = &p.exits[exit.0 as usize].finalize_in_order;
    let mut expected = group
        .iter()
        .rev()
        .map(|t| &t.source.storage)
        .collect::<Vec<_>>();
    if form == Form::Read {
        expected.extend(originals.iter().rev());
    }
    assert!(drops.iter().map(|d| &d.source.storage).eq(expected));
}

#[test]
fn ordinary_worker_distinguishes_grouped_moves_from_cloned_reads() {
    for (values, output) in [
        (
            "-9223372036854775808, 255u8, 18446744073709551615usize, true, 8",
            Some("é\0{}左-9223372036854775808🙂25518446744073709551615true9"),
        ),
        (
            "9223372036854775807, 0u8, 0usize, false, -2",
            Some("é\0{}左9223372036854775807🙂00false-36"),
        ),
        ("7, 1u8, 2usize, false, 0", None),
    ] {
        let mut steps = Vec::new();
        for form in [Form::Literal, Form::Read, Form::Take] {
            let ast = crate::check(&source(form, values, output), "ordinary.spx").unwrap();
            let program = hir::resolve(&ast).unwrap();
            hir::validate(&program).unwrap();
            // Observe the actual cleanup replay through Drop on this thread.
            // Interpreter workers run on their own stacks. Their backing is
            // outside this observation, as are all compiled backends.
            let ((), heap) = crate::test_allocation_observer::measure_with_capacity(8192, || {
                crate::cleanup_plan::validate_program(&program).unwrap();
            });
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            let function = |id: &str| {
                program
                    .functions
                    .iter()
                    .find(|f| f.id.as_str() == id)
                    .unwrap()
            };
            inspect(form, function("probe.render"));
            if form != Form::Literal {
                let mut joins = 0;
                hir::function_value::walk(function("probe.join"), |e| match &e.kind {
                    E::LiteralFormat { .. } => panic!("worker used the dedicated operation"),
                    E::Call { callee, .. } if callee.as_str() == crate::string_ops::CONCAT_ID => {
                        joins += 1
                    }
                    _ => {}
                });
                assert_eq!(joins, 8);
            }
            let result = evaluate_resolved_profile_i64_entry(
                &program,
                "app.main",
                100_000,
                ResolvedFunctionProfile::OwnedData,
            )
            .unwrap();
            let outcome = match output {
                Some(_) => Outcome::ReturnedI64(0),
                None => Outcome::LanguageFailure(crate::runtime_status::normalize_arithmetic(
                    StatusCase::DivisionByZero,
                )),
            };
            assert_eq!(result.outcome, outcome);
            let work = result.steps_used;
            eprintln!("OPT3303 {form:?} {values} steps={work} cleanup_replay={heap:?}");
            steps.push(work);
        }
        if output.is_some() {
            assert!(steps[1] > steps[0] && steps[2] > steps[0]);
        }
    }
}
