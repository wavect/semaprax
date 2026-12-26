//! The host stack of an evaluation thread, and the call that would outgrow it.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Reserved address space of an evaluation thread. Only the pages a program
/// reaches use memory. 256 calls in ordinary expressions need a small part.
const FULL_BYTES: usize = if cfg!(target_pointer_width = "64") {
    512 * 1024 * 1024
} else {
    FALLBACK_BYTES
};

/// What a host that refuses `FULL_BYTES` gets, for example one with a low
/// `ulimit -v` or with memory overcommit turned off.
const FALLBACK_BYTES: usize = 64 * 1024 * 1024;

/// Stack size of an evaluation thread on this host. The first call learns
/// whether the host grants the full reservation, twice at the same time: the
/// command line waits on one such thread for another.
pub fn evaluation_stack_bytes() -> usize {
    static BYTES: OnceLock<usize> = OnceLock::new();
    *BYTES.get_or_init(|| granted(|bytes| starts(bytes, || starts(bytes, || true))))
}

/// Whether a thread with a stack of `bytes` starts and `inside` holds there.
fn starts(bytes: usize, inside: impl FnOnce() -> bool + Send) -> bool {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(bytes)
            .spawn_scoped(scope, inside)
            .is_ok_and(|thread| thread.join().unwrap_or(false))
    })
}

fn granted(reserve: impl Fn(usize) -> bool) -> usize {
    if reserve(FULL_BYTES) {
        FULL_BYTES
    } else {
        FALLBACK_BYTES
    }
}

/// No refusal: a depth no call reaches.
const NOT_REFUSED: usize = usize::MAX;

/// The call depth at which an evaluation ran out of stack. The thread that
/// waits for an evaluation shares it with the evaluation thread.
pub(crate) type Refusal = Arc<AtomicUsize>;

thread_local! {
    /// The highest stack address a call of this thread has seen.
    static BASE: Cell<usize> = const { Cell::new(0) };
    static REFUSED: RefCell<Refusal> = RefCell::new(Arc::new(AtomicUsize::new(NOT_REFUSED)));
}

/// The record of the calling thread, cleared, to hand to an evaluation thread.
pub(crate) fn current() -> Refusal {
    REFUSED.with_borrow(|refused| {
        refused.store(NOT_REFUSED, Ordering::Relaxed);
        Arc::clone(refused)
    })
}

pub(crate) fn adopt(refused: Refusal) {
    REFUSED.set(refused);
}

/// Whether the call at `depth` could overflow the stack, where the host would
/// end the process. One call may use a sixteenth: at the full size that is 128
/// nested levels of an unoptimized build.
#[inline(never)]
pub(super) fn is_low(depth: usize) -> bool {
    let marker = 0_u8;
    let here = std::ptr::from_ref(&marker) as usize;
    let bytes = evaluation_stack_bytes();
    // A Wasm pointer tracks the linear-memory stack, but the engine
    // also keeps a separate, smaller stack of host calls. Recursive
    // evaluation can exhaust that stack while the marker is still high.
    // Count physical evaluator frames only. The iterative scalar machine
    // can still use the full language depth without nesting host calls.
    let host_limit = cfg!(target_family = "wasm") && depth >= 128;
    let low = host_limit
        || BASE.with(|base| {
            base.set(base.get().max(here));
            base.get() - here > bytes - bytes / 16
        });
    if low {
        REFUSED.with_borrow(|refused| refused.store(depth, Ordering::Relaxed));
    }
    low
}

/// Why the last evaluation on this thread ended with `call_depth_exceeded`, for
/// a person: the frame limit, or stack space and the depth reached. `subject`
/// names the run.
pub fn call_depth_refusal(subject: &str) -> String {
    let refused = REFUSED.with_borrow(|refused| refused.swap(NOT_REFUSED, Ordering::Relaxed));
    refusal(subject, refused)
}

fn refusal(subject: &str, refused: usize) -> String {
    match refused {
        NOT_REFUSED => format!(
            "{subject} exceeded the {}-frame call-depth limit\n{}",
            super::MAX_CALL_DEPTH,
            super::CALL_DEPTH_HELP
        ),
        depth => format!(
            "{subject} ran out of evaluation stack space at call depth {depth}, before the {}-frame limit\n  help: move deeply nested expressions out of the recursive function, or use a `while` loop",
            super::MAX_CALL_DEPTH
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_reservation_falls_back_to_the_smaller_stack() {
        assert_eq!(granted(|_| true), FULL_BYTES);
        assert_eq!(granted(|bytes| bytes <= FALLBACK_BYTES), FALLBACK_BYTES);
        assert!([FULL_BYTES, FALLBACK_BYTES].contains(&evaluation_stack_bytes()));
    }

    #[test]
    fn the_report_names_the_limit_that_ended_the_call() {
        let record = current();
        let evaluation = Arc::clone(&record);
        std::thread::spawn(move || {
            adopt(evaluation);
            REFUSED.with_borrow(|refused| refused.store(41, Ordering::Relaxed));
        })
        .join()
        .unwrap();
        let text = call_depth_refusal("single-file execution");
        assert!(text.starts_with(
            "single-file execution ran out of evaluation stack space at call depth 41, before the 256-frame limit\n"
        ));
        let text = call_depth_refusal("single-file execution");
        assert!(text.starts_with("single-file execution exceeded the 256-frame call-depth limit\n"));
    }
}
