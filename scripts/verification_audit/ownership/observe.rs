//! Independent, single-invocation observer for the sized ownership fixture.
//! No allocator hook reads payload memory or offsets into an Arc.
#![deny(unsafe_op_in_unsafe_fn)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

struct Watch;
#[global_allocator]
static WATCH: Watch = Watch;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static SIZES: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static ROWS: [AtomicUsize; 18] = [const { AtomicUsize::new(0) }; 18];
static ADDRS: [AtomicUsize; 18] = [const { AtomicUsize::new(0) }; 18];

fn event(layout: Layout, pointer: *mut u8, released: bool) {
    if pointer.is_null() || layout.align() != std::mem::align_of::<usize>() {
        return;
    }
    let mode = ACTIVE.load(SeqCst);
    if mode == 0 {
        return;
    }
    if mode <= 3 {
        if !released {
            if let Some(size) = SIZES.get(mode - 1) {
                size.store(layout.size(), SeqCst);
                COUNT.fetch_add(1, SeqCst);
            }
        }
        return;
    }
    for (i, size) in SIZES.iter().enumerate() {
        if size.load(SeqCst) != layout.size() {
            continue;
        }
        let offset = COUNT.fetch_add(1, SeqCst);
        if let (Some(row), Some(address)) = (ROWS.get(offset), ADDRS.get(offset)) {
            row.store(i + 1 + if released { 10 } else { 0 }, SeqCst);
            address.store(pointer as usize, SeqCst);
        }
    }
}

// SAFETY: Each request is forwarded exactly once to System with the original
// layout and address. The observer only records numeric identities in static
// atomics. It cannot allocate, unwind, dereference pointers or modify a request.
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller provided a non-zero layout to this allocator.
        let ptr = unsafe { System.alloc(layout) };
        event(layout, ptr, false);
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        event(layout, ptr, true);
        // SAFETY: all allocations came from System. Neither argument changed.
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn main() {
    let bytes = [1u8; 5000];
    for (index, n) in [4017, 4329, 4665].into_iter().enumerate() {
        ACTIVE.store(index + 1, SeqCst);
        let sample = Arc::<[u8]>::from(&bytes[..n]);
        ACTIVE.store(0, SeqCst);
        assert_eq!(COUNT.swap(0, SeqCst), 1);
        assert_eq!(sample.len(), n);
        let size = SIZES[index].load(SeqCst);
        assert!(size >= n && size < n + 64);
    }
    use semaprax::interpreter::{self, source_entry as se};
    let path = Path::new("fixture.spx");
    let text = std::fs::read_to_string(path).unwrap();
    let program = semaprax::verify::VerifiedSource::check(semaprax::parse(&text, path).unwrap())
        .unwrap()
        .into_program();
    interpreter::observation::bind_source(&text);
    let limits = interpreter::InterpreterOptions::new(
        interpreter::InterpreterOptions::default().max_bytes,
        interpreter::MAX_STEPS_LIMIT,
    )
    .unwrap();
    ACTIVE.store(4, SeqCst);
    let result = se::interpret_checked(
        path,
        se::CheckedSource {
            program: &program,
            text: &text,
        },
        "app.main",
        &limits,
        se::EnvelopeUse::OutcomeOnly,
    );
    ACTIVE.store(0, SeqCst);
    let result = result.expect("checked fixture");
    let count = COUNT.load(SeqCst);
    let events: Vec<_> = ROWS.iter().map(|r| r.load(SeqCst)).collect();
    eprintln!("events: {events:?}, total: {count}");
    assert_eq!(count, if result.returned { 18 } else { 6 });
    let mut drops = Vec::new();
    for start in (0..count).step_by(6) {
        assert_eq!(events[start..start + 3], [1, 2, 3]);
        let mut live = [true; 3];
        for i in start + 3..start + 6 {
            let tag = events[i];
            assert!((11..=13).contains(&tag));
            let slot = tag - 11;
            assert!(std::mem::replace(&mut live[slot], false));
            assert_eq!(ADDRS[i].load(SeqCst), ADDRS[start + slot].load(SeqCst));
            drops.push([7, 5, 1][slot]);
        }
    }
    println!(
        "{{\"report\":{},\"releases\":{:?}}}",
        result.envelope, drops
    );
}
