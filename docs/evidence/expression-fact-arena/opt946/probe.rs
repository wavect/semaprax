//! Darwin arm64 allocator observation for an unmodified Semaprax library.
//! Run with measure.py, which supplies the exact linked function ranges.
use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::c_void;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

extern "C" {
    fn backtrace(frames: *mut *mut c_void, count: i32) -> i32;
}

#[no_mangle]
#[inline(never)]
extern "C" fn arena_probe_anchor() -> usize {
    std::hint::black_box(713)
}

struct Settings {
    reserve: Range<usize>,
    invocation: Range<usize>,
    lexical: Range<usize>,
    refuse: usize,
    // Empty selects every allocation size. Refusal runs may select only
    // sizes observed on the preceding unrestricted success.
    sizes: Vec<usize>,
}
static SETTINGS: OnceLock<Settings> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);
struct Event {
    size: AtomicUsize,
    ptr: AtomicUsize,
    lexical: AtomicBool,
}
static EVENTS: [Event; 512] = [const {
    Event {
        size: AtomicUsize::new(0),
        ptr: AtomicUsize::new(0),
        lexical: AtomicBool::new(false),
    }
}; 512];

fn record(size: usize) -> Option<usize> {
    if !ACTIVE.load(Relaxed) {
        return None;
    }
    let settings = SETTINGS.get().unwrap();
    if !settings.sizes.is_empty() && !settings.sizes.contains(&size) {
        return None;
    }
    let mut frames = [std::ptr::null_mut::<c_void>(); 128];
    let count = unsafe { backtrace(frames.as_mut_ptr(), frames.len() as i32) };
    let reached = |range: &Range<usize>| {
        frames[..count as usize]
            .iter()
            .any(|&pc| range.contains(&(pc as usize)))
    };
    if !reached(&settings.reserve) {
        return None;
    }
    let lexical = reached(&settings.lexical);
    let index = COUNT.fetch_add(1, Relaxed);
    // Refuse to emit an ambiguous or truncated receipt. No formatting,
    // allocation or unwinding is permitted inside the global allocator.
    if lexical == reached(&settings.invocation) || index >= EVENTS.len() {
        std::process::abort()
    }
    EVENTS[index].size.store(size, Relaxed);
    EVENTS[index].lexical.store(lexical, Relaxed);
    Some(index)
}

fn tracked(ptr: *mut u8) -> Option<&'static Event> {
    if !ACTIVE.load(Relaxed) {
        return None;
    }
    EVENTS[..COUNT.load(Relaxed)]
        .iter()
        .find(|e| e.ptr.load(Relaxed) == ptr as usize)
}

struct Observer;
impl Observer {
    unsafe fn allocate(&self, layout: Layout, zero: bool) -> *mut u8 {
        let slot = record(layout.size());
        if slot.is_some_and(|i| SETTINGS.get().unwrap().refuse == i + 1) {
            return std::ptr::null_mut();
        }
        let ptr = if zero {
            System.alloc_zeroed(layout)
        } else {
            System.alloc(layout)
        };
        if let Some(i) = slot {
            if !ptr.is_null() {
                EVENTS[i].ptr.store(ptr as usize, Relaxed);
                PEAK.fetch_max(
                    LIVE.fetch_add(layout.size(), Relaxed) + layout.size(),
                    Relaxed,
                );
            }
        }
        ptr
    }
}
unsafe impl GlobalAlloc for Observer {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.allocate(layout, false)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        self.allocate(layout, true)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if let Some(event) = tracked(ptr) {
            event.ptr.store(0, Relaxed);
            LIVE.fetch_sub(layout.size(), Relaxed);
            FREES.fetch_add(1, Relaxed);
        }
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // The measured producer replaces and then frees the old allocation.
        // A future in-place growth strategy needs a different observation.
        if tracked(ptr).is_some() {
            std::process::abort()
        }
        System.realloc(ptr, layout, size)
    }
}
#[global_allocator]
static ALLOC: Observer = Observer;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let addresses: Vec<_> = args[0]
        .split(',')
        .map(|s| usize::from_str_radix(s, 16).unwrap())
        .collect();
    let slide = arena_probe_anchor as *const () as usize - addresses[0];
    let range = |i: usize| slide + addresses[i]..slide + addresses[i + 1];
    let refuse = args[2].parse().unwrap();
    SETTINGS
        .set(Settings {
            reserve: range(1),
            invocation: range(3),
            lexical: range(5),
            refuse,
            sizes: args[3]
                .split(',')
                .filter(|s| !s.is_empty())
                .map(|s| s.parse().unwrap())
                .collect(),
        })
        .ok()
        .unwrap();
    let mut warm = [std::ptr::null_mut(); 128];
    unsafe { backtrace(warm.as_mut_ptr(), warm.len() as i32) };
    ACTIVE.store(true, Relaxed);
    let outcome =
        semaprax::project::with_authenticated_project(std::path::Path::new(&args[1]), |_| Ok(()));
    ACTIVE.store(false, Relaxed);
    let count = COUNT.load(Relaxed);
    for e in &EVENTS[..count] {
        println!(
            "{} {}",
            if e.lexical.load(Relaxed) {
                "lexical"
            } else {
                "invocation"
            },
            e.size.load(Relaxed)
        );
    }
    assert_eq!(LIVE.load(Relaxed), 0);
    assert_eq!(FREES.load(Relaxed), count - usize::from(refuse != 0));
    println!("peak {}", PEAK.load(Relaxed));
    if refuse == 0 {
        outcome.unwrap()
    } else {
        assert_eq!(count, refuse);
        let errors = outcome.unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-H006");
        println!("error {}", errors[0].message);
    }
}
