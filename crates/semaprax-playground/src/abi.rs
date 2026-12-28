//! The four exports that the page calls. The host writes the request into the
//! memory that `playground_input` names and reads the answer from the memory
//! that `playground_output` names, so no pointer is read on this side.

use std::cell::RefCell;

/// A request beyond this is refused before memory is reserved for it.
const MAX_REQUEST_BYTES: usize = 32 << 20;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Reserves `length` bytes for a request, or returns null when it is too long.
#[allow(unsafe_code, reason = "an exported name is what the page calls")]
#[no_mangle]
pub extern "C" fn playground_input(length: usize) -> *mut u8 {
    if length > MAX_REQUEST_BYTES {
        return std::ptr::null_mut();
    }
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

/// Answers the reserved request and returns the length of the answer.
#[allow(unsafe_code, reason = "an exported name is what the page calls")]
#[no_mangle]
pub extern "C" fn playground_answer() -> usize {
    // A panic ends the instance. Its message stays in the output, where the
    // page finds it after the trap.
    std::panic::set_hook(Box::new(|panic| {
        let text = panic.to_string().into_bytes();
        let _ = OUTPUT.try_with(|output| {
            if let Ok(mut output) = output.try_borrow_mut() {
                *output = text;
            }
        });
    }));
    OUTPUT.with_borrow_mut(Vec::clear);
    let request = INPUT.with_borrow_mut(std::mem::take);
    let answer = crate::answer(&request).into_bytes();
    OUTPUT.with_borrow_mut(|output| *output = answer);
    playground_output_length()
}

#[allow(unsafe_code, reason = "an exported name is what the page calls")]
#[no_mangle]
pub extern "C" fn playground_output() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

#[allow(unsafe_code, reason = "an exported name is what the page calls")]
#[no_mangle]
pub extern "C" fn playground_output_length() -> usize {
    OUTPUT.with_borrow(Vec::len)
}
