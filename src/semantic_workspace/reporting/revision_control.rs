//! Run the same authenticated reporting stack with either revision constructor.
//! Neither route changes a reservation, the finite limit, or the independent replay.
use std::cell::Cell;

thread_local! {
    static TRIAL: Cell<Option<(bool, Option<usize>)>> = const { Cell::new(None) };
}

pub(super) fn observe(controls: usize) -> bool {
    let Some((previous, observed)) = TRIAL.get() else {
        return false;
    };
    assert!(observed.is_none());
    TRIAL.set(Some((
        previous,
        Some(
            controls
                .checked_add(super::LIMIT_SELECTION_CONTROLS)
                .unwrap(),
        ),
    )));
    previous
}

pub(crate) fn measure(previous: bool, operation: impl FnOnce()) -> usize {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRIAL.set(None);
        }
    }
    assert!(TRIAL.get().is_none());
    let _reset = Reset;
    TRIAL.set(Some((previous, None)));
    operation();
    TRIAL.get().unwrap().1.expect("one reporting preflight")
}
