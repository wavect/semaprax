//! Invocation-local cooperative deadline, used only by private case tests.
use std::cell::Cell;
use std::time::Instant;
thread_local! { static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) }; }
pub(crate) fn expired() -> bool {
    DEADLINE.with(|d| d.get().is_some_and(|t| Instant::now() >= t))
}
pub(crate) fn with<T>(deadline: Instant, run: impl FnOnce() -> T) -> T {
    struct Reset(Option<Instant>);
    impl Drop for Reset {
        fn drop(&mut self) {
            DEADLINE.with(|d| d.set(self.0));
        }
    }
    let previous = DEADLINE.with(|d| d.replace(Some(deadline)));
    let _reset = Reset(previous);
    run()
}
