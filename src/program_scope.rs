//! Lookups that stay cheap while one phase borrows a whole program.
//!
//! Most phases visit every function and ask the program the same questions for
//! each of them: which function or type has this identity, and does any function
//! use this feature. A linear search per question makes a phase quadratic.
//!
//! A phase that borrows a program calls [`enter`]. Until the returned guard is
//! dropped, this thread answers those questions from an index of ordinals. The
//! index is access data: it always gives the answer of the linear search (the
//! first match in program order) and proves nothing.
//!
//! Which program an index may answer for:
//! - The guard holds the borrow, so the entered program cannot change, move or
//!   be freed. While the guard lives, no other object has its addresses.
//! - A lookup compares the address and length of the queried slice with the
//!   entered one; a question about the program compares its address. Anything
//!   else (a clone, a rebuilt program, a selection) gets the linear search.
//! - Only the innermost phase is consulted. Entering any program, also a small
//!   one or the same one again, hides the outer index until its guard drops.
//!   A validator that enters therefore never reads an index of the phase that
//!   it checks.
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::rc::Rc;

use crate::hir::items::View;
use crate::hir::{
    DeclarationId, DeclarationIndex, DeclarationKind, FunctionInstanceId, IdentityOrigin,
    ResolvedFunction, ResolvedFunctionInstance, ResolvedFunctionTemplate, ResolvedProgram,
    ResolvedTypeDeclaration,
};

/// Below this many items a linear search costs less than an index.
const MINIMUM: usize = 64;

pub(crate) type LentParameters = BTreeMap<DeclarationId, BTreeSet<usize>>;

/// The innermost phase of this thread. A small program without generic
/// functions has no index.
struct Current {
    guard: u64,
    index: Option<Rc<Index>>,
}

thread_local! {
    static CURRENT: RefCell<Current> = const { RefCell::new(Current { guard: 0, index: None }) };
    static GUARDS: Cell<u64> = const { Cell::new(0) };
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
    Nodes,
}

/// A question about the body of one generic template. Each needs a walk of the
/// body, and most phases ask it for every expression of that body.
#[derive(Clone, Copy)]
pub(crate) enum TemplateFact {
    CollectionCall,
    IteratorStep,
}

/// The kind of exact template that an instance is searched for.
#[derive(Clone, Copy)]
pub(crate) enum Origin {
    Variant,
    OwnedRecord,
}

struct Index {
    program: *const ResolvedProgram,
    declarations: *const DeclarationIndex,
    functions: Order,
    instances: Order,
    types: Order,
    templates: Order,
    bodies: OnceCell<Vec<[OnceCell<bool>; 2]>>,
    origins: OnceCell<Vec<[OnceCell<Option<usize>>; 2]>>,
    facts: [OnceCell<bool>; 5],
    lent: OnceCell<Rc<LentParameters>>,
    record: OnceCell<Option<usize>>,
    /// A second index of the same program that only [`check`] uses.
    checker: OnceCell<Rc<Index>>,
}
impl Index {
    fn new(program: &ResolvedProgram) -> Rc<Self> {
        Rc::new(Self {
            program,
            declarations: &program.declarations,
            functions: Order::new(&program.functions),
            instances: Order::new(&program.function_instances),
            types: Order::new(&program.types),
            templates: Order::new(&program.function_templates),
            bodies: OnceCell::new(),
            origins: OnceCell::new(),
            facts: Default::default(),
            lent: OnceCell::new(),
            record: OnceCell::new(),
            checker: OnceCell::new(),
        })
    }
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
    /// The position of an item that starts `inside` bytes before this address.
    fn position<T>(&self, address: *const (), inside: usize) -> Option<usize> {
        let offset = (address as usize)
            .checked_sub(self.start as usize)?
            .checked_sub(inside)?;
        let size = std::mem::size_of::<T>();
        (offset % size == 0 && offset / size < self.length).then_some(offset / size)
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
    guard: u64,
    outer: Option<Current>,
    _program: PhantomData<&'a ResolvedProgram>,
}
impl Drop for ProgramScope<'_> {
    fn drop(&mut self) {
        CURRENT.with(|current| {
            let mut current = current.borrow_mut();
            // A guard that is not dropped in reverse order leaves no index.
            // Restoring one then could outlive the borrow that keeps it exact.
            *current = if current.guard == self.guard {
                self.outer.take()
            } else {
                None
            }
            .unwrap_or(Current {
                guard: 0,
                index: None,
            });
        });
    }
}

fn needs_index(program: &ResolvedProgram) -> bool {
    !program.function_templates.is_empty()
        || program.functions.len() >= MINIMUM
        || program.function_instances.len() >= MINIMUM
        || program.types.len() >= MINIMUM
}

fn replace<'a>(index: Option<Rc<Index>>) -> ProgramScope<'a> {
    let guard = GUARDS.with(|guards| {
        guards.set(guards.get() + 1);
        guards.get()
    });
    ProgramScope {
        guard,
        outer: Some(CURRENT.with(|current| current.replace(Current { guard, index }))),
        _program: PhantomData,
    }
}

/// Starts a phase over this program with a new index.
pub(crate) fn enter(program: &ResolvedProgram) -> ProgramScope<'_> {
    replace(needs_index(program).then(|| Index::new(program)))
}

/// Starts one small check inside a phase over the same program. All checks of
/// the phase share an index that the phase itself never reads or fills. Outside
/// such a phase the check searches linearly.
pub(crate) fn check(program: &ResolvedProgram) -> ProgramScope<'_> {
    replace(
        index_of(program).map(|index| Rc::clone(index.checker.get_or_init(|| Index::new(program)))),
    )
}

fn current(matches: impl Fn(&Index) -> bool) -> Option<Rc<Index>> {
    CURRENT.with(|current| {
        current
            .borrow()
            .index
            .as_ref()
            .filter(|index| matches(index))
            .cloned()
    })
}
fn index_of(program: &ResolvedProgram) -> Option<Rc<Index>> {
    current(|index| std::ptr::eq(index.program, program))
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
        current(|index| T::order(index).covers(items))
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
    match index_of(program) {
        Some(index) => *index.facts[fact as usize].get_or_init(compute),
        None => compute(),
    }
}

/// The answer to one question about the body of this template, computed once in
/// a scope that holds it.
pub(crate) fn template_fact(
    template: &ResolvedFunctionTemplate,
    fact: TemplateFact,
    compute: impl FnOnce() -> bool,
) -> bool {
    let address = std::ptr::from_ref(template).cast();
    let held = |index: &Index| {
        index
            .templates
            .position::<ResolvedFunctionTemplate>(address, 0)
    };
    let Some((index, at)) =
        current(|index| held(index).is_some()).and_then(|index| held(&index).map(|at| (index, at)))
    else {
        return compute();
    };
    let bodies = index.bodies.get_or_init(|| {
        (0..index.templates.length)
            .map(|_| Default::default())
            .collect()
    });
    *bodies[at][fact as usize].get_or_init(compute)
}

/// The position of the exact template of a held instance, searched once in a
/// scope. A function that is not a member of the held instances is searched
/// again each time.
pub(crate) fn instance_origin(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    origin: Origin,
    compute: impl FnOnce() -> Option<usize>,
) -> Option<usize> {
    let address = std::ptr::from_ref(function).cast();
    let held = |index: &Index| {
        index.instances.position::<ResolvedFunctionInstance>(
            address,
            std::mem::offset_of!(ResolvedFunctionInstance, function),
        )
    };
    let Some((index, at)) = current(|index| {
        std::ptr::eq(index.declarations, program.declarations())
            && index.templates.covers(program.function_templates())
            && index.instances.covers(program.function_instances())
    })
    .and_then(|index| held(&index).map(|at| (index, at))) else {
        return compute();
    };
    let origins = index.origins.get_or_init(|| {
        (0..index.instances.length)
            .map(|_| Default::default())
            .collect()
    });
    *origins[at][origin as usize].get_or_init(compute)
}

pub(crate) fn lent_parameters(
    program: &ResolvedProgram,
    compute: impl FnOnce() -> LentParameters,
) -> Rc<LentParameters> {
    match index_of(program) {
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
    let index = current(|index| std::ptr::eq(index.declarations, declarations))?;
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
