//! The host stack of an evaluation thread, and the call that would outgrow it.

use std::cell::Cell;

/// Fixed evaluation-thread stack size. Only the pages a program reaches use
/// memory. 256 calls in ordinary expressions need a small part of it.
pub const EVALUATION_STACK_BYTES: usize = if cfg!(target_pointer_width = "64") {
    512 * 1024 * 1024
} else {
    64 * 1024 * 1024
};

/// What one call may still use: 128 nested levels of an unoptimized build.
const CALL_RESERVE_BYTES: usize = EVALUATION_STACK_BYTES / 16;

thread_local! {
    /// The highest stack address a call of this thread has seen.
    static BASE: Cell<usize> = const { Cell::new(0) };
}

/// Whether the next call could overflow the stack. The caller ends the program
/// as at the frame limit; the host would otherwise end the process.
#[inline(never)]
pub(super) fn is_low() -> bool {
    let marker = 0_u8;
    let here = std::ptr::from_ref(&marker) as usize;
    BASE.with(|base| {
        base.set(base.get().max(here));
        base.get() - here > EVALUATION_STACK_BYTES - CALL_RESERVE_BYTES
    })
}
