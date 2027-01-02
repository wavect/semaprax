//! #3392. A private body constructor for one checked monomorphic tail.
//! The authored AST and original resolved HIR agree by upstream checking.
//! Signature and declaration setup, ordinary plan construction, validation,
//! and the independent execution oracle remain separate from this invoice.
use super::super::{numbered, plain, ExprKind, Statement};
use super::*;
use crate::hir::{Place, ResolvedBinding, ResolvedParam};
use crate::literal_format::{self as lf, Fragment, Piece};
use op::StringOp;

mod image;
mod tests;

const OWNER: &str = "probe.2";

// No generated source, donor body, candidate pieces or statement identities
// cross this boundary. Spans refer to original tokens, including the full
// quoted template for a literal run (decoding need not preserve byte offsets).
#[derive(Clone, Copy)]
struct Source<'a> {
    template: &'a str,
    quoted: Span,
    site: Span,
    operands: &'a [Expr],
}

struct Inputs<'a> {
    source: Source<'a>,
    owner: &'a str,
    params: &'a [ResolvedParam],
}

fn ownership(ty: &T) -> O {
    if *ty == T::String {
        O::Own
    } else {
        O::Value
    }
}

// Compare without manufacturing any temporary IDs. HIR validation checks
// cached ValueId fingerprints on both the original and the rebuilt image.
fn matches_id(actual: &str, owner: &str, kind: &str, path: impl fmt::Display) -> bool {
    struct Match<'a>(&'a str);
    impl Write for Match<'_> {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0 = self.0.strip_prefix(text).ok_or(fmt::Error)?;
            Ok(())
        }
    }
    let mut bytes = Count(0);
    let mut rest = Match(actual);
    write!(bytes, "{path}").is_ok()
        && write!(
            rest,
            "declaration:{}:{owner}:{kind}:{}:{path}",
            owner.len(),
            bytes.0
        )
        .is_ok()
        && rest.0.is_empty()
}

fn checked<'a>(ast: &'a Program, caller: &'a Function, worker: &'a Function) -> Option<Inputs<'a>> {
    if caller.id.as_str() != "probe.render"
        || worker.id.as_str() != OWNER
        || worker.name != "worker2"
        || !plain(worker)
    {
        return None;
    }
    source(ast, caller)?.bind(OWNER, &worker.params, &worker.result_id)
}

fn source<'a>(ast: &'a Program, caller: &'a Function) -> Option<Source<'a>> {
    let source = ast
        .functions
        .iter()
        .find(|f| f.stable_id == caller.id.as_str())?;
    let ExprKind::Block { statements, tail } = &source.body.kind else {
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
    let (quoted, vars) = args.split_first()?;
    let ExprKind::String(template) = &quoted.kind else {
        return None;
    };
    let site = block(&caller.body)?;
    let E::LiteralFormat {
        template: decoded,
        args: operands,
    } = &site.kind
    else {
        return None;
    };
    let caller_id = caller.id.as_str();
    if caller_id != source.stable_id
        || caller.name != source.name
        || !plain(caller)
        || !statements.is_empty()
        || name != lf::NAME
        || !type_arguments.is_empty()
        || tail.span != site.span
        || site.ty != T::String
        || site.ownership != O::Own
        || template != decoded
        || template.len() > lf::MAX_TEMPLATE_BYTES
        || vars.len() != operands.len()
        || operands.len() > lf::MAX_FIELDS
        || !matches_id(site.id.as_str(), caller_id, "expression", "body.tail")
        || lf::scan_with(template, |_| {}).ok()?.fields != operands.len()
    {
        return None;
    }
    for (i, (var, operand)) in vars.iter().zip(operands).enumerate() {
        let ExprKind::Var(v) = &var.kind else {
            return None;
        };
        let root = caller.params.iter().find(|p| &p.name == v)?;
        if !direct(operand, &root.id)
            || !lf::accepts_hir_type(&operand.ty)
            || var.span != operand.span
            || root.ty != operand.ty
            || root.ownership != ownership(&operand.ty)
            || operand.ownership != root.ownership
            || !matches_id(
                operand.id.as_str(),
                caller_id,
                "expression",
                format_args!("body.tail.arg.{}", i + 1),
            )
        {
            return None;
        }
    }
    Some(Source {
        template,
        quoted: quoted.span,
        site: site.span,
        operands,
    })
}

impl<'a> Source<'a> {
    fn bind<'b>(
        self,
        owner: &'b str,
        params: &'b [ResolvedParam],
        result: &ValueId,
    ) -> Option<Inputs<'b>>
    where
        'a: 'b,
    {
        if owner.len() > 64
            || !matches_id(result.as_str(), owner, "value:result", "")
            || params.len() != self.operands.len()
        {
            return None;
        }
        for (i, (param, operand)) in params.iter().zip(self.operands).enumerate() {
            if param.ty != operand.ty
                || param.ownership != operand.ownership
                || !numbered(&param.name, 'p', i + 1)
                || !matches_id(param.id.as_str(), owner, "value:param", i)
            {
                return None;
            }
        }
        Some(Inputs {
            source: self,
            owner,
            params,
        })
    }
}

// Clone only the checked shell, never its body or attachments.
fn assembled(worker: &Function, body: Expr) -> Function {
    Function {
        id: worker.id.clone(),
        name: worker.name.clone(),
        params: worker.params.clone(),
        result_id: worker.result_id.clone(),
        return_type: worker.return_type.clone(),
        effects: worker.effects.clone(),
        yields: worker.yields.clone(),
        requires: worker.requires.clone(),
        ensures: worker.ensures.clone(),
        span: worker.span,
        body,
        loan_plan: crate::loan_plan::LoanPlan::unresolved(),
        cleanup: crate::cleanup::CleanupInventory::unresolved(),
        cleanup_plan: crate::cleanup_plan::CleanupPlan::unresolved(),
    }
}

#[derive(Clone, Copy)]
enum Path {
    Body,
    Value(usize),
    Tail,
}

impl fmt::Display for Path {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Body => out.write_str("body"),
            Self::Value(i) => write!(out, "body.s{i}.value"),
            Self::Tail => out.write_str("body.tail"),
        }
    }
}

fn write_id(out: &mut impl Write, owner: &str, path: Path, suffix: &str) -> fmt::Result {
    let mut len = Count(0);
    write!(len, "{path}{suffix}")?;
    write!(
        out,
        "declaration:{}:{owner}:expression:{}:{path}{suffix}",
        owner.len(),
        len.0
    )
}

// Fixed at <= 65 joins with paths no deeper than a Boolean arm. Both passes
// walk the same recipes. In the first pass no node closure runs, no Fragment
// is decoded, and every option containing generated storage stays empty.
#[derive(Default, Debug, Eq, PartialEq)]
struct Price {
    retained: usize,
    carriers: usize,
    temporary: usize,
    // Part of temporary, charged by hir's budgeted format! as it writes.
    identity_writes: usize,
}

impl Price {
    fn prepay(&self) -> Option<()> {
        if active_usable_remaining()? < self.total() {
            assert!(!reserve_active_required(self.total()));
            return None;
        }
        // ValueId constructors pay the formatted bytes, ExpressionId pays its
        // own shared carrier. Preserve the complete one-short preflight.
        reserve_active_required(self.retained + self.temporary.checked_sub(self.identity_writes)?)
            .then_some(())
    }

    fn total(&self) -> usize {
        self.retained + self.carriers + self.temporary
    }
}

struct Builder<'a> {
    owner: &'a str,
    emit: bool,
    path: Path,
    price: Price,
}

impl Builder<'_> {
    fn node(&mut self, suffix: &str, span: Span, ty: T, kind: impl FnOnce() -> E) -> Option<Expr> {
        let mut len = Count(0);
        write_id(&mut len, self.owner, self.path, suffix).unwrap();
        self.price.retained += len.0;
        self.price.carriers += ExpressionId::SHARED_ALLOCATION_CARRIER_BYTES;
        // Top-level body and Let initializers are inline. Every other node
        // occupies exactly one Box slot or one element of an exact Vec.
        if !suffix.is_empty() || matches!(self.path, Path::Tail) {
            self.price.retained += size_of::<Expr>();
        }
        self.emit.then(|| {
            let mut text = String::with_capacity(len.0);
            write_id(&mut text, self.owner, self.path, suffix).unwrap();
            let id = ExpressionId::from_owned(text);
            id.owned_allocation_bytes().unwrap();
            Expr {
                id,
                span,
                ownership: ownership(&ty),
                ty,
                kind: kind(),
            }
        })
    }

    fn local(&mut self, i: usize, span: Span) -> Option<ResolvedBinding> {
        let digits = if i < 10 { 1 } else { 2 };
        let path_len = "body.s".len() + digits;
        let mut len = Count(0);
        write!(
            len,
            "declaration:{}:{}:value:local:{path_len}:body.s{i}",
            self.owner.len(),
            self.owner
        )
        .unwrap();
        // ValueId owns an Arc<str> with the same layout as a shared declaration.
        self.price.retained +=
            hir::DeclarationId::shared_backing_bytes(len.0).unwrap() + 1 + digits;
        // monomorphic_local uses format! then exact_string before Arc transfer.
        // Cover initial, grown and trimmed temporary strings conservatively;
        // check *cumulative* actual allocation, including reallocations, below.
        self.price.temporary += path_len + 6 * len.0;
        self.price.identity_writes += len.0;
        self.emit.then(|| {
            let mut path = String::with_capacity(path_len);
            write!(path, "body.s{i}").unwrap();
            let mut name = String::with_capacity(1 + digits);
            write!(name, "t{i}").unwrap();
            ResolvedBinding {
                id: ValueId::monomorphic_local(self.owner, &path),
                name,
                span,
                ownership: O::Own,
                ty: T::String,
            }
        })
    }

    fn branch(
        &mut self,
        span: Span,
        branch: &'static str,
        leaf: &'static str,
        text: &'static str,
    ) -> Option<Expr> {
        self.price.retained += text.len();
        let value = self.node(leaf, span, T::String, || E::String(text.to_owned()));
        self.node(branch, span, T::String, || E::Block {
            statements: Vec::new(),
            tail: Box::new(value.unwrap()),
        })
    }

    fn field(&mut self, span: Span, param: &ResolvedParam) -> Option<Expr> {
        let path = match param.ty {
            T::Bool => ".arg.1.condition",
            T::U8 => ".arg.1.arg.0.arg.0",
            _ => ".arg.1.arg.0",
        };
        let read = self.node(path, span, param.ty.clone(), || place(&param.id));
        if param.ty == T::Bool {
            let yes = self.branch(span, ".arg.1.then", ".arg.1.then.tail", "true");
            let no = self.branch(span, ".arg.1.else", ".arg.1.else.tail", "false");
            return self.node(".arg.1", span, T::String, || E::If {
                condition: Box::new(read.unwrap()),
                then_branch: Box::new(yes.unwrap()),
                else_branch: Box::new(no.unwrap()),
            });
        }
        let (operation, arg) = match param.ty {
            T::String => (StringOp::Take, read),
            T::I64 => (StringOp::FromI64, read),
            T::Usize => (StringOp::FromUsize, read),
            T::U8 => (
                StringOp::FromI64,
                self.node(".arg.1.arg.0", span, T::I64, || {
                    operation(StringOp::I64FromU8, vec![read.unwrap()])
                }),
            ),
            _ => unreachable!("checked operand type"),
        };
        self.node(".arg.1", span, T::String, || unary(operation, arg.unwrap()))
    }

    fn walk(mut self, input: &Inputs<'_>) -> Option<(Price, Option<Expr>)> {
        let counts = lf::scan_with(input.source.template, |_| {}).ok()?;
        if counts.fields != input.params.len() {
            return None;
        }
        let locals = counts.pieces.checked_sub(1)?;
        self.price.retained += locals * size_of::<Statement>();
        let mut statements = if self.emit {
            Vec::with_capacity(locals)
        } else {
            Vec::new()
        };
        let mut previous: Option<ValueId> = None;
        let mut tail = None;
        let mut index = 0;
        let mut field = 0;
        let span = input.source.site;
        lf::scan_with(input.source.template, |part| {
            self.path = if index == locals {
                Path::Tail
            } else {
                Path::Value(index)
            };
            let left = if index == 0 {
                self.node(".arg.0", span, T::String, || E::String(String::new()))
            } else {
                let read = self.node(".arg.0.arg.0", span, T::String, || {
                    place(previous.as_ref().unwrap())
                });
                self.node(".arg.0", span, T::String, || {
                    unary(StringOp::Take, read.unwrap())
                })
            };
            let right = match part {
                Fragment::Field => {
                    let piece = self.field(input.source.operands[field].span, &input.params[field]);
                    field += 1;
                    piece
                }
                Fragment::Literal { raw, escapes, .. } => {
                    self.price.retained += raw.len() - escapes;
                    self.node(".arg.1", input.source.quoted, T::String, || {
                        let Piece::Literal(text) = part.decode() else {
                            unreachable!()
                        };
                        E::String(text.into_owned())
                    })
                }
            };
            let join = self.node("", span, T::String, || {
                operation(StringOp::Concat, vec![left.unwrap(), right.unwrap()])
            });
            if index == locals {
                tail = join;
            } else if let Some(binding) = self.local(index, span) {
                previous = Some(binding.id.clone());
                statements.push(Statement::Let {
                    task: false,
                    binding,
                    mutable: false,
                    value: join.unwrap(),
                    span,
                });
            }
            index += 1;
        })
        .ok()?;
        self.path = Path::Body;
        let body = self.node("", span, T::String, || E::Block {
            statements,
            tail: Box::new(tail.unwrap()),
        });
        Some((self.price, body))
    }
}

fn place(root: &ValueId) -> E {
    E::Place(Place {
        root: root.clone(),
        projections: Vec::new(),
    })
}

fn operation(op: StringOp, args: Vec<Expr>) -> E {
    E::Call {
        callee: op.resolved_id(),
        type_arguments: Vec::new(),
        instance: None,
        args,
    }
}

fn unary(op: StringOp, arg: Expr) -> E {
    operation(op, vec![arg])
}

fn pass(owner: &str, emit: bool) -> Builder<'_> {
    Builder {
        owner,
        emit,
        path: Path::Body,
        price: Price::default(),
    }
}

fn build(input: &Inputs<'_>) -> Option<Expr> {
    let (price, _) = pass(input.owner, false).walk(input)?;
    price.prepay()?;
    let (actual, body) = pass(input.owner, true).walk(input)?;
    assert_eq!(price, actual);
    body
}

fn measured(input: &Inputs<'_>) -> Expr {
    measured_for(input, "OPT3392")
}

fn measured_for(input: &Inputs<'_>, label: &str) -> Expr {
    let (price, _) = pass(input.owner, false).walk(input).unwrap();
    let exact = price.total();
    let ((held, heap), failed, paid, first) = with_limit_usage_refusal(exact, || {
        measure(|| {
            let body = build(input).unwrap();
            let held = crate::test_allocation_observer::current_metrics().live;
            drop(std::hint::black_box(body));
            held
        })
    });
    assert_eq!((failed, paid, first), (false, exact, None));
    assert_eq!(held, price.retained + price.carriers);
    assert!(!heap.invalid && heap.highwater >= held && heap.allocated <= exact);
    assert_eq!((heap.live, heap.freed), (0, heap.allocated));
    let (((), short), failed, paid, first) = with_limit_usage_refusal(exact - 1, || {
        measure(|| {
            assert!(build(input).is_none());
            assert!(!reserve_active_required(1));
        })
    });
    let first = first.unwrap();
    assert_eq!(
        (failed, paid, first.requested, first.remaining),
        (true, 0, exact, exact - 1)
    );
    assert_eq!(short, Metrics::default());
    eprintln!("{label} body paid={exact} {price:?} held={held} heap={heap:?} short={short:?}");
    let (body, failed, paid, first) = with_limit_usage_refusal(exact, || build(input));
    assert_eq!((failed, paid, first), (false, exact, None));
    body.unwrap()
}

// Independent comparator, after the measured window. The separately resolved
// worker uses locations in generated source. Relocate a copy of that oracle
// only, deriving every field location from the authored operand in order.
// No target, type, value, path, operation or identity is rewritten.
fn relocate(expr: &mut Expr, span: Span) -> Option<()> {
    expr.span = span;
    match &mut expr.kind {
        E::String(_) | E::Place(_) => {}
        E::Call { args, .. } => {
            for arg in args {
                relocate(arg, span)?;
            }
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            relocate(condition, span)?;
            relocate(then_branch, span)?;
            relocate(else_branch, span)?;
        }
        E::Block { statements, tail } if statements.is_empty() => relocate(tail, span)?,
        _ => return None,
    }
    Some(())
}

fn expected(input: &Inputs<'_>, reference: &Expr) -> Option<Expr> {
    let mut copy = reference.clone();
    copy.span = input.source.site;
    let E::Block { statements, tail } = &mut copy.kind else {
        return None;
    };
    let mut operands = input.source.operands.iter();
    let mut stamp = |value: &mut Expr| {
        value.span = input.source.site;
        let E::Call { args, .. } = &mut value.kind else {
            return None;
        };
        let [left, piece] = args.as_mut_slice() else {
            return None;
        };
        relocate(left, input.source.site)?;
        let origin = if matches!(piece.kind, E::String(_)) {
            input.source.quoted
        } else {
            operands.next()?.span
        };
        relocate(piece, origin)
    };
    for stmt in statements {
        let Statement::Let {
            value,
            span,
            binding,
            ..
        } = stmt
        else {
            return None;
        };
        *span = input.source.site;
        binding.span = input.source.site;
        stamp(value)?;
    }
    stamp(tail)?;
    operands.next().is_none().then_some(copy)
}

fn agrees(input: &Inputs<'_>, actual: &Expr, reference: &Expr) -> bool {
    expected(input, reference).as_ref() == Some(actual)
}
