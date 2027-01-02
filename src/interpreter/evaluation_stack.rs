//! The host stack of an evaluation thread, and the call that would outgrow it.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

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

/// A low host stack records its physical depth. The language limit can
/// instead count several units per frame. Neither changes the v1 outcome.
pub(crate) struct Denied {
    stack_depth: Option<usize>,
    site: String,
    lookup_id: Option<String>,
    span: crate::ast::Span,
}

pub(crate) type Refusal = Arc<Mutex<Option<Denied>>>;

thread_local! {
    /// The highest stack address a call of this thread has seen.
    static BASE: Cell<usize> = const { Cell::new(0) };
    static REFUSED: RefCell<Option<Refusal>> = const { RefCell::new(None) };
}

// A successful direct invocation needs no shared allocation.
fn shared() -> Refusal {
    REFUSED.with_borrow_mut(|slot| Arc::clone(slot.get_or_insert_with(Refusal::default)))
}

fn take() -> Option<Denied> {
    REFUSED.with_borrow(|slot| {
        slot.as_ref()?
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    })
}

/// A direct evaluation can follow a machine-readable run on the same thread.
pub(super) fn clear() {
    drop(take());
}

/// The record of the calling thread, cleared, to hand to an evaluation thread.
pub(crate) fn current() -> Refusal {
    clear();
    shared()
}

pub(crate) fn adopt(refused: Refusal) {
    REFUSED.set(Some(refused));
}

/// Bound work before escaping. Never let a label add a line or terminal control.
fn field(text: &str) -> String {
    let mut chars = text.chars();
    let mut out: String = chars
        .by_ref()
        .take(512)
        .flat_map(char::escape_default)
        .collect();
    if chars.next().is_some() {
        out.push_str("...");
    }
    out
}

/// The one wording of a refused declaration, for every engine.
pub(crate) fn declaration_site(name: &str, id: &str) -> String {
    format!(
        "  refused call to fn {} @id(\"{}\")",
        field(name),
        field(id)
    )
}

/// Called on the single refused entry, never while unwinding its callers.
#[cold]
pub(super) fn record(stack_depth: Option<usize>, name: &str, id: &str, span: crate::ast::Span) {
    let site = declaration_site(name, id);
    // A lookup must never use a display escape or a truncated identity.
    let lookup_id = (id.len() <= 512).then(|| id.to_owned());
    *shared().lock().unwrap_or_else(PoisonError::into_inner) = Some(Denied {
        stack_depth,
        site,
        lookup_id,
        span,
    });
}

/// Consume this test's denial before another evaluation resets the slot.
/// Only the held Project can supply a file for these declaration coordinates.
pub(crate) fn take_depth_site<'a>(
    locate: impl FnOnce(&str, crate::ast::Span) -> Option<&'a str>,
) -> Option<String> {
    let Denied {
        mut site,
        lookup_id,
        span,
        ..
    } = take()?;
    if span.line != 0 && span.column != 0 {
        if let Some(path) = lookup_id.as_deref().and_then(|id| locate(id, span)) {
            site.push_str(&format!(
                " at {}:{}:{}",
                field(path),
                span.line,
                span.column
            ));
        }
    }
    Some(site)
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
    let host_limit = cfg!(target_family = "wasm") && depth >= 48;
    host_limit
        || BASE.with(|base| {
            base.set(base.get().max(here));
            base.get() - here > bytes - bytes / 16
        })
}

/// Why the last evaluation on this thread ended with `call_depth_exceeded`, for
/// a person: the frame limit, or stack space and the depth reached. `subject`
/// names the run.
pub fn call_depth_refusal(subject: &str) -> String {
    let subject = field(subject);
    let refused = take();
    let mut text = match refused.as_ref().and_then(|call| call.stack_depth) {
        None => format!(
            "{subject} exceeded the {}-frame call-depth limit\n{}",
            super::MAX_CALL_DEPTH,
            super::CALL_DEPTH_HELP
        ),
        Some(depth) => format!(
            "{subject} ran out of evaluation stack space at call depth {depth}, before the {}-frame limit\n  help: move deeply nested expressions out of the recursive function, or use a `while` loop",
            super::MAX_CALL_DEPTH
        ),
    };
    if let Some(call) = refused {
        text.push('\n');
        text.push_str(&call.site);
        let span = call.span;
        if span.line != 0 && span.column != 0 {
            text.push_str(&format!(" at {}:{}", span.line, span.column));
        }
    }
    text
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
    fn new_entries_clear_unconsumed_sites_and_bound_hostile_fields() {
        let span = crate::ast::Span {
            line: 42,
            column: 7,
            ..Default::default()
        };
        record(Some(8), "old", "old.id", span);
        clear();
        let text = call_depth_refusal("next");
        assert!(!text.contains("old.id"));
        assert!(text.contains("exceeded the 256-frame call-depth limit"));

        record(None, "f\n", &"\u{1b}".repeat(8192), span);
        let text = call_depth_refusal("run\r");
        assert!(text.is_ascii() && !text.contains(['\r', '\u{1b}']));
        assert!(text.contains(r#"refused call to fn f\n @id("\u{1b}"#));
        assert!(text.ends_with(r#"...") at 42:7"#));
        assert!(text.len() < 4096);
    }

    #[test]
    fn the_report_names_the_limit_that_ended_the_call() {
        let shared = current();
        let evaluation = Arc::clone(&shared);
        std::thread::spawn(move || {
            adopt(evaluation);
            record(Some(41), "deep", "app.deep", crate::ast::Span::default());
        })
        .join()
        .unwrap();
        let text = call_depth_refusal("single-file execution");
        assert!(text.starts_with(
            "single-file execution ran out of evaluation stack space at call depth 41, before the 256-frame limit\n"
        ));
        assert!(text.ends_with(r#"refused call to fn deep @id("app.deep")"#));
        let text = call_depth_refusal("single-file execution");
        assert!(!text.contains("app.deep"));
        assert!(text.starts_with("single-file execution exceeded the 256-frame call-depth limit\n"));
    }
}
