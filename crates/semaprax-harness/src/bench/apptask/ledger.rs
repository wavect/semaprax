//! Spend ledger and its recovery protocol.
//!
//! A file-backed ledger owns one output directory through an OS file lock.
//! `ledger.json` is replaced atomically (write, sync, rename, directory sync)
//! before every paid dispatch and after every settlement. It also binds the
//! exact bytes of `trials.jsonl`, and holds the line being appended until that
//! append is durable. A process that stops anywhere leaves a reservation, a
//! pending run or a pending append behind, and the next owner is refused until
//! [`reconcile`] resolves it. Nothing here infers a balance or repeats a call.
//!
//! Money is kept in integer billionths of a dollar, so a restart is exact.

use super::model::{Generation, ModelClient, ModelError};
use super::production::pin;
use crate::json::canonical;
use crate::updates::sha1::hex;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub const LEDGER_SCHEMA: &str = "semaprax.harness-spend-ledger.v1";
pub const LEDGER_FILE: &str = "ledger.json";
pub const LOCK_FILE: &str = "ledger.lock";
pub const TRIALS_FILE: &str = "trials.jsonl";
/// Any of these without a ledger means an earlier campaign lost its balance.
const PRIOR_EVIDENCE: [&str; 3] = [TRIALS_FILE, "campaign.json", "environment.json"];
/// Conclusions of an earlier run, withdrawn when a campaign starts again.
const DERIVED: [&str; 4] = [
    "summary.json",
    "recommendations.json",
    "outcomes.json",
    "qualification.json",
];

/// `None` for a negative, non-finite or absurd amount (over USD 9 million).
fn nanos(usd: f64) -> Option<u64> {
    let n = (usd * 1e9).round();
    (usd >= 0.0 && n <= 9e15).then(|| (n as u64).max(u64::from(usd > 0.0)))
}

fn usd(n: u64) -> f64 {
    n as f64 / 1e9
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[derive(Clone, Default)]
struct Charge {
    calls: u64,
    nanos: u64,
}

impl Charge {
    fn add(&mut self, calls: u64, nanos: u64) {
        self.calls += calls;
        self.nanos = self.nanos.saturating_add(nanos);
    }
    fn map_json(m: &BTreeMap<String, Charge>) -> Value {
        m.iter()
            .map(|(k, c)| (k.clone(), json!({"calls": c.calls, "nanos": c.nanos})))
            .collect::<Map<_, _>>()
            .into()
    }
    fn map_of(v: &Value) -> Option<BTreeMap<String, Charge>> {
        v.as_object()?
            .iter()
            .map(|(k, c)| {
                let (calls, nanos) = (c["calls"].as_u64()?, c["nanos"].as_u64()?);
                Some((k.clone(), Charge { calls, nanos }))
            })
            .collect()
    }
}

#[derive(Clone)]
struct Held {
    nanos: u64,
    trial: String,
}

#[derive(Clone, Default)]
struct State {
    campaign: String,
    cap: u64,
    max_calls: u64,
    ceiling: u64,
    spent: u64,
    calls: u64,
    refused: u64,
    max_call: u64,
    next_id: u64,
    /// Calls that may have been sent and have no settled charge.
    held: BTreeMap<String, Held>,
    /// Started trials without a record, and what they have been charged.
    runs: BTreeMap<String, Charge>,
    /// Trial id and exact line of an append that is not known to be durable.
    append: Option<(String, String)>,
    bytes: u64,
    records: u64,
    sha: String,
    /// Charged calls whose trial record was lost with the process.
    lost: BTreeMap<String, Charge>,
    reconciled: Vec<Value>,
}

impl State {
    fn new(campaign: &str, cap: u64, max_calls: u64, ceiling: u64) -> Self {
        Self {
            campaign: campaign.into(),
            cap,
            max_calls,
            ceiling,
            sha: sha(b""),
            ..Self::default()
        }
    }

    fn to_text(&self) -> String {
        let held: Map<String, Value> = self
            .held
            .iter()
            .map(|(k, h)| (k.clone(), json!({"nanos": h.nanos, "trial": h.trial})))
            .collect();
        let append = self
            .append
            .as_ref()
            .map(|(trial, line)| json!({"trial": trial, "line": line}));
        let mut v = json!({"schema": LEDGER_SCHEMA, "campaign": self.campaign,
            "cap_nanos": self.cap, "max_calls": self.max_calls, "ceiling_nanos": self.ceiling,
            "spent_nanos": self.spent, "calls": self.calls, "refused_calls": self.refused,
            "max_call_nanos": self.max_call, "next_id": self.next_id,
            "reservations": held, "runs": Charge::map_json(&self.runs), "append": append,
            "history": {"bytes": self.bytes, "records": self.records, "sha256": self.sha},
            "unreported_runs": Charge::map_json(&self.lost), "reconciled": self.reconciled});
        v["checksum"] = json!(pin(&canonical(&v)));
        format!("{}\n", canonical(&v))
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let bad = |why: &str| format!("{LEDGER_FILE}: {why}; the balance is unknown");
        let mut v: Value = serde_json::from_slice(bytes).map_err(|_| bad("malformed"))?;
        if v["schema"] != LEDGER_SCHEMA {
            return Err(bad("unsupported schema"));
        }
        let sum = v.as_object_mut().and_then(|o| o.remove("checksum"));
        if sum != Some(json!(pin(&canonical(&v)))) {
            return Err(bad("checksum mismatch"));
        }
        Self::fields(&v).ok_or_else(|| bad("missing or invalid field"))
    }

    fn fields(v: &Value) -> Option<Self> {
        let n = |k: &str| v[k].as_u64();
        let held = v["reservations"]
            .as_object()?
            .iter()
            .map(|(k, h)| {
                let held = Held {
                    nanos: h["nanos"].as_u64()?,
                    trial: h["trial"].as_str()?.into(),
                };
                Some((k.clone(), held))
            })
            .collect::<Option<_>>()?;
        let append = match &v["append"] {
            Value::Null => None,
            a => Some((a["trial"].as_str()?.into(), a["line"].as_str()?.into())),
        };
        Some(Self {
            campaign: v["campaign"].as_str()?.into(),
            cap: n("cap_nanos")?,
            max_calls: n("max_calls")?,
            ceiling: n("ceiling_nanos")?,
            spent: n("spent_nanos")?,
            calls: n("calls")?,
            refused: n("refused_calls")?,
            max_call: n("max_call_nanos")?,
            next_id: n("next_id")?,
            held,
            runs: Charge::map_of(&v["runs"])?,
            append,
            bytes: v["history"]["bytes"].as_u64()?,
            records: v["history"]["records"].as_u64()?,
            sha: v["history"]["sha256"].as_str()?.into(),
            lost: Charge::map_of(&v["unreported_runs"])?,
            reconciled: v["reconciled"].as_array()?.clone(),
        })
    }

    /// Nothing is outstanding and `log` is exactly the recorded history.
    fn check(&self, log: &[u8]) -> Result<(), String> {
        if !self.held.is_empty() || !self.runs.is_empty() || self.append.is_some() {
            let held: Vec<String> = self
                .held
                .iter()
                .map(|(id, h)| format!("{id} ({}, estimate USD {})", h.trial, usd(h.nanos)))
                .collect();
            let runs: Vec<&str> = self.runs.keys().map(String::as_str).collect();
            return Err(format!(
                "{LEDGER_FILE}: unresolved state: reservations [{}], pending runs [{}], pending append: {}; compare with the provider's billing, then use `bench app reconcile`",
                held.join(", "),
                runs.join(", "),
                self.append.is_some()
            ));
        }
        if log.len() as u64 != self.bytes || sha(log) != self.sha {
            return Err(format!(
                "{TRIALS_FILE}: does not match the history recorded in {LEDGER_FILE} ({} bytes, {} records)",
                self.bytes, self.records
            ));
        }
        Ok(())
    }

    fn display(&self) -> Value {
        let round = |n: u64| (usd(n) * 1e6).round() / 1e6;
        json!({"cap_usd": usd(self.cap), "spent_usd": round(self.spent), "calls": self.calls,
               "max_calls": self.max_calls, "refused_calls": self.refused, "max_call_usd": usd(self.max_call),
               "unreported_runs": self.lost.iter()
                   .map(|(t, c)| json!({"trial": t, "calls": c.calls, "charged_usd": usd(c.nanos)}))
                   .collect::<Vec<_>>()})
    }

    fn charge(&mut self, nanos: u64) {
        self.spent = self.spent.saturating_add(nanos);
        self.calls += 1;
        self.max_call = self.max_call.max(nanos);
    }
}

// ---- files ----

#[cfg(unix)]
struct OwnerLock(File);

#[cfg(unix)]
impl Drop for OwnerLock {
    fn drop(&mut self) {
        // A child started by another thread can briefly inherit the descriptor.
        let _ = rustix::fs::flock(&self.0, rustix::fs::FlockOperation::Unlock);
    }
}

#[cfg(unix)]
fn own(dir: &Path) -> Result<OwnerLock, String> {
    use rustix::fs::{flock, FlockOperation};
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))
        .map_err(|e| format!("{LOCK_FILE}: {e}"))?;
    match flock(&f, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(OwnerLock(f)),
        Err(e) if e == rustix::io::Errno::WOULDBLOCK => Err(format!(
            "{LOCK_FILE}: another process owns this campaign directory"
        )),
        Err(e) => Err(format!("{LOCK_FILE}: {e}")),
    }
}

#[cfg(not(unix))]
struct OwnerLock;

#[cfg(not(unix))]
fn own(_: &Path) -> Result<OwnerLock, String> {
    Err(format!(
        "{LOCK_FILE}: durable campaigns need Unix file locks"
    ))
}

/// `None` only when nothing exists at that name.
fn read(dir: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let path = dir.join(name);
    match std::fs::read(&path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound && path.symlink_metadata().is_err() => Ok(None),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

fn write_state(dir: &Path, s: &State) -> Result<(), String> {
    let tmp = dir.join("ledger.json.tmp");
    let save = || {
        // Only the directory owner writes this name. Discard a failed
        // staging entry without truncating another file via a link.
        match std::fs::remove_file(&tmp) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut f = File::create_new(&tmp)?;
        f.write_all(s.to_text().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, dir.join(LEDGER_FILE))?;
        sync_dir(dir)
    };
    save().map_err(|e: std::io::Error| format!("{LEDGER_FILE}: cannot save: {e}"))
}

/// Append and sync. `at` is the length the file must have beforehand.
fn append(path: &Path, at: Option<u64>, bytes: &[u8]) -> Result<(), String> {
    let save = || {
        let mut f = OpenOptions::new()
            .create(at.unwrap_or(0) == 0)
            .append(true)
            .open(path)?;
        let len = f.metadata()?.len();
        if at.is_some_and(|n| n != len) {
            return Err(std::io::Error::other("changed outside this campaign"));
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        match path.parent() {
            Some(d) if at == Some(0) => sync_dir(d),
            _ => Ok(()),
        }
    };
    save().map_err(|e: std::io::Error| format!("{TRIALS_FILE}: cannot append: {e}"))
}

// ---- ledger ----

struct Inner {
    state: State,
    hasher: Sha256,
    /// First failure. It stops every later operation of this ledger.
    fault: Option<String>,
}

struct Store {
    dir: PathBuf,
    _lock: OwnerLock,
}

/// Reserve one call slot and its estimated cost together before dispatch.
/// Settlement converts the slot to a completed call and charges the provider
/// report when available. Actual costs can exceed the estimate.
pub struct SpendLedger {
    store: Option<Store>,
    inner: Mutex<Inner>,
}

/// One call slot. Dropping it without settlement leaves it outstanding.
#[must_use]
pub struct Reservation {
    id: String,
    nanos: u64,
}

impl SpendLedger {
    /// In-memory ledger for library callers and tests: no recovery after a
    /// crash. The CLI always uses [`SpendLedger::open`].
    pub fn new(cap_usd: f64, max_calls: u64, initial_ceiling_usd: f64) -> Self {
        let state = State::new(
            "",
            nanos(cap_usd).unwrap_or(0),
            max_calls,
            nanos(initial_ceiling_usd).unwrap_or(u64::MAX),
        );
        Self::with(None, state, b"")
    }

    fn with(store: Option<Store>, state: State, log: &[u8]) -> Self {
        Self {
            store,
            inner: Mutex::new(Inner {
                state,
                hasher: Sha256::new_with_prefix(log),
                fault: None,
            }),
        }
    }

    /// Own `dir` and continue its campaign, or start one in an unused
    /// directory. `campaign` is the digest of everything that identifies it.
    pub fn open(
        dir: &Path,
        campaign: &str,
        cap_usd: f64,
        max_calls: u64,
        initial_ceiling_usd: f64,
    ) -> Result<Self, String> {
        let (Some(cap), Some(ceiling)) = (nanos(cap_usd), nanos(initial_ceiling_usd)) else {
            return Err("the spend cap and call estimate must be finite and not negative".into());
        };
        let lock = own(dir)?;
        let (state, log) = match read(dir, LEDGER_FILE)? {
            Some(bytes) => {
                let s = State::parse(&bytes)?;
                if s.campaign != campaign {
                    return Err(format!(
                        "{LEDGER_FILE}: belongs to a different campaign; use a new output directory"
                    ));
                }
                if (s.cap, s.max_calls, s.ceiling) != (cap, max_calls, ceiling) {
                    return Err(format!(
                        "{LEDGER_FILE}: the campaign is bound to a cap of USD {} and {} calls",
                        usd(s.cap),
                        s.max_calls
                    ));
                }
                let log = read(dir, TRIALS_FILE)?.unwrap_or_default();
                s.check(&log)?;
                (s, log)
            }
            None => {
                for name in PRIOR_EVIDENCE.into_iter().chain(DERIVED) {
                    if read(dir, name)?.is_some() {
                        return Err(format!(
                            "{LEDGER_FILE}: missing although {name} exists; the earlier spend is unknown"
                        ));
                    }
                }
                let s = State::new(campaign, cap, max_calls, ceiling);
                write_state(dir, &s)?;
                (s, vec![])
            }
        };
        for name in DERIVED {
            match std::fs::remove_file(dir.join(name)) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(format!("{name}: {e}")),
                _ => {}
            }
        }
        let store = Store {
            dir: dir.to_path_buf(),
            _lock: lock,
        };
        Ok(Self::with(Some(store), state, &log))
    }

    /// The lock, unless an earlier operation failed.
    fn live(&self) -> Result<MutexGuard<'_, Inner>, String> {
        let g = self.inner.lock().map_err(|_| "ledger poisoned")?;
        if let Some(f) = &g.fault {
            return Err(f.clone());
        }
        Ok(g)
    }

    fn fail<T>(g: &mut Inner, why: String) -> Result<T, String> {
        g.fault = Some(why.clone());
        Err(why)
    }

    fn commit(&self, g: &mut Inner, next: State) -> Result<(), String> {
        if let Some(st) = &self.store {
            if let Err(e) = write_state(&st.dir, &next) {
                return Self::fail(g, e);
            }
        }
        g.state = next;
        Ok(())
    }

    /// Why this ledger stopped. A cap refusal is not a fault.
    pub fn fault(&self) -> Option<String> {
        match self.inner.lock() {
            Ok(g) => g.fault.clone(),
            Err(_) => Some("ledger poisoned".into()),
        }
    }

    /// A file-backed ledger only covers the trial log beside it.
    pub fn bind_log(&self, out: &Path) -> Result<(), String> {
        match &self.store {
            Some(s) if s.dir.join(TRIALS_FILE) != out => Err(format!(
                "{}: not the trial log of this ledger",
                out.display()
            )),
            _ => Ok(()),
        }
    }

    pub fn reserve(&self) -> Result<Reservation, String> {
        self.reserve_for("")
    }

    /// On `Ok` the reservation is durable, and the call may be sent.
    fn reserve_for(&self, trial: &str) -> Result<Reservation, String> {
        let mut g = self.live()?;
        let s = &mut g.state;
        if s.held.len() as u64 >= s.max_calls.saturating_sub(s.calls) {
            s.refused += 1;
            return Err(format!("call cap {} reached", s.max_calls));
        }
        let c = s.max_call.saturating_mul(2).max(s.ceiling);
        let committed = s
            .held
            .values()
            .fold(s.spent, |n, h| n.saturating_add(h.nanos));
        if committed.saturating_add(c) > s.cap {
            s.refused += 1;
            return Err(format!(
                "spend cap USD {:.2} would be crossed (spent {:.4}, call ceiling {:.4})",
                usd(s.cap),
                usd(s.spent),
                usd(c)
            ));
        }
        let mut next = s.clone();
        next.next_id += 1;
        let id = format!("r{}", next.next_id);
        let trial = trial.to_string();
        next.held.insert(id.clone(), Held { nanos: c, trial });
        self.commit(&mut g, next)?;
        Ok(Reservation { id, nanos: c })
    }

    /// Record the provider-reported cost (`None`: a call with no report is
    /// charged its whole reservation, never zero). On `Err` the reservation
    /// stays outstanding, and the ledger's fault keeps the reported cost.
    pub fn settle(&self, r: Reservation, cost: Option<f64>) -> Result<(), String> {
        let note = match cost {
            Some(c) => format!("{} finished with a reported cost of USD {c}", r.id),
            None => format!("{} finished without a reported cost", r.id),
        };
        let mut g = self.inner.lock().map_err(|_| "ledger poisoned")?;
        if let Some(f) = &g.fault {
            let why = format!("{f}; {note}");
            return Self::fail(&mut g, why);
        }
        let Some(n) = cost.map_or(Some(r.nanos), nanos) else {
            return Self::fail(&mut g, format!("invalid provider cost: {note}"));
        };
        let mut next = g.state.clone();
        if let Some(h) = next.held.remove(&r.id) {
            if let Some(run) = next.runs.get_mut(&h.trial) {
                run.add(1, n);
            }
        }
        next.charge(n);
        if let Err(e) = self.commit(&mut g, next) {
            return Self::fail(&mut g, format!("{e}; {note}"));
        }
        Ok(())
    }

    /// Mark a trial as started. It stays pending until [`Self::record`].
    pub fn begin_run(&self, trial: &str) -> Result<(), String> {
        let mut g = self.live()?;
        let mut next = g.state.clone();
        if next.runs.insert(trial.into(), Charge::default()).is_some() {
            return Self::fail(&mut g, format!("trial `{trial}` is already running"));
        }
        self.commit(&mut g, next)
    }

    /// Append one trial record: save the intended line, append and sync it,
    /// then save the new history and close the run.
    pub fn record(&self, out: &Path, trial: &str, rec: &Value) -> Result<(), String> {
        self.bind_log(out)?;
        let mut g = self.live()?;
        let line = canonical(rec);
        let full = format!("{line}\n");
        let mut next = g.state.clone();
        let at = self.store.as_ref().map(|_| next.bytes);
        if self.store.is_some() {
            next.append = Some((trial.into(), line));
            self.commit(&mut g, next.clone())?;
        }
        if let Err(e) = append(out, at, full.as_bytes()) {
            return Self::fail(&mut g, e);
        }
        g.hasher.update(full.as_bytes());
        next.append = None;
        next.runs.remove(trial);
        next.bytes += full.len() as u64;
        next.records += 1;
        next.sha = hex(&g.hasher.clone().finalize());
        self.commit(&mut g, next)
    }

    fn call(
        &self,
        trial: &str,
        inner: &dyn ModelClient,
        prompt: &str,
        seed: u64,
    ) -> Result<Generation, ModelError> {
        let r = self.reserve_for(trial).map_err(|m| {
            if self.fault().is_some() {
                ModelError::Ledger(m)
            } else {
                ModelError::Budget(m)
            }
        })?;
        let reply = inner.generate(prompt, seed);
        // A failed call may still have been billed upstream: charge the
        // reported cost, or the whole reservation when none was reported.
        let cost = match &reply {
            Ok(g) => g.cost_usd,
            Err(ModelError::Reported { usage, .. }) => usage.cost_usd,
            Err(_) => None,
        };
        self.settle(r, cost).map_err(ModelError::Ledger)?;
        reply
    }

    /// [`evidence`] for the campaign that already owns the directory. Every
    /// other operation of this ledger waits until the result is dropped.
    pub fn evidence(&self) -> Result<Evidence<'_>, String> {
        let g = self.live()?;
        let st = self.store.as_ref().ok_or("the ledger has no directory")?;
        Evidence::load(&st.dir, None, Some(g))
    }

    pub fn snapshot(&self) -> Value {
        self.inner.lock().expect("ledger").state.display()
    }

    pub fn spent(&self) -> f64 {
        self.inner.lock().map_or(f64::MAX, |g| usd(g.state.spent))
    }
}

/// A client that charges every call to a ledger and refuses past the cap.
pub struct Metered<'a> {
    pub inner: &'a dyn ModelClient,
    pub ledger: &'a SpendLedger,
    /// Local models have no billing: their calls are not charged.
    pub billed: bool,
}

impl ModelClient for Metered<'_> {
    fn generate(&self, prompt: &str, seed: u64) -> Result<Generation, ModelError> {
        if !self.billed {
            return self.inner.generate(prompt, seed);
        }
        self.ledger.call("", self.inner, prompt, seed)
    }
}

/// [`Metered`] for one campaign trial, so its charges are traced to it.
pub struct MeteredRun<'a> {
    pub client: Metered<'a>,
    pub trial: &'a str,
}

impl ModelClient for MeteredRun<'_> {
    fn generate(&self, prompt: &str, seed: u64) -> Result<Generation, ModelError> {
        let c = &self.client;
        if !c.billed {
            return c.inner.generate(prompt, seed);
        }
        c.ledger.call(self.trial, c.inner, prompt, seed)
    }
}

// ---- recovery ----

/// The verified trial log and spend of a campaign with nothing outstanding.
/// It keeps the directory owned (or the owning ledger idle) until dropped, so
/// hold it until everything derived from it is written.
pub struct Evidence<'a> {
    pub dir: PathBuf,
    pub spend: Value,
    records: u64,
    /// The bytes that matched the ledger. The file is never read again.
    log: Vec<u8>,
    _lock: Option<OwnerLock>,
    _ledger: Option<MutexGuard<'a, Inner>>,
}

impl<'a> Evidence<'a> {
    /// The caller passes whichever guard makes it the owner of `dir`.
    fn load(
        dir: &Path,
        lock: Option<OwnerLock>,
        ledger: Option<MutexGuard<'a, Inner>>,
    ) -> Result<Self, String> {
        let bytes = read(dir, LEDGER_FILE)?
            .ok_or_else(|| format!("{LEDGER_FILE}: missing; the spend is unknown"))?;
        let s = State::parse(&bytes)?;
        let log = read(dir, TRIALS_FILE)?;
        s.check(log.as_deref().unwrap_or_default())?;
        Ok(Self {
            dir: dir.to_path_buf(),
            spend: s.display(),
            records: s.records,
            log: log.ok_or_else(|| format!("{TRIALS_FILE}: no trial was recorded"))?,
            _lock: lock,
            _ledger: ledger,
        })
    }

    /// The records in the verified bytes.
    pub fn rows(&self, schema: &str) -> Result<Vec<Value>, String> {
        let text = std::str::from_utf8(&self.log).map_err(|e| format!("{TRIALS_FILE}: {e}"))?;
        let rows = super::resolve::parse(text, schema)?;
        if rows.len() as u64 != self.records {
            return Err(format!(
                "{TRIALS_FILE}: {} records, but {LEDGER_FILE} has {}",
                rows.len(),
                self.records
            ));
        }
        Ok(rows)
    }
}

/// Own `dir` and verify it. Refused while a campaign or another report runs.
pub fn evidence(dir: &Path) -> Result<Evidence<'static>, String> {
    let lock = own(dir)?;
    Evidence::load(dir, Some(lock), None)
}

/// Why results over this ledger must not support a conclusion, if anything.
pub fn withheld(ledger: &Value) -> Option<String> {
    let n = ledger["unreported_runs"].as_array().map_or(0, Vec::len);
    (n > 0).then(|| {
        format!("{n} interrupted trial(s) were charged but have no record of their paid attempts")
    })
}

/// Resolve an interrupted campaign. `charges` must name every outstanding
/// reservation, and only those, with its actual cost in USD. A pending append
/// is completed from the line saved in the ledger. No provider is called.
pub fn reconcile(dir: &Path, charges: &BTreeMap<String, f64>) -> Result<String, String> {
    let _lock = own(dir)?;
    let bytes = read(dir, LEDGER_FILE)?
        .ok_or_else(|| format!("{LEDGER_FILE}: missing; the spend cannot be reconciled"))?;
    let mut s = State::parse(&bytes)?;
    if let Some(id) = s.held.keys().find(|id| !charges.contains_key(*id)) {
        return Err(format!("reservation {id} needs --charge {id}=USD"));
    }
    if let Some(id) = charges.keys().find(|id| !s.held.contains_key(*id)) {
        return Err(format!("{id} is not an outstanding reservation"));
    }
    let mut actual = BTreeMap::new();
    for (id, c) in charges {
        let n = nanos(*c).ok_or_else(|| format!("{id}: invalid charge {c}"))?;
        actual.insert(id.clone(), n);
    }
    let mut log = read(dir, TRIALS_FILE)?.unwrap_or_default();
    let known = s.bytes as usize;
    if log.len() < known || sha(&log[..known]) != s.sha {
        return Err(format!(
            "{TRIALS_FILE}: recorded history was changed or lost"
        ));
    }
    let tail = log.split_off(known);
    let full = s.append.as_ref().map(|(_, line)| format!("{line}\n"));
    let Some(rest) = full
        .as_deref()
        .unwrap_or("")
        .as_bytes()
        .strip_prefix(&tail[..])
    else {
        return Err(format!(
            "{TRIALS_FILE}: unknown data after the recorded history"
        ));
    };
    if let (Some(full), Some((trial, _))) = (&full, s.append.take()) {
        append(
            &dir.join(TRIALS_FILE),
            Some((known + tail.len()) as u64),
            rest,
        )?;
        log.extend_from_slice(full.as_bytes());
        s.runs.remove(&trial);
        s.bytes = log.len() as u64;
        s.records += 1;
        s.sha = sha(&log);
    }
    for (id, h) in std::mem::take(&mut s.held) {
        let n = actual[&id];
        s.charge(n);
        s.runs.entry(h.trial.clone()).or_default().add(1, n);
        s.reconciled
            .push(json!({"reservation": id, "trial": h.trial,
            "reserved_nanos": h.nanos, "charged_nanos": n}));
    }
    for (trial, c) in std::mem::take(&mut s.runs) {
        if c.calls > 0 {
            s.lost.entry(trial).or_default().add(c.calls, c.nanos);
        }
    }
    write_state(dir, &s)?;
    Ok(format!(
        "reconciled: {} charge(s), spent USD {} of {}, {} trial record(s), {} interrupted paid trial(s)\n",
        actual.len(),
        usd(s.spent),
        usd(s.cap),
        s.records,
        s.lost.len()
    ))
}
