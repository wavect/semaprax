//! From the resolved source of a function, or of one loop, to its scalar form.
//!
//! Every charge of the evaluator is known here: one step for each expression,
//! one for a compiler-owned operation, one for each test of a loop and one for
//! each contract clause. The steps of code without a branch are added up and put
//! on the ways that lead into it.

use super::machine::{Compare, Form, Op};
use super::*;
use crate::ast::{BinaryOp, LexicalExitKind, UnaryOp};
use crate::string_ops::StringOp;
use crate::vec_ops::VecOp;

/// Registers for parameters and literals; the rest is for bindings and values.
const MAX_FIXED: usize = 200;

/// The function has something that a scalar form does not express.
#[derive(Debug)]
pub(super) struct Outside;

type Lowered<T> = Result<T, Outside>;

/// Where a value is wanted.
#[derive(Clone, Copy)]
enum Want {
    Anywhere,
    In(u8),
    /// Only what evaluating it does, which here is its steps and its failure.
    Nowhere,
}

struct Loop<'a> {
    site: &'a hir::ExpressionId,
    /// What `continue` stores before the next test, in a loop over a vector.
    step: Option<(&'a ValueId, &'a ResolvedExpr)>,
    breaks: Vec<usize>,
    continues: Vec<usize>,
}

/// What a function contains, collected before it is lowered.
struct Contents<'a> {
    literals: Vec<u64>,
    read: BTreeSet<&'a ValueId>,
    /// It repeats something, so that one call can be worth a form.
    repeats: bool,
    /// Only for a loop: what it has in common with the code around it.
    around: Option<Names<'a>>,
}

#[derive(Default)]
struct Names<'a> {
    bound: BTreeSet<&'a ValueId>,
    /// The scalar variables that it reads or assigns, with whether it assigns.
    used: BTreeMap<&'a ValueId, (&'a ResolvedType, bool)>,
    /// The fields of records that it reads.
    fields: Vec<(&'a hir::Place, &'a ResolvedType)>,
    returns: bool,
}

/// A loop as a form, and what the code around it has to give and to take.
pub(super) struct LoopForm {
    pub(super) form: Form,
    /// The parameters of the form, in their order.
    pub(super) outer: Vec<Outer>,
    pub(super) reads: Reads,
    pub(super) returns: Vec<Return>,
}

pub(super) struct Outer {
    pub(super) place: hir::Place,
    pub(super) ty: ResolvedType,
    pub(super) assigned: bool,
}

/// The vectors that a loop reads. The declarations have not been asked yet.
#[derive(Default)]
pub(super) struct Reads {
    /// Where each vector is, and the type of its elements.
    pub(super) vectors: Vec<(hir::Place, ResolvedType)>,
    pub(super) operations: Vec<(VecOp, ResolvedType)>,
    /// The type of a row and the field that is read of it.
    pub(super) fields: Vec<(ResolvedType, hir::DeclarationId)>,
}

/// A `return` in a loop. Its source runs, with the loop's own bindings.
pub(super) struct Return {
    pub(super) expression: hir::ExpressionId,
    pub(super) bindings: Vec<(ValueId, ResolvedType, u8)>,
}

/// The part of a lowering that only a loop has.
#[derive(Default)]
struct Around<'a> {
    fields: Vec<(&'a hir::Place, u8)>,
    /// The loop's own bindings that are live.
    live: Vec<(&'a ValueId, &'a ResolvedType, u8)>,
    reads: Reads,
    returns: Vec<Return>,
}

struct Lowering<'a, 'c> {
    code: Vec<Op>,
    contents: Contents<'a>,
    parameters: usize,
    registers: BTreeMap<&'a ValueId, u8>,
    free: usize,
    /// Steps of the code since the last branch or join.
    pending: u32,
    /// The ways out of comparisons that lead here and nowhere else.
    ways: Vec<(usize, bool)>,
    /// Steps put on a way after its comparison was written.
    added: BTreeMap<(usize, bool), u32>,
    /// Nothing leads here.
    dead: bool,
    loops: Vec<Loop<'a>>,
    /// With postconditions, every return stores its value and goes to them.
    result: Option<(u8, Vec<usize>)>,
    around: Option<Around<'a>>,
    self_tail: &'c [usize],
    /// The form of a function by its execution identity.
    callee: &'c mut dyn FnMut(&'a str) -> Option<u32>,
}

pub(super) fn is_scalar(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Char
            | ResolvedType::F64
            | ResolvedType::Bool
    )
}

/// Whether only the body can keep `function` from having a form.
pub(super) fn has_scalar_signature(function: &ResolvedFunction) -> bool {
    is_scalar(&function.return_type)
        && function.params.iter().all(|param| is_scalar(&param.ty))
        && function.effects.is_empty()
        && function.yields.is_none()
        && function.cleanup_plan.slots.is_empty()
}

/// Whether one call of `function` may run long enough to be worth a form.
pub(super) fn repeats(function: &ResolvedFunction) -> bool {
    Contents::of(function).is_ok_and(|contents| contents.repeats)
}

pub(super) fn lower<'a>(
    function: &'a ResolvedFunction,
    self_tail: &[usize],
    frames: usize,
    callee: &mut dyn FnMut(&'a str) -> Option<u32>,
) -> Lowered<Form> {
    if !has_scalar_signature(function) {
        return Err(Outside);
    }
    let contents = Contents::of(function)?;
    let parameters = function.params.len();
    let mut lowering = Lowering::new(contents, parameters, self_tail, callee)?;
    for (register, param) in (0u8..).zip(&function.params) {
        lowering.registers.insert(&param.id, register);
    }
    lowering.function(function)?;
    Ok(Form {
        parameters,
        literals: lowering.contents.literals,
        code: lowering.code,
        frames,
    })
}

/// Lowers one loop of a function that has no form itself. Nothing in the loop
/// can change a vector or a record, so both stay where they are while it runs.
pub(super) fn lower_loop<'a>(
    condition: &'a ResolvedExpr,
    body: &'a ResolvedExpr,
    latch: Option<&'a hir::LoopLatchKind>,
    callee: &mut dyn FnMut(&'a str) -> Option<u32>,
) -> Lowered<LoopForm> {
    let mut contents = Contents::of_loop(condition, body)?;
    let names = contents.around.take().ok_or(Outside)?;
    let parameters = names.used.len() + names.fields.len();
    let mut lowering = Lowering::new(contents, parameters, &[], callee)?;
    let mut around = Around::default();
    let mut outer = Vec::with_capacity(parameters);
    for (id, (ty, assigned)) in names.used {
        let register = u8::try_from(outer.len()).map_err(|_| Outside)?;
        lowering.registers.insert(id, register);
        outer.push(Outer {
            place: hir::Place {
                root: id.clone(),
                projections: Vec::new(),
            },
            ty: ty.clone(),
            assigned,
        });
    }
    for (place, ty) in names.fields {
        let register = u8::try_from(outer.len()).map_err(|_| Outside)?;
        around.fields.push((place, register));
        outer.push(Outer {
            place: place.clone(),
            ty: ty.clone(),
            assigned: false,
        });
    }
    lowering.around = Some(around);
    lowering.repeat(condition, body, latch)?;
    lowering.end(0)?;
    let around = lowering.around.ok_or(Outside)?;
    Ok(LoopForm {
        form: Form {
            parameters,
            literals: lowering.contents.literals,
            code: lowering.code,
            frames: 0,
        },
        outer,
        reads: around.reads,
        returns: around.returns,
    })
}

/// How many operands of a vector operation follow the vector, for those that
/// only read a scalar.
fn vector_read(callee: &hir::DeclarationId) -> Option<(VecOp, usize)> {
    let Some(call_operation::CallOperation::Vec(op)) = call_operation::of(callee.as_str()) else {
        return None;
    };
    match op {
        VecOp::Len => Some((op, 0)),
        VecOp::Get | VecOp::RowLen => Some((op, 1)),
        VecOp::Cell => Some((op, 2)),
        _ => None,
    }
}

impl<'a> Names<'a> {
    fn uses(&mut self, id: &'a ValueId, ty: &'a ResolvedType, assigned: bool) {
        self.used.entry(id).or_insert((ty, false)).1 |= assigned;
    }
}

impl<'a> Contents<'a> {
    fn of(function: &'a ResolvedFunction) -> Lowered<Self> {
        let clauses = function.requires.iter().chain(&function.ensures);
        Self::collect(clauses.chain([&function.body]).collect(), None)
    }

    fn of_loop(condition: &'a ResolvedExpr, body: &'a ResolvedExpr) -> Lowered<Self> {
        let mut contents = Self::collect(vec![condition, body], Some(Names::default()))?;
        let names = contents.around.as_mut().ok_or(Outside)?;
        let bound = &names.bound;
        names.used.retain(|id, _| !bound.contains(id));
        if names
            .fields
            .iter()
            .any(|(place, _)| bound.contains(&place.root))
        {
            return Err(Outside);
        }
        // Code after the loop can read what it assigns, and a `return` in it
        // can read what it binds.
        let assigned = names.used.iter().filter(|(_, (_, assigned))| *assigned);
        contents.read.extend(assigned.map(|(id, _)| *id));
        if names.returns {
            contents.read.extend(bound);
        }
        Ok(contents)
    }

    fn collect(mut pending: Vec<&'a ResolvedExpr>, around: Option<Names<'a>>) -> Lowered<Self> {
        let mut contents = Self {
            // The results of `&&` and `||`.
            literals: vec![0, 1],
            read: BTreeSet::new(),
            repeats: false,
            around,
        };
        while let Some(expression) = pending.pop() {
            if expression.ty != ResolvedType::Never && !is_scalar(&expression.ty) {
                return Err(Outside);
            }
            match &expression.kind {
                ResolvedExprKind::Place(place) => {
                    contents.read.insert(&place.root);
                    if let Some(names) = &mut contents.around {
                        if place.projections.is_empty() {
                            names.uses(&place.root, &expression.ty, false);
                        } else if !names.fields.iter().any(|(known, _)| *known == place) {
                            names.fields.push((place, &expression.ty));
                        }
                    }
                }
                ResolvedExprKind::Unary { value, .. } => pending.push(value),
                ResolvedExprKind::Binary { left, right, .. } => pending.extend([&**left, right]),
                ResolvedExprKind::If {
                    condition,
                    then_branch,
                    else_branch,
                } => pending.extend([&**condition, then_branch, else_branch]),
                ResolvedExprKind::Call { callee, args, .. } => {
                    contents.repeats = true;
                    // The vector is no operand that is evaluated.
                    let read = contents.around.is_some() && vector_read(callee).is_some();
                    pending.extend(args.get(usize::from(read)..).ok_or(Outside)?);
                }
                ResolvedExprKind::VecFieldRead { args, .. } if contents.around.is_some() => {
                    pending.extend(args.get(1..).ok_or(Outside)?);
                }
                ResolvedExprKind::LexicalExit { kind, value, .. } => match &mut contents.around {
                    // Its source runs, whatever it returns.
                    Some(names) if *kind == LexicalExitKind::Return => names.returns = true,
                    _ => pending.extend(value.as_deref()),
                },
                ResolvedExprKind::Block { statements, tail } => {
                    pending.push(tail);
                    for statement in statements {
                        if let Some(names) = &mut contents.around {
                            match statement {
                                ResolvedStatement::Let { binding, .. } => {
                                    names.bound.insert(&binding.id);
                                }
                                ResolvedStatement::Assign { binding, .. } => {
                                    names.uses(&binding.id, &binding.ty, true);
                                }
                                _ => {}
                            }
                        }
                        match statement {
                            ResolvedStatement::Let { value, .. }
                            | ResolvedStatement::CopyDiscard { value, .. }
                            | ResolvedStatement::Assign {
                                field: None, value, ..
                            } => pending.push(value),
                            ResolvedStatement::While {
                                condition, body, ..
                            }
                            | ResolvedStatement::LexicalWhile {
                                condition,
                                body,
                                latch:
                                    hir::LoopLatchKind::Condition
                                    | hir::LoopLatchKind::SourceForStep { .. },
                                ..
                            } => {
                                contents.repeats = true;
                                pending.extend([&**condition, body]);
                            }
                            _ => return Err(Outside),
                        }
                    }
                }
                _ => {
                    let word = literal(&expression.kind).ok_or(Outside)?;
                    if !contents.literals.contains(&word) {
                        contents.literals.push(word);
                    }
                }
            }
        }
        Ok(contents)
    }
}

fn literal(kind: &ResolvedExprKind) -> Option<u64> {
    Some(match kind {
        ResolvedExprKind::Int(value) => *value as u64,
        ResolvedExprKind::Int32(value) => i64::from(*value) as u64,
        ResolvedExprKind::Uint8(value) => u64::from(*value),
        ResolvedExprKind::Usize(value) => *value,
        ResolvedExprKind::Char(value) => u64::from(*value),
        ResolvedExprKind::Float64(bits) => *bits,
        ResolvedExprKind::Bool(value) => u64::from(*value),
        _ => return None,
    })
}

/// The position of `item` in `items`, where it is put if it is not there.
fn place_of<T: PartialEq>(items: &mut Vec<T>, item: T) -> Lowered<u8> {
    let position = items.iter().position(|known| *known == item);
    let position = position.unwrap_or_else(|| {
        items.push(item);
        items.len() - 1
    });
    u8::try_from(position).map_err(|_| Outside)
}

/// The comparison of `op` on operands of `ty`, and whether they change places.
fn comparison(op: BinaryOp, ty: &ResolvedType) -> Option<(Compare, bool)> {
    let float = *ty == ResolvedType::F64;
    let signed = matches!(ty, ResolvedType::I64 | ResolvedType::I32);
    let ordered = |less, at_most| match op {
        BinaryOp::Lt => (less, false),
        BinaryOp::Le => (at_most, false),
        BinaryOp::Gt => (less, true),
        _ => (at_most, true),
    };
    Some(match op {
        BinaryOp::Eq if float => (Compare::SameFloat, false),
        BinaryOp::Ne if float => (Compare::DifferFloat, false),
        BinaryOp::Eq => (Compare::Same, false),
        BinaryOp::Ne => (Compare::Differ, false),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => match ty {
            ResolvedType::F64 => ordered(Compare::LessFloat, Compare::AtMostFloat),
            _ if signed => ordered(Compare::LessInt, Compare::AtMostInt),
            ResolvedType::Bool => return None,
            _ => ordered(Compare::LessWord, Compare::AtMostWord),
        },
        _ => return None,
    })
}

fn arithmetic(op: BinaryOp, ty: &ResolvedType, to: u8, a: u8, b: u8) -> Option<Op> {
    macro_rules! of {
        ($add:ident $sub:ident $mul:ident $div:ident $rem:ident) => {
            match op {
                BinaryOp::Add => Op::$add { to, a, b },
                BinaryOp::Sub => Op::$sub { to, a, b },
                BinaryOp::Mul => Op::$mul { to, a, b },
                BinaryOp::Div => Op::$div { to, a, b },
                BinaryOp::Rem => Op::$rem { to, a, b },
                _ => return None,
            }
        };
    }
    Some(match ty {
        ResolvedType::I64 => of!(AddI64 SubI64 MulI64 DivI64 RemI64),
        ResolvedType::I32 => of!(AddI32 SubI32 MulI32 DivI32 RemI32),
        ResolvedType::Usize => of!(AddUsize SubUsize MulUsize DivUsize RemUsize),
        // A quotient or remainder of two bytes is one of the words.
        ResolvedType::U8 => of!(AddU8 SubU8 MulU8 DivUsize RemUsize),
        ResolvedType::F64 if op != BinaryOp::Rem => of!(AddF64 SubF64 MulF64 DivF64 DivF64),
        _ => return None,
    })
}

fn operation(op: StringOp, to: u8, a: u8, b: u8) -> Option<Op> {
    Some(match op {
        StringOp::I64BitAnd => Op::BitAnd { to, a, b },
        StringOp::I64BitOr => Op::BitOr { to, a, b },
        StringOp::I64BitXor => Op::BitXor { to, a, b },
        StringOp::F64FromI64 => Op::F64FromI64 { to, a, b },
        StringOp::I64FromUsize | StringOp::UsizeFromI64 => Op::SameSign { to, a, b },
        StringOp::U8FromI64 => Op::U8FromI64 { to, a, b },
        StringOp::I64FromU8
        | StringOp::I64FromI32
        | StringOp::UsizeFromU8
        | StringOp::CharFromU8 => Op::Copy { to, a, b },
        _ => return None,
    })
}

/// Whether evaluating `expression` can store into a variable.
fn assigns(expression: &ResolvedExpr) -> bool {
    match &expression.kind {
        ResolvedExprKind::Unary { value, .. } => assigns(value),
        ResolvedExprKind::Binary { left, right, .. } => assigns(left) || assigns(right),
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => assigns(condition) || assigns(then_branch) || assigns(else_branch),
        // A field read borrows the vector, but its index can write a register
        // still holding the left operand or the first argument of a builtin.
        ResolvedExprKind::Call { args, .. } | ResolvedExprKind::VecFieldRead { args, .. } => {
            args.iter().any(assigns)
        }
        ResolvedExprKind::Block { statements, tail } => !statements.is_empty() || assigns(tail),
        ResolvedExprKind::Place(_) => false,
        // Conservatively snapshot for any new nonliteral form.
        _ => literal(&expression.kind).is_none(),
    }
}

/// A block that is only a literal or a variable, as the missing `else` of a
/// statement is.
fn is_leaf_block(expression: &ResolvedExpr) -> bool {
    matches!(&expression.kind, ResolvedExprKind::Block { statements, tail }
        if statements.is_empty()
            && (matches!(tail.kind, ResolvedExprKind::Place(_)) || literal(&tail.kind).is_some()))
}

/// The statement at the end of `body` that a loop over a vector steps with.
fn step<'a>(
    body: &'a ResolvedExpr,
    latch: Option<&hir::LoopLatchKind>,
) -> Lowered<Option<(&'a ValueId, &'a ResolvedExpr)>> {
    let step = match latch {
        None | Some(hir::LoopLatchKind::Condition) => return Ok(None),
        Some(hir::LoopLatchKind::SourceForStep { step, .. }) => step,
        Some(_) => return Err(Outside),
    };
    let ResolvedExprKind::Block { statements, .. } = &body.kind else {
        return Err(Outside);
    };
    let found = statements.iter().find_map(|statement| match statement {
        ResolvedStatement::Assign {
            binding,
            field: None,
            value,
            ..
        } if value.id == *step => Some((&binding.id, value)),
        _ => None,
    });
    found.map(Some).ok_or(Outside)
}

impl<'a, 'c> Lowering<'a, 'c> {
    fn new(
        contents: Contents<'a>,
        parameters: usize,
        self_tail: &'c [usize],
        callee: &'c mut dyn FnMut(&'a str) -> Option<u32>,
    ) -> Lowered<Self> {
        let free = parameters + contents.literals.len();
        if free > MAX_FIXED {
            return Err(Outside);
        }
        Ok(Self {
            code: Vec::new(),
            contents,
            parameters,
            registers: BTreeMap::new(),
            free,
            pending: 0,
            ways: Vec::new(),
            added: BTreeMap::new(),
            dead: false,
            loops: Vec::new(),
            result: None,
            around: None,
            self_tail,
            callee,
        })
    }
}

impl<'a> Lowering<'a, '_> {
    fn function(&mut self, function: &'a ResolvedFunction) -> Lowered<()> {
        let mut failures = Vec::new();
        for clause in &function.requires {
            self.clause(clause, &mut failures)?;
        }
        if function.ensures.is_empty() {
            let value = self.expression(&function.body, Want::Anywhere)?;
            self.leave(value)?;
        } else {
            let result = self.register()?;
            self.result = Some((result, Vec::new()));
            self.expression(&function.body, Want::In(result))?;
            self.settle()?;
            let returns = self.result.take().map(|(_, returns)| returns);
            self.arrive(&returns.unwrap_or_default())?;
            self.dead = false;
            self.registers.insert(&function.result_id, result);
            for clause in &function.ensures {
                self.clause(clause, &mut failures)?;
            }
            self.leave(result)?;
        }
        self.dead = false;
        self.arrive(&failures)?;
        self.emit(Op::GiveUp);
        Ok(())
    }

    fn clause(&mut self, clause: &'a ResolvedExpr, failures: &mut Vec<usize>) -> Lowered<()> {
        self.charge(1)?;
        let free = self.free;
        let failed = self.condition(clause, None)?;
        self.free = free;
        self.ways = failed
            .last()
            .map(|last| (*last, true))
            .into_iter()
            .collect();
        failures.extend(failed);
        Ok(())
    }

    fn leave(&mut self, value: u8) -> Lowered<()> {
        if !self.dead {
            let steps = self.flush()?;
            self.emit(Op::Return { value, steps });
        }
        Ok(())
    }

    /// The end of a loop that is lowered by itself: zero after its last test,
    /// otherwise the number of the `return` that runs from its source.
    fn end(&mut self, exit: u32) -> Lowered<()> {
        if !self.dead {
            let steps = self.flush()?;
            self.emit(Op::End { exit, steps });
        }
        Ok(())
    }

    fn register(&mut self) -> Lowered<u8> {
        let register = u8::try_from(self.free).map_err(|_| Outside)?;
        self.free += 1;
        Ok(register)
    }

    fn register_for(&mut self, want: Want) -> Lowered<u8> {
        match want {
            Want::In(register) => Ok(register),
            Want::Anywhere | Want::Nowhere => self.register(),
        }
    }

    fn literal_register(&self, word: u64) -> Lowered<u8> {
        let index = self
            .contents
            .literals
            .iter()
            .position(|known| *known == word);
        u8::try_from(self.parameters + index.ok_or(Outside)?).map_err(|_| Outside)
    }

    fn emit(&mut self, op: Op) -> usize {
        self.code.push(op);
        self.code.len() - 1
    }

    fn position(&self) -> Lowered<u32> {
        u32::try_from(self.code.len()).map_err(|_| Outside)
    }

    fn charge(&mut self, steps: u32) -> Lowered<()> {
        self.pending = self.pending.checked_add(steps).ok_or(Outside)?;
        Ok(())
    }

    /// The steps since the last branch, for the next instruction that can take
    /// some. They go on the ways that lead here instead, when all of them do.
    fn flush(&mut self) -> Lowered<u32> {
        let steps = std::mem::take(&mut self.pending);
        if self.ways.is_empty() {
            return Ok(steps);
        }
        for way in std::mem::take(&mut self.ways) {
            self.charge_way(way, steps)?;
            let added = self.added.entry(way).or_default();
            *added = added.checked_add(steps).ok_or(Outside)?;
        }
        Ok(0)
    }

    fn charge_way(&mut self, (at, holds): (usize, bool), steps: u32) -> Lowered<()> {
        let way = self.code[at].way(holds).ok_or(Outside)?;
        *way = way.checked_add(steps).ok_or(Outside)?;
        Ok(())
    }

    /// Charge what is pending, because another path joins here.
    fn settle(&mut self) -> Lowered<()> {
        if self.dead {
            self.forget();
            return Ok(());
        }
        let steps = self.flush()?;
        if steps > 0 {
            self.emit(Op::Charge { steps });
        }
        Ok(())
    }

    fn forget(&mut self) {
        self.pending = 0;
        self.ways.clear();
    }

    /// Point `branches` here.
    fn arrive(&mut self, branches: &[usize]) -> Lowered<()> {
        let here = self.position()?;
        for branch in branches {
            *self.code[*branch].target().ok_or(Outside)? = here;
        }
        Ok(())
    }

    fn operands(&mut self, left: &'a ResolvedExpr, right: &'a ResolvedExpr) -> Lowered<(u8, u8)> {
        let mut a = self.value(left, Want::Anywhere)?;
        // `a` may be a variable that the right operand changes.
        if assigns(right) {
            let kept = self.register()?;
            self.emit(Op::Copy { to: kept, a, b: 0 });
            a = kept;
        }
        Ok((a, self.value(right, Want::Anywhere)?))
    }

    /// An operand, which always has a value.
    fn value(&mut self, expression: &'a ResolvedExpr, want: Want) -> Lowered<u8> {
        if expression.ty == ResolvedType::Never {
            return Err(Outside);
        }
        self.expression(expression, want)
    }

    /// Continues where `expression` is true. Returns the branches for false; the
    /// last of them is also the way for true. With `again`, that one is the end
    /// of a loop and goes there for true.
    fn condition(
        &mut self,
        expression: &'a ResolvedExpr,
        again: Option<u32>,
    ) -> Lowered<Vec<usize>> {
        let free = self.free;
        let (compare, a, b) = match &expression.kind {
            ResolvedExprKind::Binary {
                op: BinaryOp::And,
                left,
                right,
            } => {
                self.charge(1)?;
                let mut failed = self.condition(left, None)?;
                self.ways = failed
                    .last()
                    .map(|last| (*last, true))
                    .into_iter()
                    .collect();
                failed.extend(self.condition(right, again)?);
                return Ok(failed);
            }
            ResolvedExprKind::Binary { op, left, right } => match comparison(*op, &left.ty) {
                Some((compare, swapped)) => {
                    self.charge(1)?;
                    let (a, b) = self.operands(left, right)?;
                    if swapped {
                        (compare, b, a)
                    } else {
                        (compare, a, b)
                    }
                }
                None => (Compare::True, self.value(expression, Want::Anywhere)?, 0),
            },
            _ => (Compare::True, self.value(expression, Want::Anywhere)?, 0),
        };
        self.free = free;
        let steps = self.flush()?;
        let branch = self.emit(match again {
            Some(start) => compare.again(a, b, start, steps),
            None => compare.unless(a, b, steps),
        });
        Ok(vec![branch])
    }

    fn expression(&mut self, expression: &'a ResolvedExpr, want: Want) -> Lowered<u8> {
        if let (
            Some(around),
            ResolvedExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                ..
            },
        ) = (&mut self.around, &expression.kind)
        {
            let live = around.live.iter();
            around.returns.push(Return {
                expression: expression.id.clone(),
                bindings: live
                    .map(|(id, ty, register)| ((*id).clone(), (*ty).clone(), *register))
                    .collect(),
            });
            let exit = u32::try_from(around.returns.len()).map_err(|_| Outside)?;
            // The source charges the expression.
            self.end(exit)?;
            self.dead = true;
            return Ok(0);
        }
        let free = self.free;
        self.charge(1)?;
        if let Some(word) = literal(&expression.kind) {
            let register = self.literal_register(word)?;
            return Ok(self.copied(register, want));
        }
        match &expression.kind {
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                let register = *self.registers.get(&place.root).ok_or(Outside)?;
                Ok(self.copied(register, want))
            }
            ResolvedExprKind::Place(place) => {
                let around = self.around.as_ref().ok_or(Outside)?;
                let mut fields = around.fields.iter();
                let (_, register) = *fields.find(|(known, _)| *known == place).ok_or(Outside)?;
                Ok(self.copied(register, want))
            }
            ResolvedExprKind::VecFieldRead {
                element,
                field,
                bytes: false,
                args,
                ..
            } => {
                let [vector, index] = args.as_slice() else {
                    return Err(Outside);
                };
                let vector = self.vector(vector, element)?;
                let reads = &mut self.around.as_mut().ok_or(Outside)?.reads;
                let field = place_of(&mut reads.fields, (element.clone(), field.clone()))?;
                let index = self.value(index, Want::Anywhere)?;
                self.free = free;
                let to = self.register_for(want)?;
                self.emit(Op::Field {
                    to,
                    vector,
                    index,
                    field,
                });
                Ok(to)
            }
            ResolvedExprKind::Unary { op, value } => {
                let a = self.value(value, Want::Anywhere)?;
                self.free = free;
                let to = self.register_for(want)?;
                self.emit(match (op, &expression.ty) {
                    (UnaryOp::Neg, ResolvedType::I64) => Op::NegI64 { to, a, b: 0 },
                    (UnaryOp::Neg, ResolvedType::I32) => Op::NegI32 { to, a, b: 0 },
                    (UnaryOp::Neg, ResolvedType::F64) => Op::NegF64 { to, a, b: 0 },
                    (UnaryOp::Not, ResolvedType::Bool) => Op::Not { to, a, b: 0 },
                    _ => return Err(Outside),
                });
                Ok(to)
            }
            ResolvedExprKind::Binary {
                op: op @ (BinaryOp::And | BinaryOp::Or),
                left,
                right,
            } => self.lazy(*op, left, right, want),
            ResolvedExprKind::Binary { op, left, right } => {
                let (a, b) = self.operands(left, right)?;
                self.free = free;
                let to = self.register_for(want)?;
                let op = match comparison(*op, &left.ty) {
                    Some((compare, true)) => compare.set(to, b, a),
                    Some((compare, false)) => compare.set(to, a, b),
                    None => arithmetic(*op, &left.ty, to, a, b).ok_or(Outside)?,
                };
                self.emit(op);
                Ok(to)
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => self.choice(condition, then_branch, else_branch, want),
            ResolvedExprKind::Call { .. } => self.call(expression, want),
            ResolvedExprKind::LexicalExit {
                kind,
                target,
                value,
            } => self.exit(*kind, target, value.as_deref()),
            ResolvedExprKind::Block { statements, tail } => {
                let live = self.around.as_ref().map_or(0, |around| around.live.len());
                for statement in statements {
                    self.statement(statement)?;
                    if self.dead {
                        break;
                    }
                }
                let value = if self.dead {
                    0
                } else {
                    self.expression(tail, want)?
                };
                if let Some(around) = &mut self.around {
                    around.live.truncate(live);
                }
                self.free = free;
                // The registers of this block's bindings are free again.
                if !self.dead && matches!(want, Want::Anywhere) && usize::from(value) >= free {
                    let to = self.register()?;
                    return Ok(self.copied(value, Want::In(to)));
                }
                Ok(value)
            }
            _ => Err(Outside),
        }
    }

    fn copied(&mut self, from: u8, want: Want) -> u8 {
        match want {
            Want::In(to) if to != from => {
                self.emit(Op::Copy { to, a: from, b: 0 });
                to
            }
            _ => from,
        }
    }

    /// `&&` or `||` as a value. The register is written once, at the end of
    /// either path, because an operand may read the variable it belongs to.
    fn lazy(
        &mut self,
        op: BinaryOp,
        left: &'a ResolvedExpr,
        right: &'a ResolvedExpr,
        want: Want,
    ) -> Lowered<u8> {
        let to = self.register_for(want)?;
        let free = self.free;
        let failed = self.condition(left, None)?;
        self.free = free;
        let settled = self.literal_register(u64::from(op == BinaryOp::Or))?;
        let done = if op == BinaryOp::And {
            self.ways = failed
                .last()
                .map(|last| (*last, true))
                .into_iter()
                .collect();
            self.expression(right, Want::In(to))?;
            let done = self.jump()?;
            self.arrive(&failed)?;
            self.emit(Op::Copy {
                to,
                a: settled,
                b: 0,
            });
            done
        } else {
            self.emit(Op::Copy {
                to,
                a: settled,
                b: 0,
            });
            let done = self.emit(Op::Jump {
                target: 0,
                steps: 0,
            });
            self.arrive(&failed)?;
            self.ways = failed.iter().map(|branch| (*branch, false)).collect();
            self.expression(right, Want::In(to))?;
            self.settle()?;
            done
        };
        // A self tail call may have ended the right operand; the left never does.
        self.dead = false;
        self.arrive(&[done])?;
        self.free = free;
        Ok(to)
    }

    /// A jump that carries what is pending. Nothing leads behind it.
    fn jump(&mut self) -> Lowered<usize> {
        if self.dead {
            self.forget();
        }
        let steps = self.flush()?;
        Ok(self.emit(Op::Jump { target: 0, steps }))
    }

    fn choice(
        &mut self,
        condition: &'a ResolvedExpr,
        then_branch: &'a ResolvedExpr,
        else_branch: &'a ResolvedExpr,
        want: Want,
    ) -> Lowered<u8> {
        if condition.ty == ResolvedType::Never {
            return Err(Outside);
        }
        let (to, want) = match want {
            Want::In(to) => (to, want),
            Want::Nowhere => (0, want),
            Want::Anywhere => {
                let to = self.register()?;
                (to, Want::In(to))
            }
        };
        let free = self.free;
        let failed = self.condition(condition, None)?;
        self.free = free;
        let otherwise: Vec<_> = failed.iter().map(|branch| (*branch, false)).collect();
        self.ways = failed
            .last()
            .map(|last| (*last, true))
            .into_iter()
            .collect();
        self.expression(then_branch, want)?;
        self.free = free;
        let left = self.dead;
        if matches!(want, Want::Nowhere) && is_leaf_block(else_branch) {
            self.settle()?;
            self.dead = false;
            self.arrive(&failed)?;
            self.ways = otherwise;
            self.charge(2)?;
            if !left {
                self.settle()?;
            }
            return Ok(to);
        }
        let joined = if left {
            self.forget();
            None
        } else {
            Some(self.jump()?)
        };
        self.dead = false;
        self.arrive(&failed)?;
        self.ways = otherwise;
        self.expression(else_branch, want)?;
        self.free = free;
        if let Some(joined) = joined {
            self.settle()?;
            self.dead = false;
            self.arrive(&[joined])?;
        }
        Ok(to)
    }

    fn call(&mut self, expression: &'a ResolvedExpr, want: Want) -> Lowered<u8> {
        let ResolvedExprKind::Call {
            callee,
            type_arguments,
            instance,
            args,
        } = &expression.kind
        else {
            return Err(Outside);
        };
        let free = self.free;
        if let Some((op, operands)) = vector_read(callee).filter(|_| self.around.is_some()) {
            let ([element], Some((vector, args))) = (type_arguments.as_slice(), args.split_first())
            else {
                return Err(Outside);
            };
            if args.len() != operands {
                return Err(Outside);
            }
            // One for the operation and one for the vector that it borrows.
            self.charge(2)?;
            let vector = self.vector(vector, element)?;
            let reads = &mut self.around.as_mut().ok_or(Outside)?.reads;
            place_of(&mut reads.operations, (op, element.clone()))?;
            let (index, column) = match args {
                [] => (0, 0),
                [index] => (self.value(index, Want::Anywhere)?, 0),
                [index, column, ..] => self.operands(index, column)?,
            };
            self.free = free;
            let to = self.register_for(want)?;
            self.emit(match op {
                VecOp::Len => Op::Length { to, vector },
                VecOp::Get => Op::Element { to, vector, index },
                VecOp::RowLen => Op::RowLength { to, vector, index },
                _ => Op::Cell {
                    to,
                    vector,
                    index,
                    column,
                },
            });
            return Ok(to);
        }
        if let Some(operation) = call_operation::of(callee.as_str()) {
            let call_operation::CallOperation::String(op) = operation else {
                return Err(Outside);
            };
            self.charge(1)?;
            let (a, b) = match args.as_slice() {
                [value] => (self.value(value, Want::Anywhere)?, 0),
                [left, right] => self.operands(left, right)?,
                _ => return Err(Outside),
            };
            self.free = free;
            let to = self.register_for(want)?;
            self.emit(self::operation(op, to, a, b).ok_or(Outside)?);
            return Ok(to);
        }
        if instance.is_some() == type_arguments.is_empty() {
            return Err(Outside);
        }
        let execution = instance
            .as_ref()
            .map_or_else(|| callee.as_str(), hir::FunctionInstanceId::as_str);
        let form = (self.callee)(execution).ok_or(Outside)?;
        // The arguments are the first registers of the callee's frame, and its
        // value comes back in the first of them.
        let first = u8::try_from(free).map_err(|_| Outside)?;
        for argument in args {
            let to = self.register()?;
            self.value(argument, Want::In(to))?;
        }
        let address = expression as *const ResolvedExpr as usize;
        if self.self_tail.contains(&address) {
            let steps = self.flush()?;
            self.emit(Op::Restart { first, steps });
            self.dead = true;
            self.free = free;
            return Ok(0);
        }
        self.emit(Op::Call { form, first });
        self.free = free;
        match want {
            Want::In(_) => Ok(self.copied(first, want)),
            Want::Anywhere | Want::Nowhere => self.register(),
        }
    }

    /// The number of a vector among those that the loop reads.
    fn vector(&mut self, vector: &ResolvedExpr, element: &ResolvedType) -> Lowered<u8> {
        let ResolvedExprKind::Place(place) = &vector.kind else {
            return Err(Outside);
        };
        let reads = &mut self.around.as_mut().ok_or(Outside)?.reads;
        place_of(&mut reads.vectors, (place.clone(), element.clone()))
    }

    fn exit(
        &mut self,
        kind: LexicalExitKind,
        target: &hir::ControlTarget,
        value: Option<&'a ResolvedExpr>,
    ) -> Lowered<u8> {
        if kind == LexicalExitKind::Return {
            let value = value.ok_or(Outside)?;
            if let Some(result) = self.result.as_ref().map(|(result, _)| *result) {
                self.expression(value, Want::In(result))?;
                if !self.dead {
                    let jump = self.jump()?;
                    if let Some((_, returns)) = &mut self.result {
                        returns.push(jump);
                    }
                }
            } else {
                let value = self.expression(value, Want::Anywhere)?;
                self.leave(value)?;
            }
        } else {
            let hir::ControlTarget::Loop { site, .. } = target else {
                return Err(Outside);
            };
            let position = self.loops.iter().rposition(|around| around.site == site);
            let step = self.loops[position.ok_or(Outside)?].step;
            if let (LexicalExitKind::Continue, Some((variable, value))) = (kind, step) {
                let register = *self.registers.get(variable).ok_or(Outside)?;
                self.expression(value, Want::In(register))?;
            }
            let jump = self.jump()?;
            let around = self
                .loops
                .iter_mut()
                .rev()
                .find(|around| around.site == site);
            let around = around.ok_or(Outside)?;
            if kind == LexicalExitKind::Break {
                around.breaks.push(jump);
            } else {
                around.continues.push(jump);
            }
        }
        self.dead = true;
        Ok(0)
    }

    fn statement(&mut self, statement: &'a ResolvedStatement) -> Lowered<()> {
        let free = self.free;
        match statement {
            ResolvedStatement::Let { binding, value, .. }
                if self.contents.read.contains(&binding.id) =>
            {
                let register = self.register()?;
                self.expression(value, Want::In(register))?;
                self.registers.insert(&binding.id, register);
                if let Some(around) = &mut self.around {
                    around.live.push((&binding.id, &binding.ty, register));
                }
                self.free = free + 1;
                return Ok(());
            }
            ResolvedStatement::Assign {
                binding,
                field: None,
                value,
                ..
            } if self.contents.read.contains(&binding.id) => {
                let register = *self.registers.get(&binding.id).ok_or(Outside)?;
                self.expression(value, Want::In(register))?;
            }
            // Nothing reads the variable.
            ResolvedStatement::Let { value, .. }
            | ResolvedStatement::Assign {
                field: None, value, ..
            }
            | ResolvedStatement::CopyDiscard { value, .. } => {
                self.expression(value, Want::Nowhere)?;
            }
            ResolvedStatement::While {
                condition, body, ..
            } => self.repeat(condition, body, None)?,
            ResolvedStatement::LexicalWhile {
                condition,
                body,
                latch,
                ..
            } => self.repeat(condition, body, Some(latch))?,
            _ => return Err(Outside),
        }
        self.free = free;
        Ok(())
    }

    /// The condition is lowered twice: before the loop, and at its end, where
    /// one instruction tests, charges the iteration and goes back.
    fn repeat(
        &mut self,
        condition: &'a ResolvedExpr,
        body: &'a ResolvedExpr,
        latch: Option<&hir::LoopLatchKind>,
    ) -> Lowered<()> {
        let free = self.free;
        self.charge(1)?;
        let mut left = self.condition(condition, None)?;
        self.free = free;
        let entered = (*left.last().ok_or(Outside)?, true);
        self.emit(Op::Enter);
        let start = self.position()?;
        self.ways = vec![entered];
        self.added.remove(&entered);
        self.loops.push(Loop {
            site: &condition.id,
            step: step(body, latch)?,
            breaks: Vec::new(),
            continues: Vec::new(),
        });
        self.expression(body, Want::Nowhere)?;
        self.free = free;
        let around = self.loops.pop().ok_or(Outside)?;
        if !around.continues.is_empty() {
            self.settle()?;
            self.dead = false;
            self.arrive(&around.continues)?;
        }
        let mut ways = Vec::new();
        if self.dead {
            self.forget();
        } else {
            self.charge(1)?;
            let mut again = self.condition(condition, Some(start))?;
            self.free = free;
            let last = again.pop().ok_or(Outside)?;
            // Both ways into the body pay for its first steps.
            let first = self.added.get(&entered).copied().unwrap_or(0);
            self.charge_way((last, true), first)?;
            ways.push((last, false));
            left.extend(again);
        }
        self.dead = false;
        self.arrive(&left)?;
        ways.extend(left.iter().map(|branch| (*branch, false)));
        self.ways = ways;
        if !around.breaks.is_empty() {
            self.settle()?;
            self.arrive(&around.breaks)?;
        }
        Ok(())
    }
}
