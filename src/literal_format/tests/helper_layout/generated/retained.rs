//! #3377. Nonpublishing comparison for the closed #3367 fixture. The input
//! AST and its original HIR are trusted results of checking the same source.
//! A candidate must separately pass ordinary HIR and cleanup validation.
//! Never reuse its text, the generator's Layout, or a candidate-supplied ID
//! as the specification of the worker.
use super::{measure, with_limit_usage_refusal, CleanupTransition, ExprKind, Metrics, StorageId};
use crate::ast::Program;
use crate::hir::{
    self, OwnershipMode as O, ResolvedExpr as Expr, ResolvedExprKind as E,
    ResolvedFunction as Function, ResolvedProgram, ResolvedStatement as Statement,
    ResolvedType as T, ValueId,
};
use crate::string_ops as op;

fn call<'a>(expr: &'a Expr, target: &str) -> Option<&'a [Expr]> {
    match &expr.kind {
        E::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } if callee.as_str() == target && type_arguments.is_empty() => Some(args),
        _ => None,
    }
}

fn direct(expr: &Expr, root: &ValueId) -> bool {
    matches!(&expr.kind, E::Place(p) if p.projections.is_empty() && &p.root == root)
}

fn taken(expr: &Expr, root: &ValueId) -> bool {
    op::take::operand(expr).is_some_and(|e| direct(e, root))
}

fn block(expr: &Expr) -> Option<&Expr> {
    match &expr.kind {
        E::Block { statements, tail } if statements.is_empty() => Some(tail),
        _ => None,
    }
}

fn literal(expr: &Expr, expected: &str) -> bool {
    matches!(&expr.kind, E::String(text) if text == expected)
}

fn field(piece: &Expr, ty: &T, root: &ValueId) -> Option<()> {
    match ty {
        T::String => taken(piece, root),
        T::I64 => matches!(call(piece, op::FROM_I64_ID)?, [arg] if direct(arg, root)),
        T::Usize => matches!(call(piece, op::FROM_USIZE_ID)?, [arg] if direct(arg, root)),
        T::U8 => {
            let [widen] = call(piece, op::FROM_I64_ID)? else {
                return None;
            };
            matches!(call(widen, op::I64_FROM_U8_ID)?, [arg] if direct(arg, root))
        }
        T::Bool => {
            let E::If {
                condition,
                then_branch,
                else_branch,
            } = &piece.kind
            else {
                return None;
            };
            direct(condition, root)
                && literal(block(then_branch)?, "true")
                && literal(block(else_branch)?, "false")
        }
        _ => false,
    }
    .then_some(())
}

// Match one maximal non-field run, comparing escaped braces directly with
// the stored UTF-8 bytes. The empty template has one empty literal join.
fn run<'a>(mut input: &'a [u8], piece: &Expr) -> Option<&'a [u8]> {
    let E::String(text) = &piece.kind else {
        return None;
    };
    let mut actual = text.bytes();
    while let Some((&byte, rest)) = input.split_first() {
        if input.starts_with(b"{}") {
            break;
        }
        input = if matches!(byte, b'{' | b'}') {
            rest.strip_prefix(&[byte])?
        } else {
            rest
        };
        (actual.next() == Some(byte)).then_some(())?;
    }
    actual.next().is_none().then_some(input)
}

fn numbered(name: &str, prefix: char, index: usize) -> bool {
    name.strip_prefix(prefix).is_some_and(|digits| {
        (digits == "0" || !digits.starts_with('0'))
            && digits.bytes().all(|b| b.is_ascii_digit())
            && digits.parse::<usize>() == Ok(index)
    })
}

fn body(worker: &Function, template: &str) -> Option<()> {
    let E::Block { statements, tail } = &worker.body.kind else {
        return None;
    };
    let mut input = template.as_bytes();
    let mut params = worker.params.iter();
    let mut previous = None;
    for i in 0..=statements.len() {
        let (expr, next) = match statements.get(i) {
            Some(Statement::Let {
                binding,
                mutable: false,
                value,
                ..
            }) if numbered(&binding.name, 't', i)
                && binding.ty == T::String
                && binding.ownership == O::Own =>
            {
                (value, Some(&binding.id))
            }
            None => (tail.as_ref(), None),
            _ => return None,
        };
        let [left, piece] = call(expr, op::CONCAT_ID)? else {
            return None;
        };
        match previous {
            None if literal(left, "") => {}
            Some(root) if taken(left, root) => {}
            _ => return None,
        }
        previous = next;
        if let Some(rest) = input.strip_prefix(b"{}") {
            let param = params.next()?;
            field(piece, &param.ty, &param.id)?;
            input = rest;
        } else {
            if input.is_empty() && i != 0 {
                return None;
            }
            input = run(input, piece)?;
        }
    }
    (input.is_empty() && params.next().is_none()).then_some(())
}

fn grouped(caller: &Function, site: &Expr, args: &[Expr]) -> Option<()> {
    let mut groups = caller
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|b| &b.transitions)
        .filter_map(|transition| match transition {
            CleanupTransition::CallCommit { call, arguments } if *call == site.id => {
                Some(arguments)
            }
            _ => None,
        });
    let mut transfers = groups.next()?.iter();
    for (index, arg) in args
        .iter()
        .enumerate()
        .filter(|(_, arg)| arg.ty == T::String)
    {
        let transfer = transfers.next()?;
        let StorageId::CallArgument {
            call,
            parameter_index,
            value_expression,
        } = &transfer.source.storage
        else {
            return None;
        };
        if *call != site.id
            || !transfer.source.projections.is_empty()
            || *value_expression != arg.id
            || *parameter_index != u32::try_from(index).ok()?
            || transfer.parameter_index != *parameter_index
        {
            return None;
        }
    }
    (transfers.next().is_none() && groups.next().is_none()).then_some(())
}

fn lookup<'a>(program: &'a ResolvedProgram, id: &str) -> Option<&'a Function> {
    let f = program.functions.iter().find(|f| f.id.as_str() == id)?;
    (program.declarations.function_id(&f.name) == Some(&f.id)).then_some(f)
}

fn plain(f: &Function) -> bool {
    f.return_type == T::String
        && f.effects.is_empty()
        && f.yields.is_none()
        && f.requires.is_empty()
        && f.ensures.is_empty()
}

fn compare(ast: &Program, original: &ResolvedProgram, received: &ResolvedProgram) -> Option<()> {
    // The test namespace has three candidates. Resolve both collisions from the
    // checked original inventory, independently of generated declaration order.
    let old = &original.declarations;
    let new = &received.declarations;
    let (name, id) = [
        ("worker0", "probe.0"),
        ("worker1", "probe.1"),
        ("worker2", "probe.2"),
    ]
    .into_iter()
    .find(|&(name, id)| {
        old.function_id(name).is_none() && old.declarations().all(|d| d.id.as_str() != id)
    })?;
    if received.module != original.module
        || received.entrypoint != original.entrypoint
        || received.permits != original.permits
        || !received.interfaces.is_empty()
        || !received.agents.is_empty()
        || !received.function_templates.is_empty()
        || !received.function_instances.is_empty()
        || received.functions.len() != original.functions.len().checked_add(1)?
        || new.declarations().len() != old.declarations().len().checked_add(1)?
        || old
            .declarations()
            .any(|d| new.declaration(&d.id) != Some(d))
        || original
            .functions
            .iter()
            .any(|f| new.function_id(&f.name) != Some(&f.id))
    {
        return None;
    }
    let worker = lookup(received, id)?;
    let declaration = new.declaration(&worker.id)?;
    if worker.name != name
        || declaration.id != worker.id
        || declaration.name != name
        || declaration.kind != hir::DeclarationKind::Function
        || declaration.identity_origin != hir::IdentityOrigin::Explicit
        || declaration.owner.is_some()
        || worker
            .params
            .iter()
            .enumerate()
            .any(|(i, p)| !numbered(&p.name, 'p', i + 1))
        || !plain(worker)
    {
        return None;
    }

    let authored = ast
        .functions
        .iter()
        .find(|f| f.stable_id == "probe.render")?;
    let ExprKind::Block { statements, tail } = &authored.body.kind else {
        return None;
    };
    let ExprKind::Call {
        name,
        args,
        type_arguments,
    } = &tail.kind
    else {
        return None;
    };
    let (first, vars) = args.split_first()?;
    let ExprKind::String(template) = &first.kind else {
        return None;
    };
    let prior = lookup(original, &authored.stable_id)?;
    let site = block(&prior.body)?;
    let E::LiteralFormat {
        template: decoded,
        args: inputs,
    } = &site.kind
    else {
        return None;
    };
    let caller = lookup(received, &authored.stable_id)?;
    let replacement = block(&caller.body)?;
    let actual = call(replacement, id)?;
    if !statements.is_empty()
        || name != "string_format"
        || !type_arguments.is_empty()
        || template != decoded
        || site.id != replacement.id
        || !plain(caller)
        || !plain(prior)
        || prior.params.len() != caller.params.len()
        || prior.params.iter().zip(&caller.params).any(|(a, b)| {
            a.id != b.id || a.name != b.name || a.ty != b.ty || a.ownership != b.ownership
        })
        || vars.len() != inputs.len()
        || vars.len() != actual.len()
        || vars.len() != worker.params.len()
        || vars.len() > crate::literal_format::MAX_FIELDS
    {
        return None;
    }
    for (((var, input), arg), param) in vars.iter().zip(inputs).zip(actual).zip(&worker.params) {
        let ExprKind::Var(v) = &var.kind else {
            return None;
        };
        let source = prior.params.iter().find(|p| &p.name == v)?;
        if !direct(input, &source.id)
            || source.ty != param.ty
            || source.ownership != param.ownership
            || arg.ty != param.ty
            || arg.ownership != param.ownership
        {
            return None;
        }
        if source.ty == T::String {
            taken(arg, &source.id).then_some(())?;
        } else {
            direct(arg, &source.id).then_some(())?;
        }
    }
    grouped(caller, replacement, actual)?;
    body(worker, template)
}

fn round_trip(program: &ResolvedProgram) -> ResolvedProgram {
    let wire = crate::cache_codec::encode(program).unwrap();
    let received: ResolvedProgram = crate::cache_codec::decode(&wire).unwrap();
    assert_eq!(&received, program);
    received
}

fn validated(
    ast: &Program,
    original: &ResolvedProgram,
    received: &ResolvedProgram,
    expected: bool,
) {
    hir::validate(received).unwrap();
    crate::cleanup_plan::validate_program(received).unwrap();
    let ((matched, metrics), failed, paid, first) =
        with_limit_usage_refusal(0, || measure(|| compare(ast, original, received).is_some()));
    assert_eq!((failed, paid, first), (false, 0, None));
    assert_eq!(metrics, Metrics::default());
    assert_eq!(matched, expected);
    eprintln!("OPT3377 typed comparison matched={matched} heap={metrics:?} paid={paid}");
}

fn worker_pieces(program: &mut ResolvedProgram) -> impl Iterator<Item = &mut Expr> {
    let worker = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "probe.2")
        .unwrap();
    let E::Block { statements, tail } = &mut worker.body.kind else {
        panic!()
    };
    statements
        .iter_mut()
        .map(|statement| {
            let Statement::Let { value, .. } = statement else {
                panic!()
            };
            value
        })
        .chain(std::iter::once(tail.as_mut()))
        .map(|join| {
            let E::Call { args, .. } = &mut join.kind else {
                panic!()
            };
            &mut args[1]
        })
}

pub(super) fn reject(ast: &Program, original: &ResolvedProgram, generated: &ResolvedProgram) {
    validated(ast, original, &round_trip(generated), false);
}

pub(super) fn observe(ast: &Program, original: &ResolvedProgram, generated: &ResolvedProgram) {
    let received = round_trip(generated);
    validated(ast, original, &received, true);
    if lookup(&received, "probe.2").unwrap().params.is_empty() {
        return;
    }
    // Change only decoded values, keeping the generated source, all expression
    // identities, types, ownership, statement order and attached plans intact.
    let mut swapped = round_trip(generated);
    {
        let mut roots = worker_pieces(&mut swapped).filter_map(|piece| {
            let E::Call { callee, args, .. } = &mut piece.kind else {
                return None;
            };
            if callee.as_str() != op::FROM_I64_ID {
                return None;
            }
            let E::Place(place) = &mut args[0].kind else {
                return None;
            };
            Some(&mut place.root)
        });
        let (a, b) = (roots.next().unwrap(), roots.next().unwrap());
        assert_ne!(a, b);
        assert!(roots.next().is_none());
        std::mem::swap(a, b);
    }
    validated(ast, original, &swapped, false);

    let mut edited = round_trip(generated);
    {
        let first = worker_pieces(&mut edited).next().unwrap();
        let E::String(text) = &mut first.kind else {
            panic!()
        };
        assert!(text.starts_with('é'));
        text.replace_range(..'é'.len_utf8(), "è");
    }
    validated(ast, original, &edited, false);

    // Cleanup replay independently rejects a reordered group. Do not treat
    // this malformed plan as one of the well-typed computation substitutions.
    let mut broken = round_trip(generated);
    let caller = broken
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "probe.render")
        .unwrap();
    let site = block(&caller.body).unwrap();
    let group = caller
        .cleanup_plan
        .blocks
        .iter_mut()
        .flat_map(|b| &mut b.transitions)
        .find_map(|t| match t {
            CleanupTransition::CallCommit { call, arguments } if *call == site.id => {
                Some(arguments)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(group.len(), 2);
    group.swap(0, 1);
    assert!(compare(ast, original, &broken).is_none());
    assert!(crate::cleanup_plan::validate_program(&broken).is_err());
}

mod lowering;
