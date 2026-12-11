//! A neutral prefix has no observation, owned source or continuation to move.
//! Keep the old validation/query owner and work, but never construct the general
//! emitter's temporary Observations, Failure/Emission or swap receivers.
use super::*;

// Inspect cardinality before buying either full field-selection bank.
pub(in crate::cleanup_plan::replay) const CARDINALITY: usize = 2
    * size_of::<&Vec<ExprSkeletonPath>>()
    + 4 * size_of::<&[ExprSkeletonPath]>()
    + 6 * size_of::<usize>()
    + 8 * size_of::<bool>()
    + PAYMENT;
// This bank owns the singleton field/Option/continuation inspection.
pub(in crate::cleanup_plan::replay) const SELECT: usize = 4 * size_of::<&Vec<ExprSkeletonPath>>()
    + 4 * size_of::<&[ExprSkeletonPath]>()
    + 4 * size_of::<&ExprSkeletonPath>()
    + 4 * size_of::<&Vec<Rc<crate::cleanup_plan::replay::SkeletonObservation>>>()
    + 4 * size_of::<&Option<Rc<ObservationDag>>>()
    + 4 * size_of::<&Option<crate::cleanup_plan::CleanupPlace>>()
    + 4 * size_of::<&lexical_skeleton::Continuation>()
    + size_of::<[usize; 8]>()
    + 32 * size_of::<bool>()
    + PAYMENT;
// All work/clone calls retain their original implementation and payment. This
// bank pays only the new lexical output loans/owners and complete errors. It
// does not discount any bank whose helper remains on this branch.
pub(in crate::cleanup_plan::replay) const OUTPUT: usize = 2 * size_of::<Vec<ExprSkeletonPath>>()
    + 2 * size_of::<Result<Vec<ExprSkeletonPath>, Diagnostic>>()
    + 4 * size_of::<&mut Vec<ExprSkeletonPath>>()
    + 12 * size_of::<&[ExprSkeletonPath]>()
    + 4 * size_of::<&Option<Rc<ObservationDag>>>()
    + 4 * size_of::<&mut ExprSkeletonPath>()
    + 4 * size_of::<&ExprSkeletonPath>()
    + 4 * size_of::<&Rc<ObservationDag>>()
    + 2 * size_of::<Rc<ObservationDag>>()
    + 2 * size_of::<Option<Rc<ObservationDag>>>()
    + 2 * size_of::<Option<crate::cleanup_plan::CleanupPlace>>()
    + 4 * size_of::<&Option<crate::cleanup_plan::CleanupPlace>>()
    + 2 * size_of::<Result<Option<crate::cleanup_plan::CleanupPlace>, Diagnostic>>()
    + 12 * size_of::<&mut SkeletonWork<'static, 'static>>()
    + 12 * size_of::<&str>()
    + 12 * size_of::<usize>()
    + 8 * size_of::<Result<(), Diagnostic>>()
    + 2 * size_of::<ClassifierLedger>()
    + ClassifierLedger::capture_into_controls()
    + ClassifierLedger::current_receiving_controls()
    + 2 * size_of::<Diagnostic>()
    + 2 * size_of::<String>()
    + 2 * size_of::<std::borrow::Cow<'static, str>>()
    + 8 * size_of::<bool>()
    + 3 * PAYMENT;

macro_rules! dispatch {
    ($prefixes:ident, $suffixes:ident, $work:ident) => {{
        use $crate::bounded_output::classifier_string::ClassifierLedger;
        use $crate::cleanup_plan::replay::ordinary_plan_history::completed_fork::emission::{
            self, neutral, validation,
        };
        use $crate::cleanup_plan::replay::skeleton_work::enumerated_prefix as sequence;
        use $crate::cleanup_plan::replay::{lexical_skeleton, note_skeleton_materialization};
        // A test can execute the entire immediate caller by omitting just this
        // new lexical branch. No forwarding emitter frame pads its old invoice.
        #[cfg_attr(not(test), allow(unused_labels))]
        'neutral_dispatch: {
            #[cfg(test)]
            if neutral::before_selected() {
                break 'neutral_dispatch match emission::emit!($prefixes, $suffixes, $work)? {
                    emission::Emission::Complete(paths) => return Ok(paths),
                    emission::Emission::Unsupported(paths) => paths,
                };
            }
            $work.budget.reserve_bytes(
                $work.function,
                neutral::CARDINALITY,
                "neutral HIR prefix cardinality receivers",
            )?;
            if $prefixes.len() != 1 || $suffixes.is_empty() {
                break 'neutral_dispatch match emission::emit!($prefixes, $suffixes, $work)? {
                    emission::Emission::Complete(paths) => return Ok(paths),
                    emission::Emission::Unsupported(paths) => paths,
                };
            }
            if $suffixes.len() != 1 {
                break 'neutral_dispatch neutral::multiple!($prefixes, $suffixes, $work);
            }
            $work.budget.reserve_bytes(
                $work.function,
                neutral::SELECT,
                "neutral HIR prefix selector receivers",
            )?;
            let eligible = {
                let prefix = &$prefixes[0];
                let suffix = &$suffixes[0];
                !prefix.failed
                    && !prefix.residual
                    && prefix.observations.prefix.is_none()
                    && prefix.observations.items.is_empty()
                    && prefix.owned_source.is_none()
                    && matches!(&prefix.continuation, lexical_skeleton::Continuation::Normal)
                    && suffix.observations.items.is_empty()
                    && suffix.owned_source.is_none()
                    && matches!(&suffix.continuation, lexical_skeleton::Continuation::Normal)
            };
            if eligible {
                $work.budget.reserve_bytes(
                    $work.function,
                    neutral::OUTPUT + sequence::SHARE_CONTROLS,
                    "neutral HIR prefix output and renewal receivers",
                )?;
                let suffix = &$suffixes[0];
                let mut ledger = ClassifierLedger::empty_receiving();
                ledger.capture_current_into();
                // Keep the entire original renewal scan, including early false.
                // Unsupported inputs go directly to the caller's original fallback;
                // repeating the old emitter here would duplicate the work scan.
                if sequence::without_renewal($work)? {
                    $work.budget.reserve_bytes(
                        $work.function,
                        validation::CALL,
                        "complete HIR validation scope receivers",
                    )?;
                    if validation::inputs(&$prefixes, $suffixes, $work)? {
                        $work.charge(1, "skeleton prefix clone")?;
                        if !ledger.current() {
                            return Err($crate::diagnostic::Diagnostic::io(
                                "SPX-H006",
                                String::new(),
                            ));
                        }
                        note_skeleton_materialization();
                        $work.charge(1, "skeleton suffix clone")?;
                        note_skeleton_materialization();
                        // The original clone_owned call (including its zero-byte
                        // reservation and materialization) remains executable.
                        let owned_source = $work.clone_owned(
                            &suffix.owned_source,
                            "sequenced skeleton owned-source clone",
                        )?;
                        $work.charge(1, "sequenced skeleton path")?;
                        note_skeleton_materialization();
                        let mut paths = $prefixes;
                        let path = &mut paths[0];
                        path.observations.prefix = suffix.observations.prefix.clone();
                        path.owned_source = owned_source;
                        path.failed = suffix.failed;
                        path.residual = suffix.residual;
                        return Ok(paths);
                    }
                }
                $prefixes
            } else {
                match emission::emit!($prefixes, $suffixes, $work)? {
                    emission::Emission::Complete(paths) => return Ok(paths),
                    emission::Emission::Unsupported(paths) => paths,
                }
            }
        }
    }};
}
pub(in crate::cleanup_plan::replay) use dispatch;

// The dispatch already proves one prefix and more than one suffix before
// entering this branch. Charge the prefix index and scan condition here.
pub(in crate::cleanup_plan::replay) const MANY_SELECT: usize = 2
    * size_of::<&Vec<ExprSkeletonPath>>()
    + 4 * size_of::<&[ExprSkeletonPath]>()
    + 4 * size_of::<&ExprSkeletonPath>()
    + 4 * size_of::<&Option<Rc<ObservationDag>>>()
    + 4 * size_of::<&Vec<Rc<crate::cleanup_plan::replay::SkeletonObservation>>>()
    + 4 * size_of::<&Option<crate::cleanup_plan::CleanupPlace>>()
    + 4 * size_of::<&lexical_skeleton::Continuation>()
    + 9 * size_of::<usize>()
    + 16 * size_of::<bool>()
    + 2 * PAYMENT;
// The two Option place matches need local discriminants in place of their
// method receivers. The Vec emptiness check still has its original call
// receivers. Keep one conservative Continuation slot for this probe.
pub(in crate::cleanup_plan::replay) const MANY_PROBE: usize = 4 * size_of::<&[ExprSkeletonPath]>()
    + 2 * size_of::<&ExprSkeletonPath>()
    + 2 * size_of::<&Vec<Rc<crate::cleanup_plan::replay::SkeletonObservation>>>()
    + size_of::<&lexical_skeleton::Continuation>()
    + 10 * size_of::<usize>()
    + 2 * size_of::<isize>()
    + 12 * size_of::<bool>()
    + PAYMENT;
// Renew the singleton's per-output roles, plus the multi-output publication
// and cursor roles. The setup separately owns the persistent ledger and Vec.
pub(in crate::cleanup_plan::replay) const MANY_OUTPUT: usize = OUTPUT
    // The setup has already acquired these owners. No new ledger capture,
    // output Vec initialization, or terminal result is formed for each item.
    - 2 * size_of::<ClassifierLedger>()
    - ClassifierLedger::capture_into_controls()
    - 2 * size_of::<Vec<ExprSkeletonPath>>()
    - 2 * size_of::<Result<Vec<ExprSkeletonPath>, Diagnostic>>()
    + 12 * size_of::<usize>()
    + 8 * size_of::<bool>()
    + PAYMENT;
// The first output updates its existing path slot. Only subsequent outputs
// construct a new path and send it to the Vec publication helper.
pub(in crate::cleanup_plan::replay) const MANY_PUSH: usize = 2 * size_of::<Observations>()
    + 2 * size_of::<ExprSkeletonPath>()
    + 2 * size_of::<lexical_skeleton::Continuation>()
    + 4 * size_of::<&mut Vec<ExprSkeletonPath>>()
    + 2 * size_of::<Vec<Rc<crate::cleanup_plan::replay::SkeletonObservation>>>()
    + 2 * size_of::<Result<(), Diagnostic>>();

macro_rules! multiple {
    ($prefixes:ident, $suffixes:ident, $work:ident) => {{
        'neutral_multiple: {
            $work.budget.reserve_bytes(
                $work.function,
                neutral::MANY_SELECT,
                "neutral multi-output selector receivers",
            )?;
            let mut eligible = {
                let prefix = &$prefixes[0];
                !prefix.failed
                    && !prefix.residual
                    && prefix.observations.prefix.is_none()
                    && prefix.observations.items.is_empty()
                    && prefix.owned_source.is_none()
                    && matches!(&prefix.continuation, lexical_skeleton::Continuation::Normal)
            };
            let mut index = 0;
            // MANY_SELECT buys the first condition. Each reached member buys
            // the next condition before advancing the same scalar cursor.
            #[allow(
                clippy::redundant_pattern_matching,
                reason = "place matches avoid Option method receivers on the prepaid scan"
            )]
            while eligible && index < $suffixes.len() {
                $work.budget.reserve_bytes(
                    $work.function,
                    neutral::MANY_PROBE,
                    "neutral multi-output metadata receivers",
                )?;
                let suffix = &$suffixes[index];
                eligible = matches!(suffix.observations.prefix, Some(_))
                    && suffix.observations.items.is_empty()
                    && matches!(suffix.owned_source, None)
                    && matches!(suffix.continuation, lexical_skeleton::Continuation::Normal);
                index += 1;
            }
            if !eligible {
                break 'neutral_multiple match emission::emit!($prefixes, $suffixes, $work)? {
                    emission::Emission::Complete(paths) => return Ok(paths),
                    emission::Emission::Unsupported(paths) => paths,
                };
            }
            $work.budget.reserve_bytes(
                $work.function,
                neutral::OUTPUT + sequence::SHARE_CONTROLS,
                "neutral multi-output validation and ledger receivers",
            )?;
            let mut ledger = ClassifierLedger::empty_receiving();
            ledger.capture_current_into();
            if !sequence::without_renewal($work)? {
                break 'neutral_multiple $prefixes;
            }
            $work.budget.reserve_bytes(
                $work.function,
                validation::CALL,
                "complete HIR validation scope receivers",
            )?;
            if !validation::inputs(&$prefixes, $suffixes, $work)? {
                break 'neutral_multiple $prefixes;
            }
            let mut paths = $prefixes;
            let mut index = 0;
            // The setup buys the first condition. Each live publication
            // buys the next condition, including the terminal comparison.
            while index < $suffixes.len() {
                $work.budget.reserve_bytes(
                    $work.function,
                    neutral::MANY_OUTPUT + if index == 0 { 0 } else { neutral::MANY_PUSH },
                    "neutral multi-output publication receivers",
                )?;
                let suffix = &$suffixes[index];
                // The first clone precedes the first ledger check; every later
                // ledger check precedes that output's clone, as in both old
                // emitters. These two predicates use MANY_OUTPUT's scalar/bool
                // bank before formation; no authority-switch callback is added.
                if index == 0 {
                    $work.charge(1, "skeleton prefix clone")?;
                }
                if !ledger.current() {
                    return Err($crate::diagnostic::Diagnostic::io(
                        "SPX-H006",
                        String::new(),
                    ));
                }
                if index != 0 {
                    $work.charge(1, "skeleton prefix clone")?;
                }
                note_skeleton_materialization();
                $work.charge(1, "skeleton suffix clone")?;
                note_skeleton_materialization();
                let owned_source = $work.clone_owned(
                    &suffix.owned_source,
                    "sequenced skeleton owned-source clone",
                )?;
                // Preserve the original profile frontier AFTER cloning and
                // before the path's work/publication, including over-limit input.
                if index >= MAX_REPLAY_PATHS {
                    return Err($work.budget.budget_refusal(
                        $work.function,
                        "complete HIR fork exceeds finite path profile",
                        "",
                    ));
                }
                if index == 0 {
                    $work.charge(1, "sequenced skeleton path")?;
                    note_skeleton_materialization();
                    let path = &mut paths[0];
                    path.observations.prefix = suffix.observations.prefix.clone();
                    path.owned_source = owned_source;
                    path.failed = suffix.failed;
                    path.residual = suffix.residual;
                } else {
                    $work.push_expr_path(
                        &mut paths,
                        ExprSkeletonPath {
                            observations: Observations {
                                prefix: suffix.observations.prefix.clone(),
                                items: Vec::new(),
                            },
                            owned_source,
                            failed: suffix.failed,
                            residual: suffix.residual,
                            continuation: lexical_skeleton::Continuation::Normal,
                        },
                        "sequenced skeleton path",
                    )?;
                }
                index += 1;
            }
            return Ok(paths);
        }
    }};
}
pub(in crate::cleanup_plan::replay) use multiple;

#[cfg(test)]
thread_local! {
    static BEFORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
pub(in crate::cleanup_plan::replay) fn before_selected() -> bool {
    BEFORE.with(|value| value.get())
}
#[cfg(test)]
fn before<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BEFORE.with(|value| value.set(self.0));
        }
    }
    let _restore = Restore(BEFORE.with(|value| value.replace(true)));
    body()
}
#[cfg(test)]
mod tests;
