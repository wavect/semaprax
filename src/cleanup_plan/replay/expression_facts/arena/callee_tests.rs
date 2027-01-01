//! #3336. Replay the backing and payload frontier, not a second implementation
//! of AVL construction. The production collectors supply the same published
//! prefix, topology and held HIR to both arms. No savings for unchanged work,
//! scratch or drop are claimed. No candidate code enters a shipping build.
use super::*;
use crate::cleanup_plan::replay::expression_facts::with_budget;
use crate::hir::{CompilerDeclaration, ResolvedHostCommandOperation as Op};
use crate::test_allocation_observer::{measure, Metrics};
use physical_storage::{PhysicalRefusal, PhysicalReservation};
use std::borrow::Cow;
use std::mem::size_of;
use std::ptr;

// Exhaustive without a discriminant cast, lookup allocation, lazy initializer
// or authority from spelling. ALL is fixture input only, not a runtime table.
macro_rules! identities {
    ($($op:ident),+ $(,)?) => {
        const ALL: &[Op] = &[$(Op::$op),+];
        fn command(op: Op) -> &'static DeclarationId {
            match op {
                $(Op::$op => {
                    static ID: DeclarationId =
                        DeclarationId::compiler(CompilerDeclaration::Command(Op::$op));
                    &ID
                }),+
            }
        }
    };
}

identities!(
    ArgsLen,
    ArgUtf8,
    StdinRead,
    StdinStreamOpen,
    StdinStreamNext,
    StderrWrite,
    StdoutAppend,
    StderrAppend,
    NetConnect,
    NetSend,
    NetRecv,
    NetStreamStdout,
    NetWait,
    NetClose,
    NetTlsConnect,
    NetListen,
    NetAccept,
    NetCloseListener,
    NetTlsAccept,
    HttpsGet,
    HttpsPost,
    HttpsGetRedirect,
    FileRead,
    FileWriteNew,
    FileStat,
    FileList,
    FileCreateDir,
    FileRemove,
    FileWriteAtomic,
    FileWriteAtomicChecked,
    EnvLen,
    EnvNameUtf8,
    EnvValueUtf8,
    ProcessRun,
    ProcessRunChecked,
    ClockRead,
    HostRandomBytes,
    HostUuidV4,
    FileListChecked,
    HttpsGetPublic,
);

// Fixed deployed data, not a charge on every invocation. This excludes code,
// linker padding and any dispatch table the optimizer might generate.
const STATIC_BYTES: usize = ALL.len() * size_of::<DeclarationId>();

#[test]
fn every_command_borrows_a_distinct_fixed_identity_without_initialization() {
    let ((), m) = measure(|| {
        for (i, &op) in ALL.iter().enumerate() {
            let id = command(op);
            assert!(ptr::eq(id, command(op)));
            assert_eq!(
                id,
                &DeclarationId::compiler(CompilerDeclaration::Command(op))
            );
            assert_eq!(id.as_str(), crate::command_io_ops::id(op));
            for &prior in &ALL[..i] {
                assert!(!ptr::eq(id, command(prior)));
                assert_ne!(id, command(prior));
            }
        }
    });
    assert_eq!((m.allocations, m.reallocations, m.live), (0, 0, 0));
    assert!(!m.invalid);
    assert_eq!(ALL.len(), 40);
}

// Positive bank at each host dispatch for payment, work accounting, actual
// and formal selector packets, binding, return and receipt. No subtraction for
// the old compiler ID constructor or a narrower staging/failure receiver.
type Capacity<'a, 'p> = capacity::FactCapacity<'a, 'p>;
type Failure = capacity::Failure;
const SELECT: usize = 4 * size_of::<(&mut Capacity<'_, '_>, usize)>()
    + 4 * size_of::<Result<(), Failure>>()
    + 2 * size_of::<Op>()
    + 2 * size_of::<&DeclarationId>()
    + 2 * size_of::<usize>();

struct Fact<'h> {
    callee: &'h DeclarationId,
    instance: Option<&'h FunctionInstanceId>,
    arguments: call_payload::Arguments<'h>,
    type_arguments: call_payload::Types<'h>,
}

// Same key-before-fact field order as Node. Only key can own shared backing
// here. The prior owned host identity was compiler-static, never Arc-backed.
struct Compact<'h> {
    key: ExpressionId,
    fact: Option<Fact<'h>>,
    left: usize,
    right: usize,
    parent: usize,
    next: usize,
    height: u8,
}

trait Stored<'h>: Sized {
    const FEE: usize;
    fn copy(
        node: &Node<'h>,
        expr: &'h ResolvedExpr,
        cap: &mut Capacity<'h, '_>,
    ) -> Result<Self, Failure>;
    fn check(&self, node: &Node<'h>);
}

impl<'h> Stored<'h> for Node<'h> {
    const FEE: usize = 0;
    fn copy(
        node: &Node<'h>,
        _: &'h ResolvedExpr,
        _: &mut Capacity<'h, '_>,
    ) -> Result<Self, Failure> {
        Ok(Node {
            key: node.key.clone(),
            fact: node.fact.clone(),
            left: node.left,
            right: node.right,
            parent: node.parent,
            next: node.next,
            height: node.height,
        })
    }

    fn check(&self, node: &Node<'h>) {
        assert_eq!(self.key, node.key);
        assert_eq!(self.next, node.next);
        assert_eq!(self.fact.is_some(), node.fact.is_some());
    }
}

impl<'h> Stored<'h> for Compact<'h> {
    const FEE: usize = SELECT;
    fn copy(
        node: &Node<'h>,
        expr: &'h ResolvedExpr,
        cap: &mut Capacity<'h, '_>,
    ) -> Result<Self, Failure> {
        let fact = if let Some(old) = &node.fact {
            let callee = match (&expr.kind, &old.callee) {
                (ResolvedExprKind::HostCommandCall(call), Cow::Owned(_)) => {
                    cap.arena_reserve_array::<u8>(SELECT)?;
                    cap.arena_work(1)?;
                    command(call.operation)
                }
                (ResolvedExprKind::HostCommandCall(_), _) => panic!("changed command producer"),
                (_, Cow::Borrowed(id)) => *id,
                (_, Cow::Owned(_)) => panic!("unknown owned callee"),
            };
            Some(Fact {
                callee,
                instance: old.instance,
                arguments: old.arguments,
                type_arguments: old.type_arguments,
            })
        } else {
            None
        };
        Ok(Self {
            key: node.key.clone(),
            fact,
            left: node.left,
            right: node.right,
            parent: node.parent,
            next: node.next,
            height: node.height,
        })
    }

    fn check(&self, node: &Node<'h>) {
        assert_eq!(self.key, node.key);
        assert_eq!(self.key.as_str().as_ptr(), node.key.as_str().as_ptr());
        assert_eq!(
            (self.left, self.right, self.parent, self.next, self.height),
            (node.left, node.right, node.parent, node.next, node.height)
        );
        match (&self.fact, &node.fact) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                assert_eq!(a.callee, b.callee.as_ref());
                if let Cow::Borrowed(id) = &b.callee {
                    assert!(ptr::eq(a.callee, *id));
                }
                assert_eq!(a.instance, b.instance);
                assert_eq!(a.arguments, b.arguments);
                assert_eq!(a.type_arguments, b.type_arguments);
            }
            _ => panic!("changed call presence"),
        }
    }
}

struct Input<'h> {
    function: &'h ResolvedFunction,
    arena: Arena<'h>,
    exprs: Vec<&'h ResolvedExpr>,
    payload: usize,
    hosts: usize,
}

fn input(function: &ResolvedFunction, selected: bool) -> Input<'_> {
    let (arena, refused, paid) = crate::bounded_output::with_limit_usage(usize::MAX, || {
        let mut budget = ReplayBudget::new();
        if selected {
            budget.payer = AllocationPayer::SelectedReservation;
            budget.physical = Some(Box::new(PhysicalReservation::new(usize::MAX)));
        }
        let Facts::Arena(arena) = with_budget(function, &mut budget).unwrap() else {
            panic!("expected arena")
        };
        assert!(arena.balanced());
        arena
    });
    assert!(!refused && paid > 0);
    let mut expressions = std::collections::BTreeMap::new();
    crate::hir::function_value::walk(function, |expr| {
        assert!(expressions.insert(&expr.id, expr).is_none());
    });
    let mut payload = 0;
    let mut hosts = 0;
    let mut exprs = Vec::new();
    for node in &arena.nodes {
        let expr = expressions.remove(&node.key).unwrap();
        if let Some(fact) = &node.fact {
            assert!(fact.instance.is_none() && fact.type_arguments.is_empty());
            payload +=
                fact.callee.as_str().len() + fact.arguments.len() * size_of::<ExpressionId>();
        }
        if matches!(expr.kind, ResolvedExprKind::HostCommandCall(_)) {
            assert!(node.fact.is_some());
            hosts += 1;
        }
        exprs.push(expr);
    }
    assert!(expressions.is_empty());
    Input {
        function,
        arena,
        exprs,
        payload,
        hosts,
    }
}

// Same paid cursor and expression charges in both windows. The original
// collector already checked uniqueness and insert work. Only replay actual
// replacement requests, moves, dispatch and per-lease clear, in that order.
fn replay<'h, T: Stored<'h>>(
    inputs: &[&Input<'h>],
    selected: bool,
    physical: &mut PhysicalReservation,
) -> Result<(), Failure> {
    let mut rows = Vec::<T>::new();
    for input in inputs {
        let payer = if selected {
            capacity::Payer::Selected(physical)
        } else {
            capacity::Payer::ActiveBuilder
        };
        let mut cap = Capacity::with_payer(input.function, payer)?;
        let mut work = cap.remaining_arena_work();
        for (node, &expr) in input.arena.nodes.iter().zip(&input.exprs) {
            cap.arena_reserve_array::<T>(0)?;
            if rows.len() == rows.capacity() {
                let target =
                    physical_storage::replay_growth_capacity(rows.capacity(), rows.len() + 1)
                        .unwrap();
                cap.arena_reserve_array::<T>(target)?;
                cap.arena_work(rows.len())?;
                work -= rows.len();
                let mut replacement = Vec::new();
                replacement.try_reserve_exact(target).unwrap();
                assert_eq!(replacement.capacity(), target);
                replacement.append(&mut rows);
                rows = replacement;
            }
            cap.arena_expression(expr)?;
            rows.push(T::copy(node, expr, &mut cap)?);
        }
        let extra = if T::FEE == 0 { 0 } else { input.hosts };
        assert_eq!(cap.remaining_arena_work(), work - input.arena.len() - extra);
        assert_eq!(rows.len(), input.arena.len());
        for (row, node) in rows.iter().zip(&input.arena.nodes) {
            row.check(node);
        }
        rows.clear();
    }
    Ok(())
}

fn observe<'h, T: Stored<'h>>(inputs: &[&Input<'h>], selected: bool) -> (usize, Metrics) {
    let last = inputs
        .iter()
        .map(|x| x.arena.len())
        .max()
        .unwrap()
        .next_power_of_two();
    let backing = (2 * last - 1) * size_of::<T>();
    let cursor = size_of::<Capacity<'_, '_>>() + size_of::<[FactFrame<'_>; 514]>();
    let exact = backing
        + inputs
            .iter()
            .map(|i| cursor + i.payload + i.hosts * T::FEE)
            .sum::<usize>();
    let mut complete = None;
    for limit in [exact, exact - 1, 0] {
        let mut physical = PhysicalReservation::new(if selected { limit } else { usize::MAX });
        let ((result, metrics), refused, paid) = crate::bounded_output::with_limit_usage(
            if selected { usize::MAX } else { limit },
            || {
                let record = measure(|| replay::<T>(inputs, selected, &mut physical));
                if record.0.is_err() {
                    if selected {
                        assert_eq!(physical.reserve(0), Err(PhysicalRefusal::LocalLimit));
                    } else {
                        assert!(crate::bounded_output::active_refused());
                    }
                }
                record
            },
        );
        assert_eq!(refused, !selected && limit < exact);
        assert_eq!(physical.charged(), if selected { paid } else { 0 });
        assert!(!metrics.invalid);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.freed, metrics.allocated);
        assert_eq!(metrics.reallocations, 0);
        assert!(metrics.allocated <= paid && paid <= limit);
        if limit == exact {
            result.unwrap();
            assert_eq!(paid, exact);
            assert_eq!(metrics.allocated, backing);
            assert_eq!(metrics.highwater, (last + last / 2) * size_of::<T>());
            complete = Some(metrics);
        } else {
            assert!(result.unwrap_err().physical);
            if limit == 0 {
                assert_eq!(metrics.allocations, 0);
            }
        }
    }
    (exact, complete.unwrap())
}

fn fixture() -> ResolvedProgram {
    let nested = (0..24).fold("1".to_owned(), |body, _| format!("id({body})"));
    let source = format!(
        r#"module callee.facts;
permit {{ clock.read }}
@id("plain") fn id(x:i64)->i64 {{ x }}
@id("dense") fn dense()->i64 {{ {nested} }}
@id("host") fn sample()->i64 uses {{ clock.read }} {{ clock_read() }}
@id("mixed") fn mixed()->i64 uses {{ clock.read }} {{ id(clock_read()) + id(2) }}
@id("entry") fn main()->i64 {{ dense() }}
"#
    );
    crate::hir::resolve(&crate::check(&source, "callee.spx").unwrap()).unwrap()
}

#[test]
fn borrowed_callee_backing_and_dispatch_through_drop() {
    let program = fixture();
    let old = size_of::<Node<'_>>();
    let new = size_of::<Compact<'_>>();
    eprintln!(
        "OPT3336 bits={} callee={}->{} row={old}->{new} select={SELECT} static={STATIC_BYTES}",
        usize::BITS,
        size_of::<Cow<'_, DeclarationId>>(),
        size_of::<&DeclarationId>()
    );
    for selected in [false, true] {
        let get = |id: &str| {
            input(
                program
                    .functions
                    .iter()
                    .find(|f| f.id.as_str() == id)
                    .unwrap(),
                selected,
            )
        };
        let plain = get("plain");
        let dense = get("dense");
        let host = get("host");
        let mixed = get("mixed");
        assert!(plain.arena.nodes.iter().all(|n| n.fact.is_none()));
        assert_eq!(
            dense
                .arena
                .nodes
                .iter()
                .filter(|n| n.fact.is_some())
                .count(),
            24
        );
        assert_eq!(
            (plain.hosts, dense.hosts, mixed.hosts, host.hosts),
            (0, 0, 1, 1)
        );
        for (name, inputs) in [
            ("plain", vec![&plain]),
            ("dense", vec![&dense]),
            ("mixed", vec![&mixed]),
            ("host", vec![&host]),
            ("alternating", vec![&plain, &dense, &mixed, &host, &dense]),
            ("warm-host", vec![&host; 16]),
        ] {
            let count = inputs.iter().map(|x| x.arena.len()).sum::<usize>();
            let hosts = inputs.iter().map(|x| x.hosts).sum::<usize>();
            let (before, a) = observe::<Node<'_>>(&inputs, selected);
            let (after, b) = observe::<Compact<'_>>(&inputs, selected);
            assert_eq!(a.allocations, b.allocations);
            assert_eq!(a.allocated / old, b.allocated / new);
            assert_eq!(after - b.allocated, before - a.allocated + hosts * SELECT);
            eprintln!(
                "OPT3336 {name} selected={selected} rows={count} hosts={hosts} debit={before}->{after} static={STATIC_BYTES} {a:?}->{b:?}"
            );
        }
    }
}

// A command is selected *before* duplicate detection. Its cost cannot be
// skipped because publication ultimately fails. Let the actual prepared
// insertion decide; neither a stored non-call nor a call may be replaced.
#[test]
fn command_dispatch_precedes_duplicate_without_replacing_either_kind() {
    let program = fixture();
    let function = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "host")
        .unwrap();
    for selected in [false, true] {
        let mut input = input(function, selected);
        let host = input
            .exprs
            .iter()
            .position(|e| matches!(e.kind, ResolvedExprKind::HostCommandCall(_)))
            .unwrap();
        let plain = input
            .arena
            .nodes
            .iter()
            .position(|n| n.fact.is_none())
            .unwrap();
        let ((), refused, paid) = crate::bounded_output::with_limit_usage(usize::MAX, || {
            let mut physical = PhysicalReservation::new(usize::MAX);
            let mut budget = ReplayBudget::new();
            let payer = if selected {
                budget.payer = AllocationPayer::SelectedReservation;
                capacity::Payer::Selected(&mut physical)
            } else {
                capacity::Payer::ActiveBuilder
            };
            let mut cap = Capacity::with_payer(function, payer).unwrap();
            let arena = &mut input.arena;
            let len = arena.len();
            for index in [plain, host] {
                arena.reserve_next(&mut cap).unwrap();
                let other = if index == plain { host } else { plain };
                let expr = input.exprs[other];
                cap.arena_expression(expr).unwrap();
                let key = arena.nodes[index].key.clone();
                let original = arena.nodes[index].fact.clone();
                let replacement = arena.nodes[other].fact.clone();
                let work = cap.remaining_arena_work();
                let mut pending = Compact::copy(&arena.nodes[other], expr, &mut cap).unwrap();
                pending.key = key.clone();
                assert_eq!(pending.fact.is_some(), index == plain);
                assert_eq!(
                    cap.remaining_arena_work(),
                    work - usize::from(index == plain)
                );
                arena
                    .prepare_insert_work_with_capacity::<errors::Selected>(
                        function,
                        &key,
                        &mut budget,
                        &mut cap,
                    )
                    .unwrap();
                assert!(!arena.insert(key, replacement, &mut cap).unwrap());
                drop(pending);
                assert_eq!(arena.len(), len);
                assert!(arena.balanced());
                assert_eq!(
                    arena.nodes[index].fact.as_ref().map(|f| &f.callee),
                    original.as_ref().map(|f| &f.callee)
                );
            }
            assert_eq!(physical.charged() > 0, selected);
        });
        assert!(!refused && paid > 0);
    }
}
