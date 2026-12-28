pub(crate) mod cfg_reservation;
pub(crate) mod detached;
#[cfg(feature = "unstable-workflow-profiling")]
pub(crate) mod exclusive_debits;
pub(crate) mod format_acceptance;
pub(crate) mod identity_reservation;
pub(crate) mod key_directory;
pub(crate) mod prepaid;
mod request_reservation;
use request_reservation::reserve_optional;
#[cfg(test)]
pub(crate) mod stage_debits;
use std::cell::{Cell, RefCell};
use std::fmt::{self, Write as _};
use std::ops::Deref;
use std::rc::Rc;

/// First sticky refusal in one bounded phase. This is ledger evidence, not RSS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReservationRefusal {
    pub(crate) requested: usize,
    pub(crate) remaining: usize,
    pub(crate) floor: usize,
    pub(crate) stage: Option<ReservationStage>,
}

/// Compiler-owned labels for the operation enclosing a required reservation.
/// They never derive from source or from a forecast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReservationStage {
    ResolvedCore,
    CompactValidation,
    UncachedSyntheticPeak,
    AuthoredModuleValidation,
    FrontendLookup,
    SelectiveResolution,
    FrontendRetention,
    ImportedVecInstances,
    CorePrebound,
    ExpectedEdges,
    ResolvedCallEdges,
    StubSignatures,
    DeclarationFacts,
    RetainedFacts,
    CoreDirectories,
    EdgeProof,
    SyntheticModule,
    CachedValidation,
    FreshResolution,
    HirLowering,
    HirLoanPlans,
    HirInstanceLoanPlans,
    HirCleanupInventories,
    HirInstanceCleanupInventories,
    HirCleanupPlans,
    HirYieldProfiles,
    HirValidation,
    CanonicalLoanStorage,

    LoanCandidateInventory,
    LoanCfgDiscovery,
    LoanCfgPoints,
    LoanCfgEdges,
    LoanCanonicalAppend,
    LoanOrderedDirectoryNode,
    LoanVectorBacking,

    RetainedModule,
    LoanIdentityInventory,
    RetainedLoanScratch,
    RetainedLoanSidecars,
}

impl ReservationStage {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ResolvedCore => "resolved core construction",
            Self::CompactValidation => "compact validation inventory construction",
            Self::UncachedSyntheticPeak => "uncached synthetic AST peak reservation",
            Self::AuthoredModuleValidation => "authored module signature validation",
            Self::FrontendLookup => "frontend checked module lookup",
            Self::SelectiveResolution => "frontend selective function resolution",
            Self::FrontendRetention => "frontend resolved module retention",
            Self::ImportedVecInstances => "imported Vec instance inventory",
            Self::CorePrebound => "resolved-core prebound",
            Self::ExpectedEdges => "expected workspace edges",
            Self::ResolvedCallEdges => "resolved call edges",
            Self::StubSignatures => "workspace stub signatures",
            Self::DeclarationFacts => "workspace declaration facts",
            Self::RetainedFacts => "retained workspace facts",
            Self::CoreDirectories => "resolved module directories",
            Self::EdgeProof => "workspace edge proof",
            Self::SyntheticModule => "synthetic module construction",
            Self::CachedValidation => "cached HIR validation",
            Self::FreshResolution => "fresh HIR resolution",
            Self::HirLowering => "HIR expression and type lowering",
            Self::HirLoanPlans => "HIR function loan plans",
            Self::HirInstanceLoanPlans => "HIR instance loan plans",
            Self::HirCleanupInventories => "HIR function cleanup inventories",
            Self::HirInstanceCleanupInventories => "HIR instance cleanup inventories",
            Self::HirCleanupPlans => "HIR canonical cleanup plans",
            Self::HirYieldProfiles => "HIR yield profile validation",
            Self::HirValidation => "HIR final validation",
            Self::CanonicalLoanStorage => "canonical shared-loan storage preparation",

            Self::LoanCandidateInventory => "loan candidate inventory",
            Self::LoanCfgDiscovery => "loan CFG expression discovery",
            Self::LoanCfgPoints => "loan CFG point directory construction",
            Self::LoanCfgEdges => "loan CFG edge construction",
            Self::LoanCanonicalAppend => "canonical loan directory append",
            Self::LoanOrderedDirectoryNode => "loan ordered directory node allocation",
            Self::LoanVectorBacking => "loan vector backing allocation",
            Self::RetainedModule => "resolved module retention",
            Self::LoanIdentityInventory => "loan identity inventory",
            Self::RetainedLoanScratch => "retained loan scratch allocation",
            Self::RetainedLoanSidecars => "retained loan sidecar capacity",
        }
    }
}

struct Budget {
    initial: usize,
    remaining: Cell<usize>,
    floor: Cell<usize>,
    overflowed: Cell<bool>,
    first_refusal: Cell<Option<ReservationRefusal>>,
    first_site: Cell<Option<ReservationSite>>,
    stage: Cell<Option<ReservationStage>>,
}

// Test fixtures that observe the enclosing budget itself must acquire this
// backing before with_limit creates its Rc. This is not a compiler allowance.
#[cfg(test)]
pub(crate) fn test_budget_backing_bytes() -> usize {
    let (layout, _) = std::alloc::Layout::new::<[usize; 2]>()
        .extend(std::alloc::Layout::new::<Budget>())
        .expect("fixed Rc header and Budget layout");
    layout.pad_to_align().size()
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Budget>>> = const { RefCell::new(None) };
}

pub(crate) fn with_limit<T>(limit: usize, operation: impl FnOnce() -> T) -> (T, bool) {
    let (value, overflowed, _) = with_limit_usage(limit, operation);
    (value, overflowed)
}

pub(crate) fn with_limit_usage<T>(limit: usize, operation: impl FnOnce() -> T) -> (T, bool, usize) {
    let (value, overflowed, consumed, _) = with_limit_usage_refusal(limit, operation);
    (value, overflowed, consumed)
}

pub(crate) fn with_limit_usage_refusal<T>(
    limit: usize,
    operation: impl FnOnce() -> T,
) -> (T, bool, usize, Option<ReservationRefusal>) {
    struct Restore {
        previous: Option<Rc<Budget>>,
        current: Rc<Budget>,
        initial: usize,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            let consumed = self.initial.saturating_sub(self.current.remaining.get());
            let previous = self.previous.take();
            ACTIVE.with(|active| {
                active.replace(previous.clone());
            });
            #[cfg(feature = "unstable-workflow-profiling")]
            crate::workflow_profile::plan_comparison::observe_ledger_transition();
            if let Some(parent) = previous {
                if !reserve(Some(&parent), consumed) {
                    record_refusal(&parent, consumed);
                    // A refused reservation normally means nothing was
                    // written, but here the child already emitted the bytes:
                    // they cannot be un-spent. Charge the parent anyway, so
                    // `consumed` and `active_remaining` stay truthful, and
                    // report the refusal.
                    let remaining = parent.remaining.get();
                    parent.remaining.set(remaining.saturating_sub(consumed));
                    #[cfg(test)]
                    stage_debits::debit(&parent, remaining.min(consumed));
                    #[cfg(feature = "unstable-workflow-profiling")]
                    exclusive_debits::exceptional_settlement(&parent, remaining.min(consumed));
                    parent.overflowed.set(true);
                }
            }
        }
    }
    let parent = active();
    let effective_limit = parent
        .as_ref()
        .map_or(limit, |budget| limit.min(budget.remaining.get()));
    let budget = Rc::new(Budget {
        initial: effective_limit,
        remaining: Cell::new(effective_limit),
        floor: Cell::new(0),
        overflowed: Cell::new(false),
        first_refusal: Cell::new(None),
        first_site: Cell::new(None),
        stage: Cell::new(None),
    });
    let previous = ACTIVE.with(|active| active.replace(Some(Rc::clone(&budget))));
    #[cfg(feature = "unstable-workflow-profiling")]
    crate::workflow_profile::plan_comparison::observe_ledger_transition();
    let restore = Restore {
        previous,
        current: Rc::clone(&budget),
        initial: effective_limit,
    };
    let value = operation();
    let overflowed = budget.overflowed.get();
    let consumed = effective_limit.saturating_sub(budget.remaining.get());
    let refusal = budget.first_refusal.get();
    drop(restore);
    (value, overflowed, consumed, refusal)
}

/// Compiler-owned call-site evidence, never a payer or source identity.
pub(crate) type ReservationSite = &'static std::panic::Location<'static>;

pub(crate) fn with_limit_usage_refusal_site<T>(
    limit: usize,
    operation: impl FnOnce() -> T,
) -> (
    T,
    bool,
    usize,
    Option<ReservationRefusal>,
    Option<ReservationSite>,
) {
    let ((value, site), overflowed, consumed, refusal) = with_limit_usage_refusal(limit, || {
        let value = operation();
        let site = active().and_then(|budget| budget.first_site.get());
        (value, site)
    });
    (value, overflowed, consumed, refusal, site)
}

fn active() -> Option<Rc<Budget>> {
    ACTIVE.with(|active| active.borrow().clone())
}

/// Read the active budget in place. A caller that only asks or debits needs no
/// owner of its own, and validation asks once for nearly every node. `operation`
/// must not enter or leave a budget. It is a closure, so it hides the call site
/// from [`record_refusal`]: refuse outside it.
fn with_active<T>(operation: impl FnOnce(Option<&Budget>) -> T) -> T {
    ACTIVE.with(|active| operation(active.borrow().as_deref()))
}

/// Whether the required reservation of `length` would be admitted.
fn admits(budget: Option<&Budget>, length: usize) -> bool {
    budget.is_none_or(|budget| {
        !budget.overflowed.get()
            && length
                .checked_add(budget.floor.get())
                .is_some_and(|required| required <= budget.remaining.get())
    })
}

#[track_caller]
fn record_refusal(budget: &Budget, length: usize) {
    if budget.first_refusal.get().is_none() {
        #[cfg(test)]
        stage_debits::refusal(budget, length);
        #[cfg(feature = "unstable-workflow-profiling")]
        exclusive_debits::refusal(budget, length, std::panic::Location::caller());
        budget.first_site.set(Some(std::panic::Location::caller()));
        budget.first_refusal.set(Some(ReservationRefusal {
            requested: length,
            remaining: budget.remaining.get(),
            floor: budget.floor.get(),
            stage: budget.stage.get(),
        }));
    }
}

/// A stage belongs to the current budget only. Nested budgets start unlabelled,
/// and unwind restores the previous stage before the next reservation.
pub(crate) fn with_reservation_stage<T>(
    stage: ReservationStage,
    operation: impl FnOnce() -> T,
) -> T {
    #[cfg(test)]
    let _allocation_phase = crate::test_allocation_observer::phase_guard(stage);
    let restore = reservation_stage_guard(stage);
    let value = operation();
    drop(restore);
    value
}

/// Fixed-size restoration handle. Cloning the existing budget Rc allocates no
/// backing, and the handle never changes budget ownership or refusal selection.
pub(crate) struct ReservationStageGuard(Option<(Rc<Budget>, Option<ReservationStage>)>);
impl Drop for ReservationStageGuard {
    fn drop(&mut self) {
        if let Some((budget, previous)) = self.0.take() {
            budget.stage.set(previous);
        }
    }
}
pub(crate) fn reservation_stage_guard(stage: ReservationStage) -> ReservationStageGuard {
    ReservationStageGuard(active().map(|budget| {
        let previous = budget.stage.replace(Some(stage));
        (budget, previous)
    }))
}

/// Classify only the otherwise unlabelled outer loan-storage operation. An
/// existing semantic phase always wins; no new owner, state or debit is made.
pub(crate) fn loan_allocation_stage_guard(stage: ReservationStage) -> ReservationStageGuard {
    ReservationStageGuard(active().and_then(|budget| {
        if budget.stage.get() != Some(ReservationStage::CanonicalLoanStorage) {
            return None;
        }
        let previous = budget.stage.replace(Some(stage));
        Some((budget, previous))
    }))
}

macro_rules! staged {
    ($stage:ident, $operation:expr) => {
        $crate::bounded_output::with_reservation_stage(
            $crate::bounded_output::ReservationStage::$stage,
            || $operation,
        )
    };
}
pub(crate) use staged;

#[track_caller]
fn reserve(budget: Option<&Budget>, length: usize) -> bool {
    if budget.is_some_and(|budget| budget.overflowed.get()) {
        #[cfg(feature = "unstable-workflow-profiling")]
        exclusive_debits::path_census::request(budget, length, false);
        return false;
    }
    reserve_optional(budget, length)
}

pub(crate) fn reserve_active(length: usize) -> bool {
    let budget = active();
    reserve_optional(budget.as_deref(), length)
}

/// Read-only eligibility for a prospective required reservation. This grants
/// no storage, spends no bytes and leaves the original refusal frontier intact.
pub(crate) fn active_required_fits(length: usize) -> bool {
    with_active(|budget| admits(budget, length))
}

/// Required work cannot turn a reserved-floor refusal into successful output.
/// Preserve the ordinary reservation debit while making every refusal sticky.
#[track_caller]
pub(crate) fn reserve_active_required(length: usize) -> bool {
    // An admitted request records no site, so it may be debited in place.
    if with_active(|budget| admits(budget, length) && reserve_optional(budget, length)) {
        return true;
    }
    let budget = active();
    if budget
        .as_ref()
        .is_some_and(|budget| budget.overflowed.get())
    {
        #[cfg(feature = "unstable-workflow-profiling")]
        exclusive_debits::path_census::request(budget.as_deref(), length, false);
        return false;
    }
    let admitted = reserve(budget.as_deref(), length);
    if !admitted {
        if let Some(budget) = budget {
            record_refusal(&budget, length);
            budget.overflowed.set(true);
        }
    }
    admitted
}

/// Fail a required allocator frontier without manufacturing another allocation
/// request. Already selected receipts and actual debits remain unchanged.
#[track_caller]
pub(crate) fn refuse_active_required(requested: usize) {
    if let Some(budget) = active() {
        record_refusal(&budget, requested);
        budget.overflowed.set(true);
    }
}

pub(crate) fn reserve_active_preserving(length: usize, floor: usize) -> bool {
    let budget = active();
    let Some(budget) = budget.as_deref() else {
        return true;
    };
    let floor = floor.max(budget.floor.get());
    let Some(required) = length.checked_add(floor) else {
        #[cfg(feature = "unstable-workflow-profiling")]
        exclusive_debits::path_census::request(Some(budget), length, false);
        return false;
    };
    if required > budget.remaining.get() {
        #[cfg(feature = "unstable-workflow-profiling")]
        exclusive_debits::path_census::request(Some(budget), length, false);
        return false;
    }
    reserve_optional(Some(budget), length)
}

pub(crate) fn set_active_floor(floor: usize) -> bool {
    let Some(budget) = active() else {
        return true;
    };
    if floor > budget.remaining.get() {
        return false;
    }
    budget.floor.set(floor);
    true
}

pub(crate) fn clear_active_floor() {
    if let Some(budget) = active() {
        budget.floor.set(0);
    }
}

// Read-only feature evidence; no ledger reference or reservation authority escapes.
#[cfg(feature = "unstable-workflow-profiling")]
pub(crate) fn active_ledger_snapshot(
) -> Option<crate::workflow_profile::plan_comparison::LedgerSnapshot> {
    ACTIVE.with(|active| {
        let active = active.try_borrow().ok()?;
        let budget = active.as_ref()?;
        crate::workflow_profile::plan_comparison::LedgerSnapshot::observe(
            Rc::as_ptr(budget) as usize,
            budget.remaining.get(),
        )
    })
}

pub(crate) fn active_remaining() -> Option<usize> {
    with_active(|budget| budget.map(|budget| budget.remaining.get()))
}

/// Read-only allowance outside the reserved trailer lane; grants no storage.
pub(crate) fn active_usable_remaining() -> Option<usize> {
    with_active(|budget| {
        budget.map(|budget| budget.remaining.get().saturating_sub(budget.floor.get()))
    })
}

/// Infallible bounded helpers may return an empty carrier after refusal.
/// Publication boundaries must reject that sticky state even when their
/// surrounding operation otherwise returned success.
pub(crate) fn active_refused() -> bool {
    with_active(|budget| budget.is_some_and(|budget| budget.overflowed.get()))
}

pub(crate) fn active_limit() -> Option<usize> {
    with_active(|budget| budget.map(|budget| budget.initial))
}

/// Whether no budget is active or the active one has refused, in one lookup.
pub(crate) fn active_absent_or_refused() -> bool {
    with_active(|budget| budget.is_none_or(|budget| budget.overflowed.get()))
}

fn reserve_sink(captured: Option<&Rc<Budget>>, length: usize) -> bool {
    let current = active();
    let budget = current.as_deref().or_else(|| captured.map(Rc::as_ref));
    reserve(budget, length)
}

fn reserve_optional_sink(captured: Option<&Rc<Budget>>, length: usize) -> bool {
    let current = active();
    reserve_optional(
        current.as_deref().or_else(|| captured.map(Rc::as_ref)),
        length,
    )
}

macro_rules! bformat {
    ($($argument:tt)*) => {
        $crate::bounded_output::budgeted_format(format_args!($($argument)*))
    };
}
pub(crate) use bformat;

/// Formats `arguments` in one pass, charging every append to the active
/// budget before it is written.
///
/// Each placeholder's formatter runs exactly once, so a formatter that emits
/// different bytes on different invocations cannot return bytes it was not
/// charged for. A refused append stops formatting. Bytes already appended stay
/// charged: the work was done even though the artifact is discarded.
///
/// Failure is never a successful artifact. A refused append, or a formatter
/// that returns `fmt::Error` after a partial write, yields an empty string and
/// fails the active budget closed through its overflow flag. Outside any
/// budget a formatter error panics, as `std::format!` does, rather than
/// publishing partial text.
pub(crate) fn budgeted_format(arguments: fmt::Arguments<'_>) -> String {
    let budget = active();
    match format_within(budget.as_deref(), arguments) {
        Ok(output) => output,
        Err(FormatFailure::Refused) => String::new(),
        Err(FormatFailure::Formatter) => match budget {
            Some(budget) => {
                budget.overflowed.set(true);
                String::new()
            }
            None => panic!("a formatting trait implementation returned an error"),
        },
    }
}

/// Why single-pass formatting produced no artifact.
#[derive(Debug, PartialEq, Eq)]
enum FormatFailure {
    /// The budget refused an append. `reserve` has already recorded whether
    /// that refusal was an overflow or a reserved-floor boundary.
    Refused,
    /// A formatter returned `fmt::Error` on its own.
    Formatter,
}

fn format_within(
    budget: Option<&Budget>,
    arguments: fmt::Arguments<'_>,
) -> Result<String, FormatFailure> {
    struct ReservingWriter<'a> {
        budget: Option<&'a Budget>,
        output: String,
        refused: bool,
    }
    impl fmt::Write for ReservingWriter<'_> {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            if self.refused || !reserve(self.budget, value.len()) {
                self.refused = true;
                return Err(fmt::Error);
            }
            self.output.push_str(value);
            Ok(())
        }
    }
    let mut writer = ReservingWriter {
        budget,
        output: String::new(),
        refused: false,
    };
    match writer.write_fmt(arguments) {
        Ok(()) if !writer.refused => Ok(writer.output),
        _ if writer.refused => Err(FormatFailure::Refused),
        _ => Err(FormatFailure::Formatter),
    }
}

pub(crate) fn budgeted_join(values: impl IntoIterator<Item = String>, separator: &str) -> String {
    let values = values.into_iter().collect::<Vec<_>>();
    join_slices(&values, separator)
}

pub(crate) fn budgeted_clone(value: &str) -> String {
    let budget = active();
    if !reserve(budget.as_deref(), value.len()) {
        return String::new();
    }
    value.to_owned()
}

pub(crate) trait BudgetedJoin {
    fn budgeted_join(&self, separator: &str) -> String;
}

impl<T: AsRef<str>> BudgetedJoin for [T] {
    fn budgeted_join(&self, separator: &str) -> String {
        join_slices(self, separator)
    }
}

fn join_slices<T: AsRef<str>>(values: &[T], separator: &str) -> String {
    let length = values
        .iter()
        .try_fold(0usize, |length, value| {
            length.checked_add(value.as_ref().len())
        })
        .and_then(|length| {
            separator
                .len()
                .checked_mul(values.len().saturating_sub(1))
                .and_then(|separators| length.checked_add(separators))
        });
    let budget = active();
    let Some(length) = length else {
        if let Some(budget) = budget {
            budget.overflowed.set(true);
        }
        return String::new();
    };
    if !reserve(budget.as_deref(), length) {
        return String::new();
    }
    let mut output = String::with_capacity(length);
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            output.push_str(separator);
        }
        output.push_str(value.as_ref());
    }
    output
}

pub(crate) mod classifier_string;

pub(crate) struct CappedString {
    bytes: String,
    budget: Option<Rc<Budget>>,
}

impl CappedString {
    pub(crate) fn new() -> Self {
        Self {
            bytes: String::new(),
            budget: active(),
        }
    }

    #[cfg(test)]
    pub(crate) fn allocated_capacity(&self) -> usize {
        self.bytes.capacity()
    }

    pub(crate) fn push_str(&mut self, value: &str) {
        if reserve_sink(self.budget.as_ref(), value.len()) {
            self.bytes.push_str(value);
        }
    }

    pub(crate) fn push(&mut self, value: char) {
        if reserve_sink(self.budget.as_ref(), value.len_utf8()) {
            self.bytes.push(value);
        }
    }

    pub(crate) fn into_string(self) -> String {
        self.bytes
    }
}

impl fmt::Write for CappedString {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        self.push_str(value);
        Ok(())
    }
}

pub(crate) struct CappedVec {
    bytes: Vec<u8>,
    budget: Option<Rc<Budget>>,
}

impl CappedVec {
    pub(crate) fn new() -> Self {
        Self {
            bytes: Vec::new(),
            budget: active(),
        }
    }

    pub(crate) fn from_slice(value: &[u8]) -> Self {
        let mut output = Self::new();
        output.extend_from_slice(value);
        output
    }

    pub(crate) fn push(&mut self, value: u8) {
        if reserve_optional_sink(self.budget.as_ref(), 1) {
            self.bytes.push(value);
        }
    }

    pub(crate) fn extend<const N: usize>(&mut self, values: [u8; N]) {
        self.extend_from_slice(&values);
    }

    pub(crate) fn extend_from_slice(&mut self, values: &[u8]) {
        if reserve_optional_sink(self.budget.as_ref(), values.len()) {
            self.bytes.extend_from_slice(values);
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.bytes
    }
}

impl Deref for CappedVec {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use super::{
        active_limit, active_remaining, budgeted_clone, budgeted_format, budgeted_join,
        clear_active_floor, reserve_active, reserve_active_preserving, reserve_active_required,
        set_active_floor, with_limit, with_limit_usage, BudgetedJoin as _, CappedString, CappedVec,
    };

    /// Emits `first` on its first invocation and `later` on every other one,
    /// counting invocations.
    struct Changing {
        calls: std::cell::Cell<usize>,
        first: &'static str,
        later: &'static str,
    }

    impl Changing {
        fn new(first: &'static str, later: &'static str) -> Self {
            Self {
                calls: std::cell::Cell::new(0),
                first,
                later,
            }
        }
    }

    impl std::fmt::Display for Changing {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let invocation = self.calls.get();
            self.calls.set(invocation + 1);
            f.write_str(if invocation == 0 {
                self.first
            } else {
                self.later
            })
        }
    }

    /// Hides a literal from `format_args!`, which would otherwise inline it
    /// into the template and merge adjacent pieces into one append.
    fn piece(value: &str) -> &str {
        std::hint::black_box(value)
    }

    /// Writes a prefix and then fails, as a broken formatter may.
    struct PartialThenError(&'static str);

    impl std::fmt::Display for PartialThenError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)?;
            Err(std::fmt::Error)
        }
    }

    #[test]
    fn exact_limit_succeeds_and_over_limit_fails_closed() {
        let (exact, overflowed) = with_limit(4, || {
            let mut output = CappedString::new();
            output.push_str("four");
            output.into_string()
        });
        assert_eq!(exact, "four");
        assert!(!overflowed);

        let (over, overflowed) = with_limit(3, || {
            let mut output = CappedString::new();
            output.push_str("four");
            output.into_string()
        });
        assert_eq!(over, "");
        assert!(overflowed);
    }

    #[test]
    fn join_length_is_checked_and_budgeted() {
        let (joined, overflowed) =
            with_limit(5, || budgeted_join(["ab".to_owned(), "cd".to_owned()], ","));
        assert_eq!(joined, "ab,cd");
        assert!(!overflowed);

        let (joined, overflowed) =
            with_limit(4, || budgeted_join(["ab".to_owned(), "cd".to_owned()], ","));
        assert_eq!(joined, "");
        assert!(overflowed);
    }

    #[test]
    fn nested_budget_debits_parent_and_parent_sink_uses_child() {
        let (_, parent_overflowed) = with_limit(5, || {
            let mut parent_sink = CappedString::new();
            let (_, child_overflowed) = with_limit(3, || parent_sink.push_str("four"));
            assert!(child_overflowed);
            parent_sink.push_str("five!");
            assert_eq!(parent_sink.into_string(), "five!");
        });
        assert!(!parent_overflowed);

        let (_, parent_overflowed) = with_limit(5, || {
            let (_, child_overflowed) = with_limit(4, || {
                let mut output = CappedString::new();
                output.push_str("four");
            });
            assert!(!child_overflowed);
            let mut output = CappedString::new();
            output.push_str("xx");
        });
        assert!(parent_overflowed);
    }

    #[test]
    fn panic_restores_and_debits_parent_budget() {
        let (_, parent_overflowed) = with_limit(5, || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let _ = with_limit(4, || {
                    let mut output = CappedString::new();
                    output.push_str("four");
                    panic!("injected");
                });
            }));
            assert!(result.is_err());
            let mut output = CappedString::new();
            output.push_str("xx");
        });
        assert!(parent_overflowed);
    }

    #[test]
    fn usage_reports_exact_debits_and_preserves_nested_restoration() {
        let ((child_overflowed, child_used), parent_overflowed, parent_used) =
            with_limit_usage(7, || {
                let (_, child_overflowed, child_used) = with_limit_usage(4, || {
                    let mut output = CappedString::new();
                    output.push_str("abc");
                });
                let mut output = CappedString::new();
                output.push_str("defg");
                (child_overflowed, child_used)
            });
        assert!(!child_overflowed);
        assert_eq!(child_used, 3);
        assert!(!parent_overflowed);
        assert_eq!(parent_used, 7);

        let (_, overflowed, used) = with_limit_usage(2, || {
            let mut output = CappedString::new();
            output.push_str("abc");
        });
        assert!(overflowed);
        assert_eq!(used, 0);

        let (_, overflowed, used) = with_limit_usage(3, || {
            let mut output = CappedString::new();
            output.push_str("xyz");
        });
        assert!(!overflowed);
        assert_eq!(used, 3);
    }

    #[test]
    fn zero_and_one_byte_budgets_admit_only_what_fits() {
        // A zero budget still admits an empty write: nothing is spent, so
        // nothing overflows. The first byte is what fails.
        let (empty, overflowed, used) = with_limit_usage(0, || {
            let mut output = CappedString::new();
            output.push_str("");
            output.into_string()
        });
        assert_eq!(empty, "");
        assert!(!overflowed);
        assert_eq!(used, 0);

        let (nothing, overflowed) = with_limit(0, || {
            let mut output = CappedString::new();
            output.push('a');
            output.into_string()
        });
        assert_eq!(nothing, "");
        assert!(overflowed);

        let (one, overflowed, used) = with_limit_usage(1, || {
            let mut output = CappedString::new();
            output.push('a');
            output.into_string()
        });
        assert_eq!(one, "a");
        assert!(!overflowed);
        assert_eq!(used, 1);

        let (over, overflowed) = with_limit(1, || {
            let mut output = CappedString::new();
            output.push_str("ab");
            output.into_string()
        });
        assert_eq!(over, "");
        assert!(overflowed);
    }

    #[test]
    fn budgets_count_bytes_and_never_split_a_code_point() {
        // `é` is two bytes and `€` is three: a three-byte budget admits the
        // first and must refuse the second whole rather than write a prefix
        // of its encoding.
        let (output, overflowed) = with_limit(3, || {
            let mut output = CappedString::new();
            output.push('é');
            output.push('€');
            output.into_string()
        });
        assert_eq!(output, "é");
        assert_eq!(output.len(), 2);
        assert!(overflowed);
        assert_eq!(output.chars().count(), 1);

        // Two characters, four bytes: the budget is spent in bytes, so a
        // three-byte budget refuses the string outright.
        let (output, overflowed) = with_limit(3, || {
            let mut output = CappedString::new();
            output.push_str("éé");
            output.into_string()
        });
        assert_eq!(output, "");
        assert!(overflowed);

        // A four-byte code point does not fit a three-byte budget at all.
        let (output, overflowed) = with_limit(3, || {
            let mut output = CappedString::new();
            output.push('\u{1f600}');
            output.into_string()
        });
        assert_eq!(output, "");
        assert!(overflowed);

        let (output, overflowed, used) = with_limit_usage(4, || {
            let mut output = CappedString::new();
            output.push('\u{1f600}');
            output.into_string()
        });
        assert_eq!(output, "\u{1f600}");
        assert!(!overflowed);
        assert_eq!(used, 4);
    }

    #[test]
    fn capped_vec_writes_are_all_or_nothing_and_leave_the_budget_usable() {
        let (bytes, overflowed) = with_limit(5, || {
            let mut output = CappedVec::new();
            // Six bytes into five: the whole slice is refused, not a prefix.
            output.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
            assert!(output.is_empty());
            // The refusal spent nothing, so the budget still admits writes.
            output.extend([7, 8]);
            output.push(9);
            assert_eq!(output.len(), 3);
            assert_eq!(&output[..], &[7u8, 8, 9][..]);
            output.into_vec()
        });
        assert_eq!(bytes, vec![7, 8, 9]);
        assert!(overflowed);

        let (bytes, overflowed, used) =
            with_limit_usage(3, || CappedVec::from_slice(&[1, 2, 3]).into_vec());
        assert_eq!(bytes, vec![1, 2, 3]);
        assert!(!overflowed);
        assert_eq!(used, 3);

        let (bytes, overflowed) = with_limit(2, || CappedVec::from_slice(&[1, 2, 3]).into_vec());
        assert!(bytes.is_empty());
        assert!(overflowed);
    }

    #[test]
    fn a_floor_reserves_a_trailer_lane_without_reporting_overflow() {
        let (_, overflowed, used) = with_limit_usage(10, || {
            assert!(set_active_floor(6));
            // Five bytes fit the remaining ten but would eat into the six
            // reserved for the trailer, so the reservation is refused. That
            // refusal is a lane boundary, not a budget overflow.
            assert!(!reserve_active(5));
            assert_eq!(active_remaining(), Some(10));
            assert!(reserve_active(4));
            assert_eq!(active_remaining(), Some(6));
            assert!(!reserve_active(1));

            clear_active_floor();
            assert!(reserve_active(6));
            assert_eq!(active_remaining(), Some(0));
        });
        assert!(!overflowed);
        assert_eq!(used, 10);

        // A floor larger than what remains is refused and leaves the previous
        // floor in place, so the caller cannot silently arm an unsatisfiable
        // reservation.
        let (_, overflowed) = with_limit(10, || {
            assert!(!set_active_floor(11));
            assert!(reserve_active(10));
        });
        assert!(!overflowed);
    }

    #[test]
    fn preserving_reservations_check_a_trailer_without_arming_the_floor() {
        let (_, overflowed) = with_limit(7, || {
            // Three bytes plus a five-byte trailer exceed seven, so the write
            // is refused and nothing is spent.
            assert!(!reserve_active_preserving(3, 5));
            assert_eq!(active_remaining(), Some(7));
            assert!(reserve_active_preserving(2, 5));
            assert_eq!(active_remaining(), Some(5));
            // The declared trailer was a per-call check, not a persistent
            // floor: an ordinary reservation may still spend the remainder.
            assert!(reserve_active(5));
            assert_eq!(active_remaining(), Some(0));
        });
        assert!(!overflowed);
    }

    #[test]
    fn required_reservations_admit_exact_bytes_and_refuse_one_short() {
        let (admitted, overflowed, used) = with_limit_usage(4, || reserve_active_required(4));
        assert!(admitted);
        assert!(!overflowed);
        assert_eq!(used, 4);

        let (admitted, overflowed, used) = with_limit_usage(3, || reserve_active_required(4));
        assert!(!admitted);
        assert!(overflowed);
        assert_eq!(used, 0);
        assert!(reserve_active_required(usize::MAX));
    }

    #[test]
    fn required_floor_refusal_stays_failed_after_the_trailer_is_written() {
        let (_, overflowed, used) = with_limit_usage(10, || {
            assert!(set_active_floor(6));
            assert!(reserve_active_required(4));
            assert_eq!(active_remaining(), Some(6));
            assert!(!reserve_active_required(1));
            assert_eq!(active_remaining(), Some(6));
            clear_active_floor();
            assert!(reserve_active(6));
        });
        assert!(overflowed);
        assert_eq!(used, 10);
    }

    #[test]
    fn reservations_outside_any_budget_always_succeed() {
        assert_eq!(active_remaining(), None);
        assert_eq!(active_limit(), None);
        assert!(reserve_active(usize::MAX));
        assert!(reserve_active_preserving(usize::MAX, usize::MAX));
        assert!(set_active_floor(usize::MAX));
        clear_active_floor();
        assert_eq!(budgeted_clone("unbounded"), "unbounded");
    }

    #[test]
    fn a_nested_limit_is_clamped_to_what_the_parent_has_left() {
        let (inner, overflowed) = with_limit(5, || {
            let mut output = CappedString::new();
            output.push_str("ab");
            // The child asks for a hundred bytes but may not exceed the three
            // its parent still holds.
            with_limit(100, || (active_limit(), active_remaining())).0
        });
        assert_eq!(inner, (Some(3), Some(3)));
        assert!(!overflowed);

        // The clamp is real, not merely reported: the child cannot emit more
        // than the parent's remainder, and its refusal is reported to the
        // child's own caller without spending parent bytes.
        let ((child, child_overflowed), overflowed, used) = with_limit_usage(5, || {
            let mut parent = CappedString::new();
            parent.push_str("ab");
            with_limit(100, || {
                let mut output = CappedString::new();
                output.push_str("cdef");
                output.into_string()
            })
        });
        assert_eq!(child, "");
        assert!(child_overflowed);
        assert!(!overflowed);
        assert_eq!(used, 2);
    }

    #[test]
    fn a_child_that_would_consume_the_parents_floor_fails_the_parent_closed() {
        let (_, overflowed) = with_limit(10, || {
            assert!(set_active_floor(8));
            let (_, child_overflowed) = with_limit(4, || {
                let mut output = CappedString::new();
                output.push_str("abcd");
            });
            // The child stayed inside its own limit, so it reports no
            // overflow; the parent debits the child on scope exit, discovers
            // the bytes would eat its reserved trailer, and fails closed.
            assert!(!child_overflowed);
        });
        assert!(overflowed);
    }

    #[test]
    fn a_child_that_breaches_the_parents_floor_is_still_charged_to_the_parent() {
        // Failing closed is only half the accounting. The child has already
        // emitted its bytes by the time the parent debits them, so a refused
        // debit cannot un-spend them: the parent must lose them as well as
        // overflow, or `consumed` undercounts and `active_remaining` overstates
        // what a caller may still write.
        let (_, overflowed, used) = with_limit_usage(10, || {
            assert!(set_active_floor(8));
            let (emitted, child_overflowed, child_used) = with_limit_usage(4, || {
                let mut output = CappedString::new();
                output.push_str("abcd");
                output.into_string()
            });
            assert_eq!(emitted, "abcd");
            assert!(!child_overflowed);
            assert_eq!(child_used, 4);
            assert_eq!(active_remaining(), Some(6));
        });
        assert!(overflowed);
        assert_eq!(used, 4);

        // The debited remainder is real rather than a bookkeeping entry: once
        // the trailer lane is released the parent may spend exactly the six
        // bytes it has left and not one more.
        let (_, overflowed, used) = with_limit_usage(10, || {
            assert!(set_active_floor(8));
            let (_, child_overflowed) = with_limit(4, || {
                let mut output = CappedString::new();
                output.push_str("abcd");
            });
            assert!(!child_overflowed);
            clear_active_floor();
            assert!(!reserve_active(7));
            assert!(reserve_active(6));
            assert_eq!(active_remaining(), Some(0));
        });
        assert!(overflowed);
        assert_eq!(used, 10);
    }

    #[test]
    fn identical_input_and_budget_produce_identical_output_after_an_overflow() {
        fn render(limit: usize) -> (String, bool) {
            with_limit(limit, || {
                let mut output = CappedString::new();
                output.push_str(&budgeted_format(format_args!("{}-{}", "café", 42)));
                output.push('!');
                output.into_string()
            })
        }

        let first = render(20);
        let (partial, flagged) = render(3);
        assert!(flagged);
        assert!(partial.len() <= 3, "{partial:?} exceeded its budget");
        // A prior overflow must not leave thread-local budget state behind.
        assert_eq!(active_remaining(), None);
        let second = render(20);
        assert_eq!(first.0.as_bytes(), second.0.as_bytes());
        assert_eq!(first.1, second.1);
        assert!(!first.1);
    }

    #[test]
    fn formatting_and_cloning_charge_exact_byte_lengths() {
        // `café-42` is eight bytes: the accented byte counts, and the exact
        // budget succeeds while one byte less refuses the whole string.
        let (formatted, overflowed, used) =
            with_limit_usage(8, || budgeted_format(format_args!("{}-{}", "café", 42)));
        assert_eq!(formatted, "café-42");
        assert!(!overflowed);
        assert_eq!(used, 8);

        let (formatted, overflowed) =
            with_limit(7, || budgeted_format(format_args!("{}-{}", "café", 42)));
        assert_eq!(formatted, "");
        assert!(overflowed);

        let (cloned, overflowed, used) = with_limit_usage(3, || budgeted_clone("abc"));
        assert_eq!(cloned, "abc");
        assert!(!overflowed);
        assert_eq!(used, 3);

        let (cloned, overflowed) = with_limit(2, || budgeted_clone("abc"));
        assert_eq!(cloned, "");
        assert!(overflowed);
    }

    #[test]
    fn joins_charge_one_separator_fewer_than_their_elements() {
        let (joined, overflowed, used) =
            with_limit_usage(0, || budgeted_join(Vec::<String>::new(), ",,,,"));
        assert_eq!(joined, "");
        assert!(!overflowed);
        assert_eq!(used, 0);

        // A single element pays for no separator at all.
        let (joined, overflowed, used) =
            with_limit_usage(3, || budgeted_join(["abc".to_owned()], ",,,,"));
        assert_eq!(joined, "abc");
        assert!(!overflowed);
        assert_eq!(used, 3);

        let (joined, overflowed, used) = with_limit_usage(4, || ["a", "b"].budgeted_join("--"));
        assert_eq!(joined, "a--b");
        assert!(!overflowed);
        assert_eq!(used, 4);

        let (joined, overflowed) = with_limit(3, || ["a", "b"].budgeted_join("--"));
        assert_eq!(joined, "");
        assert!(overflowed);
    }

    #[test]
    fn a_stateful_formatter_runs_once_and_cannot_return_uncharged_bytes() {
        let value = Changing::new("x", "0123456789");
        let (text, overflowed, used) =
            with_limit_usage(1, || budgeted_format(format_args!("{value}")));
        assert_eq!(text, "x");
        assert!(!overflowed);
        assert_eq!(used, 1);
        assert_eq!(value.calls.get(), 1);

        // Ten bytes on the first and only invocation are refused under the
        // same one-byte limit.
        let value = Changing::new("0123456789", "x");
        let (text, overflowed, used) =
            with_limit_usage(1, || budgeted_format(format_args!("{value}")));
        assert_eq!(text, "");
        assert!(overflowed);
        assert_eq!(used, 0);
        assert_eq!(value.calls.get(), 1);
    }

    #[test]
    fn formatting_at_the_cap_succeeds_and_one_byte_over_fails_closed() {
        let (text, overflowed, used) = with_limit_usage(3, || {
            budgeted_format(format_args!("{}{}", piece("ab"), piece("c")))
        });
        assert_eq!(text, "abc");
        assert!(!overflowed);
        assert_eq!(used, 3);

        // Cap plus one: the first append fits and stays charged, the second
        // is refused, formatting stops and no partial text is returned.
        let later = Changing::new("never", "never");
        let (text, overflowed, used) = with_limit_usage(2, || {
            budgeted_format(format_args!("{}{}{}", piece("ab"), piece("c"), later))
        });
        assert_eq!(text, "");
        assert!(overflowed);
        assert_eq!(used, 2);
        assert_eq!(
            later.calls.get(),
            0,
            "a refused append must stop formatting"
        );
    }

    #[test]
    fn empty_formatting_spends_nothing_even_under_a_zero_budget() {
        let (text, overflowed, used) = with_limit_usage(0, || budgeted_format(format_args!("")));
        assert_eq!(text, "");
        assert!(!overflowed);
        assert_eq!(used, 0);

        let (text, overflowed, used) = with_limit_usage(0, || {
            budgeted_format(format_args!("{}{}", piece(""), piece("")))
        });
        assert_eq!(text, "");
        assert!(!overflowed);
        assert_eq!(used, 0);
    }

    #[test]
    fn multibyte_formatting_charges_bytes_and_never_splits_a_code_point() {
        let (text, overflowed, used) =
            with_limit_usage(5, || budgeted_format(format_args!("{}{}", 'é', '€')));
        assert_eq!(text, "é€");
        assert!(!overflowed);
        assert_eq!(used, 5);

        // `é` (two bytes) fits a four-byte budget, `€` (three bytes) does not
        // fit the two that remain: it is refused whole and nothing returned.
        let (text, overflowed, used) =
            with_limit_usage(4, || budgeted_format(format_args!("{}{}", 'é', '€')));
        assert_eq!(text, "");
        assert!(overflowed);
        assert_eq!(used, 2);
    }

    #[test]
    fn a_formatter_error_after_a_partial_write_is_never_a_success() {
        let (text, overflowed, used) = with_limit_usage(10, || {
            budgeted_format(format_args!("{}{}", piece("<"), PartialThenError("ab")))
        });
        assert_eq!(text, "");
        assert!(overflowed, "a formatter error must fail the budget closed");
        assert_eq!(used, 3, "bytes already appended stay charged");

        // Outside any budget there is no flag to fail closed, so the error
        // panics as `std::format!` does instead of returning partial text.
        let result = catch_unwind(|| budgeted_format(format_args!("{}", PartialThenError("ab"))));
        assert!(result.is_err());
        assert_eq!(active_remaining(), None);
    }

    #[test]
    fn nested_formatting_failures_stay_in_the_child_and_debit_the_parent() {
        let ((text, child_overflowed, child_used), parent_overflowed, parent_used) =
            with_limit_usage(10, || {
                with_limit_usage(3, || {
                    budgeted_format(format_args!("{}{}", piece("ab"), piece("cd")))
                })
            });
        assert_eq!(text, "");
        assert!(child_overflowed);
        assert_eq!(child_used, 2);
        assert!(!parent_overflowed);
        assert_eq!(parent_used, 2);

        let ((text, child_overflowed), parent_overflowed, parent_used) =
            with_limit_usage(10, || {
                with_limit(10, || {
                    budgeted_format(format_args!("{}", PartialThenError("a")))
                })
            });
        assert_eq!(text, "");
        assert!(child_overflowed);
        assert!(!parent_overflowed);
        assert_eq!(parent_used, 1);
    }

    #[test]
    fn formatting_into_a_reserved_floor_is_a_lane_refusal_not_an_overflow() {
        let (_, overflowed, used) = with_limit_usage(10, || {
            assert!(set_active_floor(6));
            // `abc` fits above the six-byte trailer lane; `de` would eat into
            // it. The append is refused without an overflow, the charged
            // prefix is kept, and the lane itself is untouched.
            let text = budgeted_format(format_args!("{}{}", piece("abc"), piece("de")));
            assert_eq!(text, "");
            assert_eq!(active_remaining(), Some(7));
            clear_active_floor();
        });
        assert!(!overflowed);
        assert_eq!(used, 3);
    }
}

#[cfg(test)]
mod refusal_tests;

#[cfg(test)]
mod resolution_stage_tests;

#[cfg(any(
    test,
    all(
        unix,
        any(
            target_os = "linux",
            target_os = "android",
            target_vendor = "apple",
            target_os = "redox"
        )
    )
))]
mod source_owner_scope;
#[cfg(any(
    test,
    all(
        unix,
        any(
            target_os = "linux",
            target_os = "android",
            target_vendor = "apple",
            target_os = "redox"
        )
    )
))]
pub(crate) use source_owner_scope::source_owner_scope;

#[cfg(test)]
mod canonical_stage_tests;
#[cfg(test)]
pub(crate) use canonical_stage_tests::{
    census_before, census_original_before, census_source_before,
};

#[cfg(test)]
mod loan_inner_stage_tests;

mod checked_string;
mod fragments;
pub(crate) use checked_string::CheckedCappedString;

pub(crate) mod invocation_binding;
#[cfg(test)]
mod cache_eligibility_tests {
    use super::*;
    use crate::test_allocation_observer::measure;

    #[test]
    fn read_only_fit_matches_every_actual_required_frontier_without_allocating() {
        assert!(active_remaining().is_none());
        for length in [0, 1, usize::MAX] {
            assert!(active_required_fits(length));
        }
        for limit in [0, 1, 16, 64, 129] {
            for floor in [0, 1, 7, 16, 64, 129] {
                if floor > limit {
                    continue;
                }
                for length in [0, 1, 7, 16, 63, 64, 65, 128, 129, 130, usize::MAX] {
                    let ((admitted, observed), refused, used, receipt) =
                        with_limit_usage_refusal(limit, || {
                            assert!(set_active_floor(floor));
                            let before = active_remaining();
                            let (fits, observed) = measure(|| active_required_fits(length));
                            assert_eq!(active_remaining(), before);
                            assert!(!active_refused(), "a prediction cannot select a refusal");
                            let admitted = reserve_active_required(length);
                            assert_eq!(fits, admitted);
                            (admitted, observed)
                        });
                    assert!(!observed.invalid);
                    assert_eq!(
                        (
                            observed.allocations,
                            observed.reallocations,
                            observed.allocated,
                            observed.freed,
                            observed.live
                        ),
                        (0, 0, 0, 0, 0)
                    );
                    assert_eq!(refused, !admitted);
                    assert_eq!(used, if admitted { length } else { 0 });
                    assert_eq!(receipt.is_some(), !admitted);
                    if let Some(receipt) = receipt {
                        assert_eq!(
                            (receipt.requested, receipt.remaining, receipt.floor),
                            (length, limit, floor)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fit_uses_the_current_nested_ledger_and_cannot_clear_sticky_refusal() {
        let ((), refused, used, receipt) = with_limit_usage_refusal(64, || {
            assert!(set_active_floor(8));
            assert!(reserve_active_required(16));
            let ((), child_refused, child_used, child_receipt) =
                with_limit_usage_refusal(128, || {
                    assert!(active_required_fits(48));
                    assert!(set_active_floor(4));
                    assert!(active_required_fits(44));
                    assert!(!active_required_fits(45));
                    assert!(reserve_active_required(12));
                });
            assert!(!child_refused && child_receipt.is_none());
            assert_eq!(child_used, 12);
            assert_eq!(active_remaining(), Some(36));
            assert!(active_required_fits(28));
            assert!(!active_required_fits(29));
            assert!(!reserve_active_required(37));
            for length in [0, 1, usize::MAX] {
                assert!(!active_required_fits(length));
            }
        });
        assert!(refused);
        assert_eq!(used, 28);
        let receipt = receipt.unwrap();
        assert_eq!(
            (receipt.requested, receipt.remaining, receipt.floor),
            (37, 36, 8)
        );
    }
}

/// Keep the original clone's text debit and refusal/floor selection while
/// borrowing its immutable input instead of allocating a temporary String.
/// The caller must hold that input through the returned view. This grants no
/// heap backing or authority and retains the original clone tariff unchanged.
pub(crate) fn borrowed_clone_view(value: &str) -> &str {
    let budget = active();
    if !reserve(budget.as_deref(), value.len()) {
        return "";
    }
    value
}

// Same input, budget owner, reserve receiver and bool as budgeted_clone. Its
// old String result slot covers this replacement borrowed-text result; no
// unused bytes are credited and no heap-carrier allowance is borrowed.
const _: () = {
    assert!(std::mem::size_of::<&str>() <= std::mem::size_of::<String>());
    assert!(std::mem::align_of::<&str>() <= std::mem::align_of::<String>());
};
