//! Standalone measurement process. Compile against an existing SEMAPRAX library.
//! Include the interpreter worker in the peak. No other workload runs in this process.
use semaprax::{
    hosted_interpreter, interpreter::ResolvedEvaluationOutcome, project::ProjectProgram,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Count;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: All pointer and layout arguments pass through unchanged to System.
// Only the requested byte count is observed. Atomics never allocate, and
// GlobalAlloc's default realloc charges the overlapping old and new buffers.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let after = LIVE.fetch_add(layout.size(), SeqCst) + layout.size();
            PEAK.fetch_max(after, SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(p, layout) }
    }
}

#[global_allocator]
static COUNTER: Count = Count;

fn main() {
    let app = ProjectProgram::load(Path::new("app/semaprax.toml")).unwrap();
    let run = || {
        hosted_interpreter::execute_source_command(app.whole(), "app.main", &[], None, 10_000_000)
            .unwrap()
            .evaluation
    };
    let warm = run();
    assert_eq!(warm.outcome, ResolvedEvaluationOutcome::ReturnedI64(0));
    let baseline = LIVE.load(SeqCst);
    PEAK.store(baseline, SeqCst);
    let measured = run();
    let peak = PEAK.load(SeqCst) - baseline;
    assert_eq!(warm.outcome, measured.outcome);
    assert_eq!(warm.steps_used, measured.steps_used);
    assert!(peak > 0);
    std::fs::write(
        "native.c",
        semaprax::codegen::emit_c(app.program()).unwrap(),
    )
    .unwrap();
    println!("{} {peak}", measured.steps_used);
}
