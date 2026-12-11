//! Isolated differential for the measured candidate's exact lookup and reset.
//! Synthetic key/payload destructors expose order without allocator inference.
use std::cell::RefCell;
use std::rc::Rc;
const NIL: usize = usize::MAX;
type Events = Rc<RefCell<Vec<(char, usize)>>>;
struct Logged(char, usize, Events);
impl Drop for Logged {
    fn drop(&mut self) {
        self.2.borrow_mut().push((self.0, self.1));
    }
}
struct Node {
    key: Logged,
    fact: usize,
}
#[allow(dead_code)]
struct InlineNode {
    key: Logged,
    fact: Option<Logged>,
}
#[derive(Default)]
struct Arena {
    nodes: Vec<Node>,
    payloads: Vec<Option<Logged>>,
}
impl Arena {
    fn append(&mut self, log: &Events, id: usize, call: bool) {
        let key = Logged('k', id, log.clone());
        let fact = if call {
            let ordinal = self.payloads.len();
            self.payloads.push(Some(Logged('p', id, log.clone())));
            ordinal
        } else {
            NIL
        };
        self.nodes.push(Node { key, fact });
    }
    fn by_key(&self, id: usize) -> Option<&Option<Logged>> {
        self.nodes
            .iter()
            .find(|node| node.key.1 == id)
            .map(|node| self.fact_at(node))
    }
}
include!(env!("OPT946_ORDER_METHODS"));
impl Drop for Arena {
    fn drop(&mut self) {
        self.clear_ordered();
    }
}
fn inline(log: &Events, call: impl Fn(usize) -> bool, n: usize) -> Vec<InlineNode> {
    (0..n)
        .map(|id| InlineNode {
            key: Logged('k', id, log.clone()),
            fact: call(id).then(|| Logged('p', id, log.clone())),
        })
        .collect()
}
#[test]
fn exact_borrowed_none_lookup_preserves_missing_and_some() {
    let log = Events::default();
    let mut arena = Arena::default();
    for id in 0..10 {
        arena.append(&log, id, id % 3 == 0);
    }
    assert!(matches!(arena.by_key(99), None));
    assert!(matches!(arena.by_key(1), Some(None)));
    assert!(matches!(arena.by_key(6), Some(Some(Logged('p', 6, _)))));
    assert!(std::ptr::eq(arena.by_key(6).unwrap(), &arena.payloads[2]));
}
#[test]
fn clear_and_partial_unwind_follow_inline_key_then_fact_drop_order() {
    for call in [|_| false, |_| true, |id| id % 3 != 1] as [fn(usize) -> bool; 3] {
        for prefix in 0..33 {
            let log = Events::default();
            let oracle = Events::default();
            drop(inline(&oracle, call, prefix));
            let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut arena = Arena::default();
                for id in 0..prefix {
                    arena.append(&log, id, call(id));
                }
                panic!("synthetic failure after arbitrary committed prefix");
            }));
            assert!(unwind.is_err());
            assert_eq!(*log.borrow(), *oracle.borrow());
        }
        let log = Events::default();
        let oracle = Events::default();
        let mut arena = Arena::default();
        let mut capacity = None;
        for n in [33, 1, 16, 2, 33, 1] {
            for id in 0..n {
                arena.append(&log, id, call(id));
            }
            drop(inline(&oracle, call, n));
            let current = (arena.nodes.capacity(), arena.payloads.capacity());
            assert_eq!(*capacity.get_or_insert(current), current);
            arena.clear_ordered();
            assert!(arena.nodes.is_empty() && arena.payloads.is_empty());
            assert_eq!(*log.borrow(), *oracle.borrow());
        }
    }
}
