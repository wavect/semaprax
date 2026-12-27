//! Compile the exact prior AVL and its paid receiver on the same inputs.
use crate::bounded_output::{cfg_reservation::CfgReservation, with_limit_usage_refusal};
use crate::diagnostic::Diagnostic;
use crate::hir::{ExpressionId, OwnershipMode, ValueId};
use crate::loan_plan::cfg_directory::{tree as compact, Map as CompactMap};
use crate::loan_plan::storage;
use crate::test_allocation_observer::measure;
use std::mem::size_of;

mod tree;

pub(super) struct Map<K, V> {
    root: Option<Box<tree::Node<K, V>>>,
    len: usize,
}
impl<K: Ord, V> Map<K, V> {
    pub(super) fn new(payer: &CfgReservation) -> Result<Self, Diagnostic> {
        payer
            .reserve(std::mem::size_of::<Self>())
            .map_err(|_| storage::marker())?;
        Ok(Self { root: None, len: 0 })
    }
    pub(super) fn get(&self, key: &K) -> Option<&V> {
        tree::get(self.root.as_deref(), key)
    }
    pub(super) fn contains_key(&self, key: &K) -> bool {
        self.get(key).is_some()
    }
    fn insert(
        &mut self,
        key: K,
        value: V,
        payer: &CfgReservation,
    ) -> Result<Option<V>, Diagnostic> {
        payer.reserve(0).map_err(|_| storage::marker())?;
        let mut leaf = if self.get(&key).is_none() {
            let Some(bytes) = std::mem::size_of::<tree::Node<K, V>>().checked_mul(2) else {
                payer.arithmetic();
                return Err(storage::marker());
            };
            let _allocation_stage = crate::bounded_output::loan_allocation_stage_guard(
                crate::bounded_output::ReservationStage::LoanOrderedDirectoryNode,
            );
            // Box heap and literal initializer are paid before construction.
            payer.reserve(bytes).map_err(|_| storage::marker())?;
            Some(Box::new(tree::Node::leaf(key, value)))
        } else {
            return Ok(tree::replace(&mut self.root, &key, value));
        };
        // No allocation, payer call or failure follows the prepared leaf.
        tree::insert(&mut self.root, &mut leaf);
        self.len += 1;
        Ok(None)
    }
}

#[test]
fn compact_height_compiles_the_complete_previous_tree_and_map() {
    use sha2::{Digest, Sha256};
    let prior = include_str!("height_tests/tree.rs");
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(prior.as_bytes()))
        ),
        "78341b54c85969c46c539c2d8af0e5e5b40c7ddb94bb5d25a669e13b4d315c7b"
    );
    let production = include_str!("../../cfg_directory.rs");
    let start = "pub(super) struct Map<";
    let receiver = production
        .split_once(start)
        .unwrap()
        .1
        .split_once("pub(super) struct Set<")
        .unwrap()
        .0;
    assert_eq!(
        include_str!("height_tests.rs")
            .split_once(start)
            .unwrap()
            .1
            .split_once("#[test]")
            .unwrap()
            .0
            .trim(),
        receiver.trim()
    );
}

fn compare<K: Ord + Clone, V: Copy + Eq>(mut keys: Vec<K>, initial: V, replacement: V) {
    keys.sort();
    assert_eq!(keys.len(), 7);
    let old = size_of::<tree::Node<K, V>>();
    let new = size_of::<compact::Node<K, V>>();
    assert_eq!(size_of::<Map<K, V>>(), size_of::<CompactMap<K, V>>());
    assert!(new <= old);
    #[cfg(target_pointer_width = "64")]
    assert_eq!(old - new, 8);
    let setup = size_of::<CfgReservation>() + 46 + size_of::<Map<K, V>>();
    // LL, RR, LR and RL rotations. The last insertion is always the
    // largest key so the one-short run retains the first six in order.
    for prefix in [[2, 1, 0], [0, 1, 2], [2, 0, 1], [0, 2, 1]] {
        let order = prefix.into_iter().chain([4, 3, 5, 6]);
        macro_rules! observe {
            ($map:ident, $tree:ident, $node:ident, $short:ident) => {{
                let exact = setup + 2 * keys.len() * $node;
                let n = keys.len() - $short;
                let ((height, actual), refused, used, first) =
                    with_limit_usage_refusal(exact - $short, || {
                        measure(|| {
                            let owner = CfgReservation::acquire().unwrap();
                            let mut map = $map::new(&owner).unwrap();
                            for i in order.clone() {
                                let key = &keys[i];
                                let inserted = map.insert(key.clone(), initial, &owner);
                                if i == n {
                                    assert!(inserted.is_err());
                                    let selected = owner.first().unwrap();
                                    assert_eq!(owner.reserve(0), Err(selected));
                                    assert_eq!(owner.reserve(1), Err(selected));
                                    assert!(map.insert(keys[0].clone(), initial, &owner).is_err());
                                    assert!(!map.contains_key(key));
                                } else {
                                    assert!(matches!(inserted, Ok(None)));
                                    assert!(matches!(map.insert(key.clone(), replacement, &owner), Ok(Some(v)) if v == initial));
                                }
                            }
                            assert_eq!(map.len, n);
                            assert!($tree::keys(map.root.as_deref()).eq(&keys[..n]));
                            assert!(keys[..n].iter().all(|key| map.get(key) == Some(&replacement)));
                            let height = $tree::height(&map.root);
                            drop(map);
                            drop(owner);
                            height
                        })
                    });
                assert_eq!(refused, $short == 1);
                assert_eq!(first.is_some(), refused);
                if let Some(first) = first {
                    assert_eq!(first.requested, 2 * $node);
                    assert_eq!(first.remaining, 2 * $node - 1);
                    assert_eq!(first.floor, 0);
                }
                assert_eq!(used, setup + 2 * n * $node);
                assert_eq!(actual.allocations, 1 + n);
                assert_eq!(actual.reallocations, 0);
                assert_eq!(actual.allocated, 46 + n * $node);
                assert_eq!(actual.freed, actual.allocated);
                assert_eq!(actual.live, 0);
                assert!(!actual.invalid);
                height
            }};
        }
        for short in [0, 1] {
            let previous = observe!(Map, tree, old, short);
            let current = observe!(CompactMap, compact, new, short);
            assert_eq!(previous, current);
        }
    }
    eprintln!(
        "OPT3332 {} old={old} new={new} debit_saved_per_node={}",
        std::any::type_name::<(K, V)>(),
        2 * (old - new)
    );
}

#[test]
fn compact_height_real_layouts_exact_short_sticky_and_drop() {
    compare(
        (0..7)
            .map(|i| ExpressionId::from_owned(format!("cfg.{i}")))
            .collect(),
        None,
        Some([2u16, 3]),
    );
    compare(
        (0..7)
            .map(|i| ValueId::intrinsic_parameter("cfg", i))
            .collect(),
        OwnershipMode::Borrow,
        OwnershipMode::Own,
    );
    compare((0..7u16).collect(), (), ());
}

#[test]
fn compact_height_removal_rebalances_and_drains_in_order() {
    macro_rules! exercise {
        ($tree:ident) => {{
            let mut root = None;
            for i in 0..4096u16 {
                let key = (i * 13) % 4096;
                let mut leaf = Some(Box::new($tree::Node::leaf(key, ())));
                $tree::insert(&mut root, &mut leaf);
                assert!(leaf.is_none());
            }
            for i in (0..4096u16).step_by(2) {
                assert_eq!($tree::remove(&mut root, &i), Some(()));
                assert_eq!($tree::remove(&mut root, &i), None);
            }
            let height = $tree::height(&root);
            let mut result = Vec::with_capacity(2048);
            $tree::drain(root, &mut result);
            assert!(result.into_iter().eq((1..4096u16).step_by(2)));
            height
        }};
    }
    assert_eq!(exercise!(tree), exercise!(compact));
}
