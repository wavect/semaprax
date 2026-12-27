//! #3367. One closed, monomorphic site with direct parameter operands.
//! Only the generated source buffer is priced here. No declarations enter
//! the original program and neither HIR construction nor replay is prepaid.
use super::{construct, reference_scan, Layout, Piece, Render, Step};
use crate::ast::{ExprKind, Function, Type};
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::cleanup_plan::{CleanupTransition, StorageId};
use crate::hir::{self, ResolvedExprKind as E, ResolvedFunction};
use crate::interpreter::{
    evaluate_resolved_profile_i64_entry, ResolvedEvaluationOutcome, ResolvedFunctionProfile,
};
use crate::test_allocation_observer::{measure, Metrics};
use std::fmt::{self, Write};

mod retained;

struct Count(usize);
impl Write for Count {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.checked_add(text.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}

// The production canonical printer uses temporary Strings. Keep those
// allocations in the independent oracle, outside both generation passes.
fn quote(out: &mut impl Write, text: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in text.chars() {
        match c {
            '"' | '\\' => write!(out, "\\{c}")?,
            c if c.is_control() => write!(out, "\\u{{{:x}}}", c as u32)?,
            _ => out.write_char(c)?,
        }
    }
    out.write_char('"')
}

struct Site<'a> {
    layout: &'a Layout,
    caller: &'a ResolvedFunction,
    before: &'a str,
    after: &'a str,
    name: &'a str,
    id: &'a str,
}

impl Site<'_> {
    fn write(&self, out: &mut impl Write) -> fmt::Result {
        let E::Block { tail, .. } = &self.caller.body.kind else {
            return Err(fmt::Error);
        };
        let E::LiteralFormat { args, .. } = &tail.kind else {
            return Err(fmt::Error);
        };
        let [Step::EmptyAccumulator, steps @ ..] = self.layout.steps.as_slice() else {
            return Err(fmt::Error);
        };
        if self.layout.site.0 != tail.id.as_str() || steps.is_empty() || steps.len() % 2 != 0 {
            return Err(fmt::Error);
        }
        write!(out, "{}{}(", self.before, self.name)?;
        let mut n = 0;
        for step in steps {
            if let Step::Field {
                source_index,
                expression,
                render,
            } = step
            {
                let arg = args.get(n).ok_or(fmt::Error)?;
                let E::Place(place) = &arg.kind else {
                    return Err(fmt::Error);
                };
                let p = self
                    .caller
                    .params
                    .iter()
                    .find(|p| p.id == place.root)
                    .ok_or(fmt::Error)?;
                if *source_index != n + 1
                    || expression != arg.id.as_str()
                    || !place.projections.is_empty()
                    || super::render(arg).as_ref() != Some(render)
                {
                    return Err(fmt::Error);
                }
                if n != 0 {
                    out.write_char(',')?;
                }
                if *render == Render::TakeString {
                    write!(out, "string_take({})", p.name)?;
                } else {
                    out.write_str(&p.name)?;
                }
                n += 1;
            }
        }
        if n != args.len() {
            return Err(fmt::Error);
        }
        write!(
            out,
            "){}\n@id(\"{}\") fn {}(",
            self.after, self.id, self.name
        )?;
        for step in steps {
            if let Step::Field {
                source_index: i,
                render,
                ..
            } = step
            {
                if *i != 1 {
                    out.write_char(',')?;
                }
                let ty = match render {
                    Render::TakeString => "string",
                    Render::Signed => "i64",
                    Render::WidenByte => "u8",
                    Render::Unsigned => "usize",
                    Render::ChooseBool => "bool",
                };
                write!(out, "p{i}:{ty}")?;
            }
        }
        out.write_str(")->string {")?;
        for (i, pair) in steps.chunks_exact(2).enumerate() {
            let [piece, Step::Join] = pair else {
                return Err(fmt::Error);
            };
            if i + 1 < steps.len() / 2 {
                write!(out, "let t{i}=")?;
            }
            out.write_str("string_concat(")?;
            if i == 0 {
                out.write_str("\"\",")?;
            } else {
                write!(out, "string_take(t{}),", i - 1)?;
            }
            match piece {
                Step::Literal(text) => quote(out, text)?,
                Step::Field {
                    source_index: j,
                    render,
                    ..
                } => match render {
                    Render::TakeString => write!(out, "string_take(p{j})")?,
                    Render::Signed => write!(out, "string_from_i64(p{j})")?,
                    Render::WidenByte => write!(out, "string_from_i64(i64_from_u8(p{j}))")?,
                    Render::Unsigned => write!(out, "string_from_usize(p{j})")?,
                    Render::ChooseBool => write!(out, "if p{j} {{\"true\"}} else {{\"false\"}}")?,
                },
                _ => return Err(fmt::Error),
            }
            out.write_str(if i + 1 < steps.len() / 2 { ");" } else { ")" })?;
        }
        out.write_str("}\n")
    }

    fn generate(&self) -> Option<String> {
        let mut size = Count(0);
        self.write(&mut size).ok()?;
        if !reserve_active_required(size.0) {
            return None;
        }
        let mut text = String::new();
        text.try_reserve_exact(size.0).ok()?;
        self.write(&mut text).ok()?;
        assert_eq!(text.len(), size.0);
        Some(text)
    }
}

// Derive the entire expected program from the original AST, independently
// of Layout, HIR identities, the byte scanner and the streaming writer.
fn oracle(f: &Function, before: &str, after: &str) -> String {
    let expected = reference_source(f, before, after, "worker2", "probe.2");
    crate::format::canonical(&crate::check(&expected, "oracle.spx").unwrap())
}

fn reference_source(f: &Function, before: &str, after: &str, worker: &str, id: &str) -> String {
    let ExprKind::Block { tail, .. } = &f.body.kind else {
        panic!()
    };
    let ExprKind::Call { name, args, .. } = &tail.kind else {
        panic!()
    };
    assert_eq!(name, "string_format");
    let ExprKind::String(template) = &args[0].kind else {
        panic!()
    };
    let mut params = Vec::new();
    let mut inputs = Vec::new();
    let mut terms = Vec::new();
    for piece in reference_scan(template).unwrap() {
        let term = match piece {
            Piece::Literal(text) => crate::format::canonical_string(&text),
            Piece::Field => {
                let i = inputs.len() + 1;
                let ExprKind::Var(v) = &args[i].kind else {
                    panic!()
                };
                let p = f.params.iter().find(|p| &p.name == v).unwrap();
                let (ty, value) = match p.ty {
                    Type::String => ("string", format!("string_take(p{i})")),
                    Type::I64 => ("i64", format!("string_from_i64(p{i})")),
                    Type::U8 => ("u8", format!("string_from_i64(i64_from_u8(p{i}))")),
                    Type::Usize => ("usize", format!("string_from_usize(p{i})")),
                    Type::Bool => (
                        "bool",
                        format!("if p{i} {{ \"true\" }} else {{ \"false\" }}"),
                    ),
                    _ => panic!(),
                };
                inputs.push(if p.ty == Type::String {
                    format!("string_take({v})")
                } else {
                    v.clone()
                });
                params.push(format!("p{i}: {ty}"));
                value
            }
        };
        terms.push(term);
    }
    assert_eq!(inputs.len() + 1, args.len());
    let mut expected = format!(
        "{before}{worker}({}){after}\n@id(\"{id}\") fn {worker}({}) -> string {{\n",
        inputs.join(", "),
        params.join(", ")
    );
    let mut lhs = "\"\"".to_string();
    for (i, term) in terms.iter().enumerate() {
        let join = format!("string_concat({lhs}, {term})");
        if i == terms.len() - 1 {
            writeln!(expected, "{join}").unwrap();
        } else {
            writeln!(expected, "let t{i} = {join};").unwrap();
            lhs = format!("string_take(t{i})");
        }
    }
    expected.push('}');
    expected
}

fn observe(site: &Site<'_>) -> String {
    let text = site.generate().unwrap();
    let exact = text.len();
    let (((), heap), failed, used, first) = with_limit_usage_refusal(exact, || {
        measure(|| {
            let actual = site.generate().unwrap();
            assert_eq!(actual, text);
            drop(std::hint::black_box(actual));
        })
    });
    assert_eq!((failed, used, first), (false, exact, None));
    assert!(!heap.invalid);
    assert_eq!(
        (heap.allocated, heap.highwater, heap.freed),
        (exact, exact, exact)
    );
    assert_eq!((heap.live, heap.reallocations), (0, 0));
    let (((), denied), failed, used, first) = with_limit_usage_refusal(exact - 1, || {
        measure(|| {
            assert!(site.generate().is_none());
            assert!(!reserve_active_required(1));
        })
    });
    assert!(failed);
    assert_eq!(used, 0);
    let first = first.unwrap();
    assert_eq!((first.requested, first.remaining), (exact, exact - 1));
    assert_eq!(denied, Metrics::default());
    eprintln!("OPT3367 generated source bytes={exact} heap={heap:?}");
    text
}

fn execute(program: &hir::ResolvedProgram) {
    hir::validate(program).unwrap();
    crate::cleanup_plan::validate_program(program).unwrap();
    let result = evaluate_resolved_profile_i64_entry(
        program,
        "app.main",
        100_000,
        ResolvedFunctionProfile::OwnedData,
    )
    .unwrap();
    assert_eq!(result.outcome, ResolvedEvaluationOutcome::ReturnedI64(0));
}

fn inspect_commit(caller: &ResolvedFunction, worker: &ResolvedFunction) {
    let E::Block { tail, .. } = &caller.body.kind else {
        panic!()
    };
    let E::Call {
        callee,
        args,
        instance: None,
        type_arguments,
    } = &tail.kind
    else {
        panic!()
    };
    assert!(type_arguments.is_empty());
    assert_eq!(callee, &worker.id);
    assert_eq!(callee.as_str(), "probe.2");
    assert_eq!(worker.name, "worker2");
    assert_eq!(args.len(), worker.params.len());
    for (arg, param) in args.iter().zip(&worker.params) {
        assert_eq!(arg.ty, param.ty);
        assert_eq!(arg.ownership, param.ownership);
    }
    let groups = caller
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|b| &b.transitions)
        .filter_map(|t| match t {
            CleanupTransition::CallCommit { call, arguments } if call == &tail.id => {
                Some(arguments)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    if args.is_empty() {
        assert!(groups.iter().all(|g| g.is_empty()));
        return;
    }
    let [group] = groups.as_slice() else {
        panic!("expected exactly one commit")
    };
    assert_eq!(group.len(), 2);
    for (t, index) in group.iter().zip([0usize, 2]) {
        assert_eq!(t.parameter_index, index as u32);
        assert_eq!(
            t.source.storage,
            StorageId::CallArgument {
                call: tail.id.clone(),
                parameter_index: index as u32,
                value_expression: args[index].id.clone()
            }
        );
        let named = crate::string_ops::take::operand(&args[index]).unwrap();
        let E::Place(place) = &named.kind else {
            panic!()
        };
        assert_eq!(place.root, caller.params[index].id);
    }
}

#[test]
fn generated_worker_prepays_source_and_replays_against_authored_fields() {
    let cases = [
        ("", ""),
        (r#""左", -9223372036854775808, "🙂", 255u8, 18446744073709551615usize, true, 9223372036854775807"#,
            "é\0\"\\\n\r\t{}左:-9223372036854775808|🙂:255:18446744073709551615:true:9223372036854775807終"),
        (r#""", 0, "q", 0u8, 0usize, false, -1"#,
            "é\0\"\\\n\r\t{}:0|q:0:0:false:-1終"),
    ];
    for (values, output) in cases {
        let (params, call) = if values.is_empty() {
            ("", r#"string_format("")"#)
        } else {
            (
                "a:string,n:i64,b:string,byte:u8,count:usize,flag:bool,last:i64",
                r#"string_format("é\u{0}\"\\\n\r\t{{}}{}:{}|{}:{}:{}:{}:{}終", a,n,b,byte,count,flag,last)"#,
            )
        };
        // One declaration obstructs the first name and the second ID.
        let before = format!("module probe.generated;\n@id(\"probe.1\") fn worker0()->string {{ \"\" }}\n@id(\"probe.render\") fn render({params})->string {{ ");
        let after = format!(" }}\n@id(\"app.main\") fn main()->i64 {{ let got = render({values}); if string_len(got) == {} && string_starts_with(got, {}) {{0}} else {{1}} }}\n",
            output.len(), crate::format::canonical_string(output));
        let original = format!("{before}{call}{after}");
        let ast = crate::check(&original, "literal.spx").unwrap();
        let program = hir::resolve(&ast).unwrap();
        execute(&program);
        let (name, id) = [
            ("worker0", "probe.0"),
            ("worker1", "probe.1"),
            ("worker2", "probe.2"),
        ]
        .into_iter()
        .find(|&(name, id)| {
            !original.contains(name) && ast.functions.iter().all(|f| f.stable_id != id)
        })
        .unwrap();
        assert_eq!((name, id), ("worker2", "probe.2"));
        let caller = program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "probe.render")
            .unwrap();
        let E::Block { tail, .. } = &caller.body.kind else {
            panic!()
        };
        let E::LiteralFormat { template, args } = &tail.kind else {
            panic!()
        };
        let layout = construct(tail.id.as_str(), template, args).unwrap();
        let generated = observe(&Site {
            layout: &layout,
            caller,
            before: &before,
            after: &after,
            name,
            id,
        });
        let expected = oracle(
            ast.functions.iter().find(|f| f.name == "render").unwrap(),
            &before,
            &after,
        );
        let replay = |text: &str| {
            let parsed = crate::check(text, "worker.spx").unwrap();
            let checked = hir::resolve(&parsed).unwrap();
            hir::validate(&checked).unwrap();
            let canonical = crate::format::canonical(&parsed) == expected;
            // Each existing source forgery must also fail the independent typed comparison.
            if !canonical {
                retained::reject(&ast, &program, &checked);
            }
            canonical.then_some(checked)
        };
        let checked = replay(&generated).unwrap();
        retained::observe(&ast, &program, &checked);
        let find = |id: &str| {
            checked
                .functions
                .iter()
                .find(|f| f.id.as_str() == id)
                .unwrap()
        };
        let worker = find("probe.2");
        inspect_commit(find("probe.render"), worker);
        let mut joins = 0;
        hir::function_value::walk(worker, |e| match &e.kind {
            E::LiteralFormat { .. } => panic!("worker retained the intrinsic"),
            E::Call { callee, .. } if callee.as_str() == crate::string_ops::CONCAT_ID => joins += 1,
            _ => {}
        });
        assert_eq!(joins, reference_scan(template).unwrap().len());
        execute(&checked);

        // These are also ordinary well-typed programs. In particular adding a
        // redundant concatenation cannot be detected from the result alone.
        assert!(replay(&generated.replacen(
            "string_concat(\"\",",
            "string_concat(string_concat(\"\",\"\"),",
            1
        ))
        .is_none());
        if args.is_empty() {
            assert!(replay(&generated.replacen("worker2()", "worker0()", 1)).is_none());
        } else {
            let swapped = generated
                .replace("string_take(p1)", "string_take(SWAP)")
                .replace("string_take(p3)", "string_take(p1)")
                .replace("string_take(SWAP)", "string_take(p3)");
            assert!(replay(&swapped).is_none());
            assert!(replay(&generated.replace("if p6", "if !p6")).is_none());
            assert!(
                replay(&generated.replace("string_from_i64(p7)", "string_from_i64(p2)")).is_none()
            );
            assert!(replay(&generated.replacen(
                "string_take(a),n,string_take(b)",
                "string_take(b),n,string_take(a)",
                1
            ))
            .is_none());
        }
    }
}
