//! The ordinary directory is a separate current-tree proof, not HelperBindings.
mod numeric;
use super::*;
use crate::cleanup_plan::renewal_profile::ordinary::{
    Admission, Directory, Family, RecordPresence, Refusal, Scratch,
};
use crate::hir::ExpressionId;
/// Construction-phase ordinary directory work, separate from the 1,000,000-unit
/// helper lookup account. The directories traverse every member body, so a
/// shared helper remainder refused the 72-member `std.pattern` linked test
/// program, which needs 1,232,430 units; replay rebuilds the same directories
/// under its own program-wide work ledger. The traversal is linear, so a
/// longer program adds units for each byte of its bodies (#2981).
const ORDINARY_DIRECTORY_WORK: usize = 4_000_000;
pub(super) const WORK_PER_BYTE: usize = 64;
/// Finalizers the exits of all constructed plans may list together. A function
/// of n owned temporaries with an exit after each lists about n * n / 2, at
/// some 150 bytes, before any later check could refuse it.
const FINALIZERS: usize = 2_000_000;
const FINALIZERS_PER_BYTE: usize = 16;
impl<'a> ModuleIndex<'a> {
    pub(crate) fn new(program: &'a ResolvedProgram) -> Result<Self, Diagnostic> {
        let mut index = Self::new_helpers(program)?;
        // Ordinary collection and every later ordinary query debit their own
        // phase allowance, not the helper census remainder.
        index
            .lookup_work
            .set(crate::cleanup_plan::work_limit::allowance(
                program,
                ORDINARY_DIRECTORY_WORK,
                WORK_PER_BYTE,
            ));
        let finalizers =
            crate::cleanup_plan::work_limit::allowance(program, FINALIZERS, FINALIZERS_PER_BYTE);
        // Only function bodies of more than 250 MB together reach the ceiling.
        index
            .finalizers
            .set(u32::try_from(finalizers).unwrap_or(u32::MAX));
        let remaining = &index.lookup_work;
        let failed = &index.ordinary_failed;
        let mut work = |units| Self::ordinary_units(remaining, failed, units);
        index.ordinary = index.collect_ordinary(program, None, &mut work)?;
        index.ordinary_positions = numeric::positions(&index.ordinary, &mut work)?;
        Ok(index)
    }
    pub(crate) fn pay_finalizers(&self, count: usize) -> bool {
        let left = u32::try_from(count)
            .ok()
            .and_then(|count| self.finalizers.get().checked_sub(count));
        self.finalizers.set(left.unwrap_or(0));
        self.finalizers_overrun
            .set(self.finalizers_overrun.get() || left.is_none());
        left.is_some()
    }
    pub(crate) fn counts_finalizers(&self) -> bool {
        self.counting.get()
    }
    /// Runs construction that keeps no plan, to learn whether the finalizers of
    /// the program fit before any are held. Every allowance is restored, so the
    /// construction that follows decides exactly as it would alone.
    pub(crate) fn finalizers_fit(&self, count: impl FnOnce()) -> bool {
        let work = self.lookup_work.get();
        let failed = self.ordinary_failed.get();
        let finalizers = self.finalizers.get();
        self.counting.set(true);
        self.finalizers_overrun.set(false);
        count();
        self.counting.set(false);
        self.lookup_work.set(work);
        self.ordinary_failed.set(failed);
        self.finalizers.set(finalizers);
        !self.finalizers_overrun.replace(false)
    }
    /// Replay independently rebuilds demanded ordinary directories while its
    /// caller debits the existing replay ledger. Helper discovery is unchanged.
    pub(crate) fn new_with_ordinary_work(
        program: &'a ResolvedProgram,
        demanded: Option<&ResolvedFunction>,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Self, Diagnostic> {
        let mut index = Self::new_helpers(program)?;
        index.ordinary = index.collect_ordinary(program, demanded, work)?;
        index.ordinary_positions = numeric::positions(&index.ordinary, work)?;
        Ok(index)
    }
    fn ordinary_units(
        remaining: &std::cell::Cell<usize>,
        failed: &std::cell::Cell<bool>,
        units: usize,
    ) -> bool {
        if failed.get() {
            return false;
        }
        match remaining.get().checked_sub(units) {
            Some(left) => {
                remaining.set(left);
                true
            }
            None => {
                failed.set(true);
                false
            }
        }
    }
    fn collect_ordinary(
        &self,
        program: &'a ResolvedProgram,
        demanded: Option<&ResolvedFunction>,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Vec<Directory<'a>>, Diagnostic> {
        // Declare the borrowed inventory before Admission so its backing
        // remains alive until after the last borrowing receiver is dropped.
        #[allow(clippy::needless_late_init)]
        let probes;
        let mut reserve = crate::bounded_output::reserve_active_required;
        let mut admission = Admission::new(work, &mut reserve);
        probes =
            crate::hir::renewal_probes::phase::Probes::new(&program.declarations, &mut admission)
                .map_err(|_| resolved::census_error())?;
        admission.probes = Some(&probes);
        admission
            .reserve(RecordPresence::caller_controls())
            .map_err(|_| resolved::census_error())?;
        let record_presence = RecordPresence::new(&program.declarations, &mut admission)
            .map_err(|_| resolved::census_error())?;
        if self.sites.is_empty() {
            admission
                .reserve(std::mem::size_of::<Self>())
                .map_err(|_| resolved::census_error())?;
        }
        let mut directories = Scratch::new(&mut admission).map_err(|_| resolved::census_error())?;
        for member in crate::cleanup_plan::renewal_profile::ordinary::current_members(program) {
            let function = member.function();
            admission.units(1).map_err(|_| resolved::census_error())?;
            if demanded.is_some_and(|demanded| !std::ptr::eq(function, demanded)) {
                continue;
            }
            admission
                .reserve(RecordPresence::direct_caller_controls())
                .map_err(|_| resolved::census_error())?;
            let directory =
                Directory::collect_current_shared(member, self, &record_presence, &mut admission)
                    .map_err(|_| resolved::census_error())?;
            directories
                .push(directory, &mut admission)
                .map_err(|_| resolved::census_error())?;
        }
        let directories = directories.into_vec();
        if demanded.is_some() && directories.len() != 1 {
            return Err(resolved::census_error());
        }
        Ok(directories)
    }
    fn ordinary_directory(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        admission: &mut Admission<'_>,
    ) -> Result<&Directory<'a>, Refusal> {
        admission.reserve(0)?;
        admission.units(1)?;
        if !self.matches_program(program) {
            return admission.refuse(Refusal::Subject);
        }
        let key = function as *const _ as usize;
        // Pointer ranks never change acceptance work: pay a fixed upper path.
        let probes = if self.ordinary_positions.is_empty() {
            0
        } else {
            usize::BITS as usize - self.ordinary_positions.len().leading_zeros() as usize
        };
        admission.units(probes)?;
        let (mut begin, mut end) = (0, self.ordinary_positions.len());
        while begin < end {
            let middle = begin + (end - begin) / 2;
            match self.ordinary_positions[middle].0.cmp(&key) {
                std::cmp::Ordering::Less => begin = middle + 1,
                std::cmp::Ordering::Greater => end = middle,
                std::cmp::Ordering::Equal => {
                    return Ok(&self.ordinary[self.ordinary_positions[middle].1])
                }
            }
        }
        admission.refuse(Refusal::Subject)
    }
    pub(crate) fn ordinary_at_with_work(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        at: &ExpressionId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Result<Option<(&'a ResolvedBinding, u8)>, Refusal> {
        let mut reserve = crate::bounded_output::reserve_active_required;
        let mut admission = Admission::new(work, &mut reserve);
        let result = (|| {
            if self.ordinary_failed.get() {
                return admission.refuse(Refusal::Work);
            }
            self.ordinary_directory(program, function, &mut admission)?
                .receive(program, function, at, &mut admission)
        })();
        if result.is_err() {
            self.ordinary_failed.set(true);
        }
        result
    }
    pub(crate) fn ordinary_has_with_work(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        family: Family,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Result<bool, Refusal> {
        let mut reserve = crate::bounded_output::reserve_active_required;
        let mut admission = Admission::new(work, &mut reserve);
        let result = (|| {
            if self.ordinary_failed.get() {
                return admission.refuse(Refusal::Work);
            }
            self.ordinary_directory(program, function, &mut admission)?
                .has_family(family, &mut admission)
        })();
        if result.is_err() {
            self.ordinary_failed.set(true);
        }
        result
    }
    pub(crate) fn ordinary_at(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        at: &ExpressionId,
    ) -> Option<(&'a ResolvedBinding, u8)> {
        self.ordinary_at_with_work(program, function, at, &mut |units| {
            Self::ordinary_units(&self.lookup_work, &self.ordinary_failed, units)
        })
        .ok()
        .flatten()
    }
    pub(crate) fn ordinary_has(
        &self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        family: Family,
    ) -> bool {
        self.ordinary_has_with_work(program, function, family, &mut |units| {
            Self::ordinary_units(&self.lookup_work, &self.ordinary_failed, units)
        })
        .unwrap_or(false)
    }
    pub(crate) fn ordinary_complete(&self) -> Result<(), Diagnostic> {
        if self.ordinary_failed.get() {
            Err(resolved::census_error())
        } else {
            Ok(())
        }
    }
}
