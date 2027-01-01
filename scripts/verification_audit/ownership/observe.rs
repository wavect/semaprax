//! Independent, single-invocation observer for the sized ownership fixture.
//! `--local` adds a fourth size class for one owned block local per envelope.
//! No allocator hook reads payload memory or offsets into an Arc.
#![deny(unsafe_op_in_unsafe_fn)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::Arc;

/// Size classes in allocation order: left, right, trailing, then the local.
const LENGTHS: [usize; 4] = [4017, 4329, 4665, 4791];
const LABELS: [u8; 4] = [7, 5, 1, 9];
/// Three envelopes, each allocating and releasing every class once.
const CAPACITY: usize = 3 * 2 * LENGTHS.len();
/// `ACTIVE` values 1..=4 calibrate one class. This value records events.
const RECORD: usize = LENGTHS.len() + 1;
/// Release labels required per envelope with the local: early return,
/// normal return, whole record discarded.
const LOCAL_RELEASES: [u8; 12] = [7, 9, 1, 5, 7, 5, 9, 1, 9, 1, 5, 7];

struct Watch;
#[global_allocator]
static WATCH: Watch = Watch;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static SIZES: [AtomicUsize; LENGTHS.len()] = [const { AtomicUsize::new(0) }; LENGTHS.len()];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static ROWS: [AtomicUsize; CAPACITY] = [const { AtomicUsize::new(0) }; CAPACITY];
static ADDRS: [AtomicUsize; CAPACITY] = [const { AtomicUsize::new(0) }; CAPACITY];

fn event(layout: Layout, pointer: *mut u8, released: bool) {
    if pointer.is_null() || layout.align() != std::mem::align_of::<usize>() {
        return;
    }
    let mode = ACTIVE.load(SeqCst);
    if mode == 0 {
        return;
    }
    if mode < RECORD {
        if !released {
            if let Some(size) = SIZES.get(mode - 1) {
                size.store(layout.size(), SeqCst);
                COUNT.fetch_add(1, SeqCst);
            }
        }
        return;
    }
    for (i, size) in SIZES.iter().enumerate() {
        // An uncalibrated class holds zero and never matches a real request.
        let size = size.load(SeqCst);
        if size == 0 || size != layout.size() {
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
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let local = match arguments.as_slice() {
        [] => false,
        [flag] if flag == "--local" => true,
        other => panic!("unsupported arguments: {other:?}"),
    };
    // Sized mode calibrates three classes and leaves the fourth at zero.
    let classes = if local { 4 } else { 3 };
    let bytes = [1u8; 5000];
    for (index, n) in LENGTHS.into_iter().take(classes).enumerate() {
        ACTIVE.store(index + 1, SeqCst);
        let sample = Arc::<[u8]>::from(&bytes[..n]);
        ACTIVE.store(0, SeqCst);
        assert_eq!(COUNT.swap(0, SeqCst), 1);
        assert_eq!(sample.len(), n);
        let size = SIZES[index].load(SeqCst);
        assert!(size >= n && size < n + 64);
        for earlier in &SIZES[..index] {
            assert_ne!(earlier.load(SeqCst), size, "size classes must be distinct");
        }
    }
    for unused in &SIZES[classes..] {
        assert_eq!(unused.load(SeqCst), 0);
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
    ACTIVE.store(RECORD, SeqCst);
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
    // One group per envelope: every class allocated in order, then released.
    let group = 2 * classes;
    assert_eq!(count, if result.returned { 3 * group } else { group });
    let created: Vec<usize> = (1..=classes).collect();
    let mut drops = Vec::new();
    for start in (0..count).step_by(group) {
        assert_eq!(events[start..start + classes], created[..]);
        let mut live = [true; LENGTHS.len()];
        for i in start + classes..start + group {
            let tag = events[i];
            assert!((11..=10 + classes).contains(&tag));
            let slot = tag - 11;
            assert!(std::mem::replace(&mut live[slot], false));
            assert_eq!(ADDRS[i].load(SeqCst), ADDRS[start + slot].load(SeqCst));
            drops.push(LABELS[slot]);
        }
        assert!(live[..classes].iter().all(|remaining| !remaining));
    }
    println!(
        "{{\"report\":{},\"releases\":{:?}}}",
        result.envelope, drops
    );
    if local {
        // The selected exit applies its cleanup vector as planned: the local
        // leaves before the remaining parameter leaves. Never sort `drops`.
        assert_eq!(drops, LOCAL_RELEASES[..drops.len()], "local release order");
    }
}
