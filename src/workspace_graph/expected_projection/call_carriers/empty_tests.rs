//! Only the new empty check is toggled. Both sides pay the current
//! classification invoice, including arity and stream dispatch.
use super::*;
use std::cell::Cell;

thread_local! {
    static PREVIOUS: Cell<bool> = const { Cell::new(false) };
}

pub(in super::super) fn previous_selected() -> bool {
    PREVIOUS.with(Cell::get)
}

pub(in super::super) fn previous<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PREVIOUS.with(|v| v.set(self.0));
        }
    }
    let _restore = Restore(PREVIOUS.with(|v| v.replace(true)));
    body()
}

#[test]
fn empty_selector_prices_both_name_words_and_reuses_no_stale_binding() {
    let strings: Vec<_> = (0..128).map(|i| format!("n{i}")).collect();
    let collision = "x".repeat(2 + Names::FILTER_BITS);
    let observe = || {
        let mut packed = Names {
            entries: [None; 128],
            len: 0,
        };
        let mut lazy = LazyNames {
            entries: [None; 128],
            len: 0,
            filter: Cell::new(0),
        };
        let query = |packed: &Names<'_>, lazy: &LazyNames<'_>, name: &str, expected: bool| {
            let mut a = Proof::default();
            let mut b = Proof::default();
            assert_eq!(packed.contains(name, &mut a), expected);
            assert_eq!(lazy.has_name(name, &mut b), expected);
            [a.bytes, b.bytes]
        };
        let empty = query(&packed, &lazy, "n0", false);
        let mut proof = Proof::default();
        for word in &strings {
            assert!(packed.insert(word, &mut proof));
            assert!(lazy.insert(word, &mut proof));
        }
        assert!(!packed.insert("overflow", &mut proof));
        assert!(!lazy.insert("overflow", &mut proof));
        let first = query(&packed, &lazy, "n0", true);
        let last = query(&packed, &lazy, "n127", true);
        let miss = query(&packed, &lazy, &collision, false);
        packed.len = 0;
        lazy.len = 0;
        *lazy.filter.get_mut() = 0;
        assert_eq!(query(&packed, &lazy, "n0", false), empty);
        [empty, first, last, miss]
    };
    let old = previous(observe);
    let new = observe();
    let selector = size_of::<[usize; 2]>() + size_of::<[bool; 2]>();
    let entry = size_of::<(&Names<'_>, &str)>() + 2 * size_of::<&Proof>();
    let answer = size_of::<bool>() + 2 * size_of::<&Proof>();
    let packed = size_of::<([usize; 24], [&str; 2], [bool; 4])>();
    let lazy = size_of::<([usize; 30], [&Cell<usize>; 2], [&str; 2], [bool; 6])>();
    assert_eq!(old[0], [entry + packed + answer, entry + lazy + answer]);
    assert_eq!(new[0], [entry + selector + answer; 2]);
    for (before, after) in old[1..].iter().zip(&new[1..]) {
        assert_eq!(*after, before.map(|fee| fee + selector));
    }
}
