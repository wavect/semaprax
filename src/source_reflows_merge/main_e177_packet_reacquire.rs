//! Fresh packet acquisition only; outer invocation guards retain controllers.
//!
//! One lookup needs the same packet several times. Every need repeats the whole
//! sequence of fresh reads with their length and digest checks. Only the parsed
//! and structurally checked result of those bytes is shared, and only until the
//! outermost lookup call ends. The next lookup starts with nothing.
use super::{canonical, compose, digest, held_4a6eb, load_current, INVOCATION_PACKET_READS};
use serde_json::Value;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::Arc;

struct Checked {
    calls: usize,
    /// Digest of the exact page bytes, and the header checked for them.
    page: Option<(String, Arc<Value>)>,
    packet: Option<Arc<Value>>,
}
thread_local! {
    static CHECKED: RefCell<Checked> =
        const { RefCell::new(Checked { calls: 0, page: None, packet: None }) };
}

/// Held by one lookup call. The outermost one drops everything, also on panic.
pub(in super::super) struct CallScope(PhantomData<*const ()>);
impl Default for CallScope {
    fn default() -> Self {
        CHECKED.with_borrow_mut(|checked| checked.calls += 1);
        Self(PhantomData)
    }
}
impl Drop for CallScope {
    fn drop(&mut self) {
        CHECKED.with_borrow_mut(|checked| {
            checked.calls -= 1;
            if checked.calls == 0 {
                checked.page = None;
                checked.packet = None;
            }
        });
    }
}

pub(in super::super) fn run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &Path, length: usize, sha: &str| held_4a6eb(path, length, sha);
    for &(path, length, sha) in INVOCATION_PACKET_READS {
        read(&root.join(path), length, sha).unwrap();
    }
    // Acquire the same physical successor child, policy and page as composition.
    load_current().unwrap();
}

/// The complete packet, after one whole sequence of fresh reads.
pub(super) fn packet() -> Arc<Value> {
    if let Some(packet) = CHECKED.with_borrow(|checked| checked.packet.clone()) {
        // The reads pin each path, length and digest, so they either refuse or
        // return the very bytes this packet was composed from.
        run();
        return packet;
    }
    let packet = Arc::new(compose(super::super::packet_before_overlay()));
    CHECKED.with_borrow_mut(|checked| {
        if checked.calls > 0 {
            checked.packet = Some(Arc::clone(&packet));
        }
    });
    packet
}
pub(in super::super) fn owned_packet() -> Value {
    Arc::unwrap_or_clone(packet())
}

/// Decode and check one page content once. A refusal is never kept.
pub(super) fn checked_page(
    page: &Value,
    check: impl FnOnce() -> Result<Value, &'static str>,
) -> Result<Arc<Value>, &'static str> {
    // A loaded page is canonical, so this is the digest of the bytes just read.
    let key = digest(&canonical(page));
    let known = CHECKED.with_borrow(|checked| match &checked.page {
        Some((digest, header)) if *digest == key => Some(Arc::clone(header)),
        _ => None,
    });
    if let Some(header) = known {
        return Ok(header);
    }
    let header = Arc::new(check()?);
    CHECKED.with_borrow_mut(|checked| {
        if checked.calls > 0 {
            checked.page = Some((key, Arc::clone(&header)));
        }
    });
    Ok(header)
}
#[cfg(test)]
pub(in super::super) fn holds_nothing() -> bool {
    CHECKED.with_borrow(|c| c.calls == 0 && c.page.is_none() && c.packet.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_page_check_serves_equal_bytes_of_one_call_and_never_keeps_a_refusal() {
        let checks = std::cell::Cell::new(0);
        let check = |page: &Value| {
            checked_page(page, || {
                checks.set(checks.get() + 1);
                if page["refuse"] == true {
                    return Err("refused page");
                }
                Ok(serde_json::json!({"header": page["name"]}))
            })
        };
        let [a, b] = ["a", "b"].map(|name| serde_json::json!({"name": name}));
        let bad = serde_json::json!({"name": "a", "refuse": true});
        assert!(holds_nothing());
        // Without a lookup call nothing is shared.
        check(&a).unwrap();
        check(&a).unwrap();
        assert_eq!(checks.replace(0), 2);
        let outer = CallScope::default();
        let nested = CallScope::default();
        assert_eq!(check(&a).unwrap()["header"], "a");
        assert_eq!(check(&a.clone()).unwrap()["header"], "a");
        assert_eq!(checks.get(), 1, "equal bytes are checked once");
        drop(nested);
        assert_eq!(check(&a).unwrap()["header"], "a");
        assert_eq!(checks.get(), 1, "the outermost call owns the data");
        for _ in 0..2 {
            assert_eq!(check(&bad), Err("refused page"));
        }
        assert_eq!(checks.get(), 3, "a refusal is checked again");
        assert_eq!(check(&b).unwrap()["header"], "b");
        assert_eq!(checks.get(), 4, "other bytes are checked themselves");
        drop(outer);
        assert!(holds_nothing());
        let _next = CallScope::default();
        check(&b).unwrap();
        assert_eq!(checks.get(), 5, "the next call starts with nothing");
    }
}
