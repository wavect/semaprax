//! Lookups that stay cheap while one phase borrows a whole program.
//!
//! Most phases visit every function and ask the program the same questions for
//! each of them: which function or type has this identity, and does any function
//! use this feature. A linear search per question makes a phase quadratic.
//!
//! A phase that borrows a program calls [`enter`]. Until the returned guard is
//! dropped, this thread answers those questions from an index of ordinals. The
//! guard holds the borrow, so the program cannot change or move while an index
//! of it exists. The index is access data: it always gives the answer of the
//! linear search (the first match in program order), it proves nothing, and
//! without a guard, or for a small program, the linear search itself runs.
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::hir::items::View;
use crate::hir::{
    DeclarationId, DeclarationIndex, DeclarationKind, FunctionInstanceId, IdentityOrigin,
    ResolvedFunction, ResolvedFunctionInstance, ResolvedProgram, ResolvedTypeDeclaration,
};

/// Below this many items a linear search costs less than an index.
const MINIMUM: usize = 64;

pub(crate) type LentParameters = BTreeMap<DeclarationId, BTreeSet<usize>>;

thread_local! {
    static SCOPES: RefCell<Vec<Rc<Index>>> = const { RefCell::new(Vec::new()) };
    static STEPS: Cell<u64> = const { Cell::new(0) };
}

/// Items compared by lookups on this thread, for growth regressions.
pub(crate) fn steps() -> u64 {
    STEPS.with(Cell::get)
}
pub(crate) fn count(steps: usize) {
    STEPS.with(|total| total.set(total.get().wrapping_add(steps as u64)));
}

/// A question about the complete program with a yes or no answer.
#[derive(Clone, Copy)]
pub(crate) enum Fact {
    List,
    CopyRecordCollection,
    FileListScan,
    ByteRange,
}

struct Index {
    program: *const ResolvedProgram,
    declarations: *const DeclarationIndex,
    functions: Order,
    instances: Order,
    types: Order,
    facts: [OnceCell<bool>; 4],
    lent: OnceCell<Rc<LentParameters>>,
    record: OnceCell<Option<usize>>,
}

/// Ordinals of one held slice, sorted by identity. Equal identities keep their
/// program order.
struct Order {
    start: *const (),
    length: usize,
    ordinals: OnceCell<Vec<usize>>,
}
impl Order {
    fn new<T>(items: &[T]) -> Self {
        Self {
            start: items.as_ptr().cast(),
            length: items.len(),
            ordinals: OnceCell::new(),
        }
    }
    fn covers<T>(&self, items: &[T]) -> bool {
        self.length == items.len() && self.start == items.as_ptr().cast()
    }
}

trait Keyed {
    type Id: Ord;
    fn key(&self) -> &Self::Id;
    fn order(index: &Index) -> &Order;
}
impl Keyed for ResolvedFunction {
    type Id = DeclarationId;
    fn key(&self) -> &DeclarationId {
        &self.id
    }
    fn order(index: &Index) -> &Order {
        &index.functions
    }
}
impl Keyed for ResolvedFunctionInstance {
    type Id = FunctionInstanceId;
    fn key(&self) -> &FunctionInstanceId {
        &self.id
    }
    fn order(index: &Index) -> &Order {
        &index.instances
    }
}
impl Keyed for ResolvedTypeDeclaration {
    type Id = DeclarationId;
    fn key(&self) -> &DeclarationId {
        &self.id
    }
    fn order(index: &Index) -> &Order {
        &index.types
    }
}

/// Keeps one program borrowed and its index available on this thread.
pub(crate) struct ProgramScope<'a> {
    index: Option<Rc<Index>>,
    _program: PhantomData<&'a ResolvedProgram>,
}
impl Drop for ProgramScope<'_> {
    fn drop(&mut self) {
        if let Some(index) = &self.index {
            SCOPES.with(|scopes| scopes.borrow_mut().retain(|held| !Rc::ptr_eq(held, index)));
        }
    }
}

pub(crate) fn enter(program: &ResolvedProgram) -> ProgramScope<'_> {
    let large = [
        program.functions.len(),
        program.function_instances.len(),
        program.types.len(),
    ]
    .iter()
    .any(|length| *length >= MINIMUM);
    let index = (large && scope_of(program).is_none()).then(|| {
        let index = Rc::new(Index {
            program,
            declarations: &program.declarations,
            functions: Order::new(&program.functions),
            instances: Order::new(&program.function_instances),
            types: Order::new(&program.types),
            facts: Default::default(),
            lent: OnceCell::new(),
            record: OnceCell::new(),
        });
        SCOPES.with(|scopes| scopes.borrow_mut().push(Rc::clone(&index)));
        index
    });
    ProgramScope {
        index,
        _program: PhantomData,
    }
}

fn scope(matches: impl Fn(&Index) -> bool) -> Option<Rc<Index>> {
    SCOPES.with(|scopes| {
        scopes
            .borrow()
            .iter()
            .rev()
            .find(|index| matches(index))
            .cloned()
    })
}
fn scope_of(program: &ResolvedProgram) -> Option<Rc<Index>> {
    scope(|index| std::ptr::eq(index.program, program))
}

/// Offers every item with this identity in program order until one is taken.
fn matching<'a, T: Keyed>(
    items: &'a [T],
    id: &T::Id,
    mut take: impl FnMut(&'a T) -> bool,
) -> Option<&'a T> {
    let held = if items.len() < MINIMUM {
        None
    } else {
        scope(|index| T::order(index).covers(items))
    };
    let Some(index) = held else {
        let found = items.iter().position(|item| item.key() == id && take(item));
        count(found.map_or(items.len(), |at| at + 1));
        return found.map(|at| &items[at]);
    };
    let ordinals = T::order(&index).ordinals.get_or_init(|| {
        let mut ordinals = (0..items.len()).collect::<Vec<_>>();
        ordinals.sort_by(|left, right| items[*left].key().cmp(items[*right].key()));
        ordinals
    });
    let start = ordinals.partition_point(|at| items[*at].key() < id);
    count(ordinals.len().ilog2() as usize + 1);
    ordinals[start..]
        .iter()
        .map(|at| &items[*at])
        .take_while(|item| item.key() == id)
        .find(|item| {
            count(1);
            take(*item)
        })
}

fn first<'a, T: Keyed<Id = DeclarationId>>(
    items: View<'a, T>,
    id: &DeclarationId,
) -> Option<&'a T> {
    match items.as_slice() {
        Some(items) => matching(items, id, |_| true),
        None => items.iter().find(|item| item.key() == id),
    }
}

/// The first function with this identity.
pub(crate) fn function<'a>(
    functions: View<'a, ResolvedFunction>,
    id: &DeclarationId,
) -> Option<&'a ResolvedFunction> {
    first(functions, id)
}

/// The first instance with this identity and template.
pub(crate) fn function_instance<'a>(
    instances: &'a [ResolvedFunctionInstance],
    id: &FunctionInstanceId,
    template: &DeclarationId,
) -> Option<&'a ResolvedFunction> {
    matching(instances, id, |instance| instance.template == *template)
        .map(|instance| &instance.function)
}

/// The first type with this identity.
pub(crate) fn type_declaration<'a>(
    types: View<'a, ResolvedTypeDeclaration>,
    id: &DeclarationId,
) -> Option<&'a ResolvedTypeDeclaration> {
    first(types, id)
}

/// The first type with this identity, and whether another one follows it.
pub(crate) fn unique_type<'a>(
    program: &'a ResolvedProgram,
    id: &DeclarationId,
) -> Option<(&'a ResolvedTypeDeclaration, bool)> {
    let mut first = None;
    let repeated = matching(&program.types, id, |item| first.replace(item).is_some()).is_some();
    if repeated {
        // The second match replaced the first one; only the refusal needs it.
        return first.map(|item| (item, true));
    }
    first.map(|item| (item, false))
}

/// The answer to one question about this program, computed once in a scope.
pub(crate) fn fact(program: &ResolvedProgram, fact: Fact, compute: impl FnOnce() -> bool) -> bool {
    match scope_of(program) {
        Some(index) => *index.facts[fact as usize].get_or_init(compute),
        None => compute(),
    }
}

pub(crate) fn lent_parameters(
    program: &ResolvedProgram,
    compute: impl FnOnce() -> LentParameters,
) -> Rc<LentParameters> {
    match scope_of(program) {
        Some(index) => Rc::clone(index.lent.get_or_init(|| Rc::new(compute()))),
        None => Rc::new(compute()),
    }
}

fn is_authored_record(declaration: &crate::hir::Declaration) -> bool {
    declaration.kind == DeclarationKind::Record
        && declaration.identity_origin == IdentityOrigin::Explicit
}

/// The position of the first authored record, if a scope already holds these
/// declarations. The outer `None` means that the caller must search.
pub(crate) fn held_record_position(declarations: &DeclarationIndex) -> Option<Option<usize>> {
    let index = scope(|index| std::ptr::eq(index.declarations, declarations))?;
    Some(
        *index
            .record
            .get_or_init(|| declarations.declarations().position(is_authored_record)),
    )
}

pub(crate) fn has_authored_record(declarations: &DeclarationIndex) -> bool {
    held_record_position(declarations).map_or_else(
        || declarations.declarations().any(is_authored_record),
        |position| position.is_some(),
    )
}
