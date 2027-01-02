//! Host-owned, in-memory shared state with conditional replacement.
//!
//! # Atomicity
//!
//! Every clone of a [`SharedStore`], and every [`Session`] it grants, shares one
//! mutex. [`Session::replace`] compares the current value and publishes the
//! replacement inside one critical section, so workers see a single order of updates.
//! Comparison is by value. A no-op replacement can match again, and
//! a key that changed and then changed back matches its earlier bytes.
//!
//! # Durability and scope
//!
//! State lives only in this process and is lost when the last handle is
//! dropped. Nothing here touches a filesystem, network or other process, and
//! nothing survives a crash. Workers in other processes, independently created
//! stores, and any external copy of the data are outside the guarantee.
//!
//! # Host trust
//!
//! A `SharedStore` is host authority: its holder can grant any key and inject
//! faults. Hosts must hand workers only a [`Session`], which names one exact
//! key, fixed read and write permissions, and a finite operation budget.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

const MAX_KEYS: usize = 4096;
const MAX_VALUE_BYTES: usize = 1024;
const MAX_KEY_BYTES: usize = 128;

/// Why a request was refused. No variant carries keys, values or sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The session lacks the permission or the key is outside its scope.
    /// The two cases are deliberately indistinguishable.
    Denied,
    /// The operation budget is spent, or a value exceeds the store's limit.
    Limit,
    /// A store bound or granted key is outside its documented range.
    Invalid,
    /// The store lock was poisoned by a panic in another holder.
    Unavailable,
    /// A source bridge's channel failed. The store never returns this.
    Channel,
    /// A source bridge's counter was malformed or overflowed. The store never
    /// returns this.
    Counter,
}

/// The outcome of an admitted conditional replacement.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Publication {
    /// The expectation matched and the replacement is visible.
    Applied,
    /// The expectation did not match; the store is unchanged.
    Conflict,
    /// The expectation matched, but the update failed before publication; the
    /// store is unchanged. A new key in a full store also reports this.
    NotPublished,
    /// The replacement may be visible. Callers must not retry automatically:
    /// read the key and decide from application meaning.
    Uncertain,
}

/// A deterministic failure for tests, armed by [`SharedStore::inject_next`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublicationFault {
    /// Leave the store unchanged and report [`Publication::NotPublished`].
    BeforePublish,
    /// Commit the replacement and report [`Publication::Uncertain`].
    AfterPublish,
}

struct State {
    values: BTreeMap<Arc<[u8]>, Vec<u8>>,
    fault: Option<PublicationFault>,
}

/// Host authority over one bounded in-memory store. Clones share its state.
#[derive(Clone)]
pub struct SharedStore {
    state: Arc<Mutex<State>>,
    max_keys: usize,
    max_bytes: usize,
}

impl SharedStore {
    /// Creates an empty store holding at most `max_keys` keys (`1..=4096`) with
    /// at most `max_bytes` bytes per value (`1..=1024`).
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Invalid`] if either bound is out of range.
    pub fn new(max_keys: usize, max_bytes: usize) -> Result<Self, Refusal> {
        if !(1..=MAX_KEYS).contains(&max_keys) || !(1..=MAX_VALUE_BYTES).contains(&max_bytes) {
            return Err(Refusal::Invalid);
        }
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                values: BTreeMap::new(),
                fault: None,
            })),
            max_keys,
            max_bytes,
        })
    }

    /// Grants a session for exactly `key` (any `1..=128` bytes) with the given
    /// permissions and at most `operations` admitted operations.
    ///
    /// Granting neither creates the key nor reveals whether it exists. A grant
    /// with no permissions or no operations is valid and refuses every request.
    /// Replacement needs both permissions, because its outcome reveals whether
    /// the expected value matched.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Invalid`] if the key length is out of range.
    pub fn grant(
        &self,
        key: &[u8],
        read: bool,
        write: bool,
        operations: u32,
    ) -> Result<Session, Refusal> {
        if !(1..=MAX_KEY_BYTES).contains(&key.len()) {
            return Err(Refusal::Invalid);
        }
        Ok(Session {
            store: self.clone(),
            key: Arc::from(key),
            read,
            write,
            operations,
        })
    }

    /// Arms a one-shot `fault` for tests, replacing any fault still pending.
    ///
    /// The next replacement on any key whose expectation matches and which has
    /// capacity consumes it. Reads, refusals, conflicts and full-store outcomes
    /// leave it armed.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Unavailable`] if the store lock is poisoned.
    pub fn inject_next(&self, fault: PublicationFault) -> Result<(), Refusal> {
        self.lock()?.fault = Some(fault);
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, State>, Refusal> {
        self.state.lock().map_err(|_| Refusal::Unavailable)
    }
}

impl fmt::Debug for SharedStore {
    /// Omits keys, values and occupancy.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedStore")
            .finish_non_exhaustive()
    }
}

/// One worker's authority over one key. It is not cloneable, so its operation
/// budget cannot be duplicated.
pub struct Session {
    store: SharedStore,
    key: Arc<[u8]>,
    read: bool,
    write: bool,
    operations: u32,
}

impl Session {
    /// Reads a copy of the current value. `None` means the key is absent;
    /// `Some` of an empty vector means it holds an empty value.
    ///
    /// Once scope, permission and budget are accepted, the read costs one
    /// operation even if the store is unavailable.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Denied`] for another key or a missing read
    /// permission, [`Refusal::Limit`] when the budget is spent, and
    /// [`Refusal::Unavailable`] if the store lock is poisoned.
    pub fn read(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>, Refusal> {
        self.admit(key, self.read)?;
        Ok(self.store.lock()?.values.get(&self.key).cloned())
    }

    /// Atomically publishes `replacement` if the key is absent (`expected` is
    /// `None`) or its bytes equal `expected`. It never retries.
    ///
    /// Once scope, both permissions and budget are accepted, the call costs one
    /// operation whatever follows, including an oversized value, a conflict or
    /// a failed publication. Limits are checked before any value is copied.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Denied`] for another key or a missing read or write
    /// permission, [`Refusal::Limit`] when the budget is spent or either value
    /// exceeds the store's limit, and [`Refusal::Unavailable`] if the store
    /// lock is poisoned. The store is unchanged by a refused call.
    pub fn replace(
        &mut self,
        key: &[u8],
        expected: Option<&[u8]>,
        replacement: &[u8],
    ) -> Result<Publication, Refusal> {
        self.admit(key, self.read && self.write)?;
        let max_bytes = self.store.max_bytes;
        if replacement.len() > max_bytes || expected.is_some_and(|value| value.len() > max_bytes) {
            return Err(Refusal::Limit);
        }

        let mut state = self.store.lock()?;
        let current = state.values.get(&self.key).map(Vec::as_slice);
        if current != expected {
            return Ok(Publication::Conflict);
        }
        if current.is_none() && state.values.len() >= self.store.max_keys {
            return Ok(Publication::NotPublished);
        }

        let fault = state.fault.take();
        if fault == Some(PublicationFault::BeforePublish) {
            return Ok(Publication::NotPublished);
        }
        state
            .values
            .insert(Arc::clone(&self.key), replacement.to_vec());
        Ok(match fault {
            Some(PublicationFault::AfterPublish) => Publication::Uncertain,
            _ => Publication::Applied,
        })
    }

    /// Checks scope and permission, then charges one operation.
    fn admit(&mut self, key: &[u8], permitted: bool) -> Result<(), Refusal> {
        if !permitted || key != &*self.key {
            return Err(Refusal::Denied);
        }
        self.operations = self.operations.checked_sub(1).ok_or(Refusal::Limit)?;
        Ok(())
    }
}

impl fmt::Debug for Session {
    /// Omits the key, permissions and remaining budget.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Session").finish_non_exhaustive()
    }
}
