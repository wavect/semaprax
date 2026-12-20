//! Recover a missing argument using the parser, then check every offered
//! insertion as a complete standalone program. Probes carry no authority.
use super::{envelope, suggest::MAX_BUFFER, LABEL, MAX_REPORT};
use semaprax::ast::{ExprKind, Function, ParamMode, Program, Type, TypeDeclarationKind};
use semaprax::hir::{self, ResolvedExprKind};
use semaprax::lexer::{lex_with_comments, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const MAX_CASES: usize = 12;
const MAX_PARAMS: usize = 32;
const MAX_TARGETS: usize = 32;

fn digest(source: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

struct Gap<'a> {
    source: &'a str,
    start: usize,
    cursor: usize,
}

impl<'a> Gap<'a> {
    fn locate(source: &'a str, cursor: usize) -> Option<Self> {
        if !source.is_char_boundary(cursor) {
            return None;
        }
        let (tokens, comments) = lex_with_comments(source, LABEL).ok()?;
        if comments.items.iter().any(|comment| {
            comment.offset <= cursor && !source[comment.offset..cursor].contains('\n')
        }) {
            return None;
        }
        let split =
            tokens.partition_point(|t| t.span.end <= cursor && !matches!(t.kind, TokenKind::Eof));
        let next = tokens.get(split)?;
        if next.span.start < cursor
            || !matches!(
                next.kind,
                TokenKind::RParen | TokenKind::RBrace | TokenKind::Comma | TokenKind::Semicolon
            )
        {
            return None;
        }
        let previous = &tokens[..split];
        let last = previous.last()?;
        let (start, before) = match &last.kind {
            TokenKind::LParen | TokenKind::Comma => (cursor, previous),
            TokenKind::Ident(_) | TokenKind::ColonColon if last.span.end == cursor => {
                let width = if matches!(last.kind, TokenKind::Ident(_)) {
                    3
                } else {
                    2
                };
                let (before, prefix) = previous.split_at(split.checked_sub(width)?);
                if !matches!(prefix[0].kind, TokenKind::Ident(_))
                    || !matches!(prefix[1].kind, TokenKind::ColonColon)
                    || prefix.windows(2).any(|p| p[0].span.end != p[1].span.start)
                {
                    return None;
                }
                (prefix[0].span.start, before)
            }
            _ => return None,
        };
        if !matches!(before.last()?.kind, TokenKind::LParen | TokenKind::Comma) {
            return None;
        }
        Some(Self {
            source,
            start,
            cursor,
        })
    }

    fn splice(&self, start: usize, text: &str) -> Option<String> {
        let size = self.source.len() - (self.cursor - start) + text.len();
        if size > MAX_BUFFER {
            return None;
        }
        let mut candidate = String::with_capacity(size);
        candidate.push_str(&self.source[..start]);
        candidate.push_str(text);
        candidate.push_str(&self.source[self.cursor..]);
        Some(candidate)
    }
}

#[derive(Clone, Copy)]
struct Target<'a> {
    function: &'a Function,
    holder: Option<&'a str>,
}

// Enumerate hypotheses only. Neither spelling nor declaration order can
// choose a class. A checked call below supplies the actual declaration ID.
fn declarations(program: &Program) -> impl Iterator<Item = Target<'_>> {
    let globals = program.functions.iter().map(|function| Target {
        function,
        holder: None,
    });
    let methods = program
        .types
        .iter()
        .filter_map(|ty| {
            let TypeDeclarationKind::Class { methods, .. } = &ty.kind else {
                return None;
            };
            (ty.explicit_id && ty.stable_id.len() <= 256 && ty.type_parameters.is_empty())
                .then_some((ty.stable_id.as_str(), methods))
        })
        .flat_map(|(id, methods)| {
            methods.iter().map(move |function| Target {
                function,
                holder: Some(id),
            })
        });
    globals.chain(methods).filter(|target| {
        let f = target.function;
        f.explicit_id && f.stable_id.len() <= 256 && f.type_parameters.is_empty()
    })
}

struct Call {
    dispatch: Option<&'static str>,
    owner: String,
    name: String,
    start: usize,
    active: usize,
    supplied: usize,
}

// A temporary zero locates the innermost direct argument by its exact AST
// span. It is never treated as evidence that the actual parameter is numeric.
fn locate_call(program: &Program, at: usize) -> Option<Call> {
    let mut found = None;
    let mut ambiguous = false;
    for Target {
        function: owner, ..
    } in declarations(program)
    {
        for root in owner
            .requires
            .iter()
            .chain(&owner.ensures)
            .chain(std::iter::once(&owner.body))
        {
            root.visit_all_nodes(&mut |node| {
                let (name, args, dispatch) = match &node.kind {
                    ExprKind::Call {
                        name,
                        args,
                        type_arguments,
                    } if type_arguments.is_empty() => (name, args, None),
                    ExprKind::MethodCall {
                        method,
                        args,
                        type_arguments,
                        ..
                    } if type_arguments.is_empty() => (method, args, Some("method")),
                    ExprKind::SuperMethod { method, args, .. } => (method, args, Some("super")),
                    _ => return,
                };
                if let Some(active) = args.iter().position(|a| {
                    a.span.start == at && a.span.end == at + 1 && matches!(a.kind, ExprKind::Int(0))
                }) {
                    ambiguous |= found.is_some();
                    found = Some(Call {
                        dispatch,
                        owner: owner.stable_id.clone(),
                        name: name.clone(),
                        start: node.span.start,
                        active,
                        supplied: args.len() - 1,
                    });
                }
            });
        }
    }
    if ambiguous {
        None
    } else {
        found
    }
}

fn scalar(ty: &Type) -> Option<&'static str> {
    Some(match ty {
        Type::I64 => "0",
        Type::I32 => "0i32",
        Type::U8 => "0u8",
        Type::Usize => "0usize",
        Type::Bool => "false",
        Type::Char => "'a'",
        Type::F32 => "0.0f32",
        Type::F64 => "0.0f64",
        _ => return None,
    })
}

struct Choice<'a> {
    expression: String,
    variant: Option<(&'a str, &'a str)>,
}

fn choices<'a>(program: &'a Program, ty: &Type, prefix: &str) -> Option<Vec<Choice<'a>>> {
    if let Some(example) = scalar(ty) {
        return prefix.is_empty().then(|| {
            vec![Choice {
                expression: example.to_owned(),
                variant: None,
            }]
        });
    }
    let Type::Named { name, arguments } = ty else {
        return None;
    };
    let owner = program.types.iter().find(|t| t.name == *name)?;
    if !arguments.is_empty()
        || !owner.explicit_id
        || owner.stable_id.len() > 256
        || !owner.type_parameters.is_empty()
    {
        return None;
    }
    let TypeDeclarationKind::Variant { cases } = &owner.kind else {
        return None;
    };
    let mut result = Vec::new();
    for case in cases {
        if !case.fields.is_empty() || !case.explicit_id || case.stable_id.len() > 256 {
            continue;
        }
        let expression = format!("{name}::{} {{}}", case.name);
        if expression.starts_with(prefix) {
            if result.len() >= MAX_CASES {
                return None;
            }
            result.push(Choice {
                expression,
                variant: Some((&owner.stable_id, &case.stable_id)),
            });
        }
    }
    Some(result)
}

struct Proposal<'a> {
    insert: String,
    choice: Choice<'a>,
    targets: Vec<Target<'a>>,
}

fn proposals<'a>(
    program: &'a Program,
    call: &Call,
    prefix: &str,
    close: &str,
) -> Option<Vec<Proposal<'a>>> {
    let mut result: Vec<Proposal<'a>> = Vec::new();
    let matches = declarations(program).filter(|target| {
        target.function.name == call.name && target.holder.is_some() == call.dispatch.is_some()
    });
    for (index, target) in matches.enumerate() {
        if index >= MAX_TARGETS {
            return None;
        }
        let Some(visible) = target
            .function
            .params
            .get(usize::from(target.holder.is_some())..)
        else {
            continue;
        };
        if visible.len() > MAX_PARAMS || call.supplied >= visible.len() {
            continue;
        }
        let missing = visible.len() - call.supplied;
        let params = &visible[call.active..call.active + missing];
        if params.iter().any(|p| p.mode != ParamMode::Value) {
            continue;
        }
        let Some(mut tail) = params[1..]
            .iter()
            .try_fold(String::new(), |mut tail, param| {
                tail.push_str(", ");
                tail.push_str(scalar(&param.ty)?);
                Some(tail)
            })
        else {
            continue;
        };
        tail.push_str(close);
        let Some(examples) = choices(program, &params[0].ty, prefix) else {
            continue;
        };
        for choice in examples {
            let insert = format!("{}{tail}", choice.expression.strip_prefix(prefix)?);
            // Check identical insertions once, even across a chain of overrides.
            if let Some(proposal) = result.iter_mut().find(|p| p.insert == insert) {
                if proposal.choice.variant != choice.variant {
                    return None;
                }
                proposal.targets.push(target);
            } else {
                if result.len() >= MAX_CASES {
                    return None;
                }
                result.push(Proposal {
                    insert,
                    choice,
                    targets: vec![target],
                });
            }
        }
    }
    Some(result)
}

fn verified<'a>(
    program: &'a Program,
    candidate: &str,
    call: &Call,
    proposal: &Proposal<'a>,
    start: usize,
) -> Option<(Target<'a>, Option<&'a str>)> {
    let ast = semaprax::parse(candidate, LABEL).ok()?;
    let checked = hir::resolve(&ast).ok()?;
    let owner = checked
        .functions
        .iter()
        .find(|f| f.id.as_str() == call.owner)?;
    let mut found = None;
    let mut ambiguous = false;
    hir::function_value::walk(owner, |expr| {
        let ResolvedExprKind::Call {
            callee,
            args,
            instance: None,
            ..
        } = &expr.kind
        else {
            return;
        };
        if expr.span.start != call.start {
            return;
        }
        let Some(target) = proposal
            .targets
            .iter()
            .find(|t| t.function.stable_id == callee.as_str())
        else {
            return;
        };
        if args.len() != target.function.params.len() {
            return;
        }
        let receiver = if let Some(holder) = target.holder {
            // The lowered first argument has the declaring class's type.
            // For an inherited dispatch its upcast preserves the static
            // receiver type at the call site in the source expression.
            let first = &args[0];
            if first.ty.nominal_id().map(|id| id.as_str()) != Some(holder) {
                return;
            }
            let original = match &first.kind {
                ResolvedExprKind::Upcast { source } => source.as_ref(),
                _ => first,
            };
            let Some(id) = original.ty.nominal_id() else {
                return;
            };
            let Some(class) = program.types.iter().find(|ty| {
                ty.stable_id == id.as_str()
                    && ty.explicit_id
                    && ty.stable_id.len() <= 256
                    && ty.type_parameters.is_empty()
                    && matches!(ty.kind, TypeDeclarationKind::Class { .. })
            }) else {
                return;
            };
            Some(class.stable_id.as_str())
        } else {
            None
        };
        let arg = &args[call.active + usize::from(receiver.is_some())];
        if arg.span.start != start || arg.span.end != start + proposal.choice.expression.len() {
            return;
        }
        if let Some((ty, member)) = proposal.choice.variant {
            let ResolvedExprKind::ConstructVariant { variant, case, .. } = &arg.kind else {
                return;
            };
            if variant.as_str() != ty || case.as_str() != member {
                return;
            }
        }
        ambiguous |= found.is_some();
        found = Some((*target, receiver));
    });
    if ambiguous {
        None
    } else {
        found
    }
}

fn project(gap: &Gap<'_>) -> Option<Value> {
    // The first complete parse determines delimiter ownership. No guessing
    // around a failed semantic check by changing a surrounding call.
    let (program, close) = (0..=4).find_map(|count| {
        let close = ")".repeat(count);
        let probe = gap.splice(gap.start, &format!("0{close}"))?;
        Some((semaprax::parse(&probe, LABEL).ok()?, close))
    })?;
    if !program.module_uses.is_empty()
        || !program.interfaces.is_empty()
        || !program.agents.is_empty()
        || !program.session_protocols.is_empty()
    {
        return None;
    }
    let call = locate_call(&program, gap.start)?;
    let prefix = &gap.source[gap.start..gap.cursor];
    let mut options = Vec::new();
    let mut selected: Option<(Target<'_>, Option<&str>)> = None;
    for proposal in proposals(&program, &call, prefix, &close)? {
        let candidate = gap.splice(gap.cursor, &proposal.insert)?;
        if let Some((target, receiver)) =
            verified(&program, &candidate, &call, &proposal, gap.start)
        {
            if selected.is_some_and(|(prior, class)| {
                prior.function.stable_id != target.function.stable_id || class != receiver
            }) {
                return None;
            }
            selected = Some((target, receiver));
            options.push(json!({"text":proposal.insert,"variant":proposal.choice.variant.map(|v|v.0),"case":proposal.choice.variant.map(|v|v.1),"candidate_sha256":digest(&candidate)}));
        }
    }
    let (target, receiver) = selected?;
    let function = target.function;
    let signature = function
        .params
        .iter()
        .skip(usize::from(receiver.is_some()))
        .map(|p| json!({"name":p.name,"type":p.ty.to_string(),"mode":p.mode.text()}))
        .collect::<Vec<_>>();
    let missing = signature.len() - call.supplied;
    let mut output = json!({
        "schema":"semaprax.complete.v1", "owner":call.owner, "target":function.stable_id,
        "name":function.name, "parameters":signature, "result":function.return_type.to_string(),
        "active":call.active, "missing":missing, "call_start":call.start,
        "start":gap.cursor,"end":gap.cursor,"options":options
    });
    if let Some(id) = receiver {
        output["receiver"] = json!(id);
        output["declaring_class"] = json!(target.holder);
        output["dispatch"] = json!(call.dispatch);
    }
    Some(output)
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let usage = || {
        eprintln!("invalid editor-buffer complete arguments");
        2u8
    };
    let [offset, limit] = args else {
        return Err(usage());
    };
    if !args.iter().all(|s| s.bytes().all(|b| b.is_ascii_digit())) {
        return Err(usage());
    }
    let offset = offset.parse::<usize>().map_err(|_| usage())?;
    let limit = limit.parse::<usize>().map_err(|_| usage())?;
    if !(1..=MAX_REPORT).contains(&limit) {
        return Err(usage());
    }
    let refused = || {
        eprintln!("editor-buffer complete refused source, position or budget");
        1u8
    };
    let mut source = String::new();
    std::io::stdin()
        .lock()
        .take(MAX_BUFFER as u64 + 1)
        .read_to_string(&mut source)
        .map_err(|_| refused())?;
    if source.len() > MAX_BUFFER {
        return Err(refused());
    }
    let gap = Gap::locate(&source, offset).ok_or_else(refused)?;
    let projection = project(&gap).ok_or_else(refused)?;
    let mut bytes = serde_json::to_vec(&envelope("complete", &digest(&source), projection))
        .map_err(|_| refused())?;
    bytes.push(b'\n');
    if bytes.len() > limit {
        return Err(refused());
    }
    let mut out = std::io::stdout().lock();
    out.write_all(&bytes)
        .and_then(|_| out.flush())
        .map_err(|_| 1u8)
}
