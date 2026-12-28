//! Backing newly allocated by a selected Clone, rather than logical work units.
//! Arc/Rc identity clones share held bytes; only their new collection slots are
//! charged. Owned strings, type carriers, projections and flat tails allocate.
use super::*;
use std::mem::size_of;

pub(crate) trait ClonePayload {
    /// Conservative for future implementations: only audited payloads opt out.
    const NEEDS_TYPE_CURSOR: bool = true;
    fn clone_payload_bytes(&self) -> Option<usize>;
    /// A constant-time discriminator; future implementations keep the cursor.
    fn clone_needs_type_cursor(&self) -> bool {
        Self::NEEDS_TYPE_CURSOR
    }
    /// Called only after the ordinary builder authenticates a cursor-free clone.
    fn clone_payload_bytes_without_type_cursor(&self) -> Option<usize> {
        self.clone_payload_bytes()
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(
        &self,
        _work: &mut impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        None
    }
}
impl ClonePayload for DeclarationId {
    const NEEDS_TYPE_CURSOR: bool = false;
    fn clone_payload_bytes(&self) -> Option<usize> {
        Some(0)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        work(2).then_some(0)
    }
}
impl ClonePayload for FunctionInstanceId {
    const NEEDS_TYPE_CURSOR: bool = false;
    fn clone_payload_bytes(&self) -> Option<usize> {
        Some(self.as_str().len())
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(1) {
            return None;
        }
        let bytes = self.as_str().len();
        work(bytes).then_some(bytes)
    }
}
macro_rules! shared_or_copy {
    ($($ty:ty),* $(,)?) => { $(impl ClonePayload for $ty {
        const NEEDS_TYPE_CURSOR: bool = false;
        fn clone_payload_bytes(&self) -> Option<usize> { Some(0) }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        work(2).then_some(0)
    }
    })* };
}
shared_or_copy!(
    ExpressionId,
    crate::hir::ValueId,
    StorageId,
    StatusSourceId,
    u32,
    u64,
    usize,
    bool,
    LivenessFlagId,
    BlockId,
    EdgeId
);
impl<T> ClonePayload for std::rc::Rc<T> {
    const NEEDS_TYPE_CURSOR: bool = false;
    fn clone_payload_bytes(&self) -> Option<usize> {
        Some(0)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        work(2).then_some(0)
    }
}
impl<T: ClonePayload> ClonePayload for Option<T> {
    const NEEDS_TYPE_CURSOR: bool = T::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.as_ref()
            .map_or(Some(0), ClonePayload::clone_payload_bytes)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        match self {
            Some(value) => value.clone_payload_bytes_with_work(work),
            None => Some(0),
        }
    }
}
impl<A: ClonePayload, B: ClonePayload> ClonePayload for (A, B) {
    const NEEDS_TYPE_CURSOR: bool = A::NEEDS_TYPE_CURSOR || B::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.0
            .clone_payload_bytes()?
            .checked_add(self.1.clone_payload_bytes()?)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        let first = self.0.clone_payload_bytes_with_work(work)?;
        first.checked_add(self.1.clone_payload_bytes_with_work(work)?)
    }
}
impl<T: ClonePayload> ClonePayload for Vec<T> {
    const NEEDS_TYPE_CURSOR: bool = T::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.iter()
            .try_fold(self.len().checked_mul(size_of::<T>())?, |total, value| {
                total.checked_add(value.clone_payload_bytes()?)
            })
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        let mut total = self.len().checked_mul(size_of::<T>())?;
        for value in self {
            total = total.checked_add(value.clone_payload_bytes_with_work(work)?)?;
        }
        Some(total)
    }
}
impl ClonePayload for CleanupPlace {
    const NEEDS_TYPE_CURSOR: bool = <Vec<DeclarationId>>::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.projections.clone_payload_bytes()
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        self.projections.clone_payload_bytes_with_work(work)
    }
}
impl ClonePayload for crate::hir::FunctionExecutionId {
    const NEEDS_TYPE_CURSOR: bool =
        FunctionInstanceId::NEEDS_TYPE_CURSOR || DeclarationId::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        match self {
            Self::Monomorphic(id) => id.clone_payload_bytes(),
            Self::Generic(id) => id.clone_payload_bytes(),
        }
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        match self {
            Self::Monomorphic(id) => id.clone_payload_bytes_with_work(work),
            Self::Generic(id) => id.clone_payload_bytes_with_work(work),
        }
    }
}
impl ClonePayload for crate::hir::ControlTarget {
    const NEEDS_TYPE_CURSOR: bool = crate::hir::FunctionExecutionId::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        match self {
            Self::Function(owner) | Self::Loop { owner, .. } => owner.clone_payload_bytes(),
        }
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        match self {
            Self::Function(owner) | Self::Loop { owner, .. } => {
                owner.clone_payload_bytes_with_work(work)
            }
        }
    }
}
impl ClonePayload for ResolvedType {
    fn clone_needs_type_cursor(&self) -> bool {
        !matches!(
            self,
            Self::Never
                | Self::Unit
                | Self::I64
                | Self::I32
                | Self::U32
                | Self::Char
                | Self::U8
                | Self::Usize
                | Self::ArrayU8(_)
                | Self::F32
                | Self::F64
                | Self::Bool
                | Self::String
                | Self::Bytes
                | Self::Str
                | Self::SliceU8
                | Self::StringMap
                | Self::OnceFunction
                | Self::OnceFunctionI64
                | Self::OnceFunctionI64Pair
                | Self::MutFunctionI64
                | Self::TypeParameter { .. }
        )
    }
    fn clone_payload_bytes_without_type_cursor(&self) -> Option<usize> {
        (!self.clone_needs_type_cursor()).then_some(0)
    }
    fn clone_payload_bytes(&self) -> Option<usize> {
        // Selected setup and ordinary clone-census setup reserve this one
        // reusable fixed cursor before preflight. Wide type lists retain one
        // ancestor cursor.
        let mut frames = [None; 514];
        frames[0] = Some((self, 0usize));
        let mut len = 1;
        let mut bytes = 0usize;
        let mut work = MAX_REPLAY_WORK_UNITS;
        while len != 0 {
            work = work.checked_sub(1)?;
            let (ty, next) = frames[len - 1]?;
            if next == 0 {
                let own = match ty {
                    Self::TypeParameter { .. } => 0,
                    Self::Nominal { arguments, .. } => {
                        arguments.len().checked_mul(size_of::<Self>())?
                    }
                    Self::Function { parameters, .. } => parameters
                        .len()
                        .checked_mul(size_of::<Self>())?
                        .checked_add(size_of::<Self>())?,
                    Self::Never
                    | Self::Unit
                    | Self::I64
                    | Self::I32
                    | Self::U32
                    | Self::Char
                    | Self::U8
                    | Self::Usize
                    | Self::ArrayU8(_)
                    | Self::F32
                    | Self::F64
                    | Self::Bool
                    | Self::String
                    | Self::Bytes
                    | Self::Str
                    | Self::SliceU8
                    | Self::StringMap
                    | Self::OnceFunction
                    | Self::OnceFunctionI64
                    | Self::OnceFunctionI64Pair
                    | Self::MutFunctionI64 => 0,
                };
                bytes = bytes.checked_add(own)?;
            }
            let child = match ty {
                Self::Nominal { arguments, .. } => arguments.get(next),
                Self::Function { parameters, result } => parameters
                    .get(next)
                    .or_else(|| (next == parameters.len()).then_some(result.as_ref())),
                _ => None,
            };
            if let Some(child) = child {
                if len == frames.len() {
                    return None;
                }
                frames[len - 1] = Some((ty, next.checked_add(1)?));
                frames[len] = Some((child, 0));
                len += 1;
            } else {
                frames[len - 1] = None;
                len -= 1;
            }
        }
        Some(bytes)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(
        &self,
        work_cb: &mut impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        if !work_cb(1) {
            return None;
        }
        let mut frames = [None; 514];
        frames[0] = Some((self, 0usize));
        let mut len = 1;
        let mut bytes = 0usize;
        let mut work = MAX_REPLAY_WORK_UNITS;
        while len != 0 {
            // Census frame visit is paid before it is performed.
            if !work_cb(1) {
                return None;
            }
            work = work.checked_sub(1)?;
            let (ty, next) = frames[len - 1]?;
            if next == 0 {
                // First visit of a node also prepays its future clone visit.
                if !work_cb(1) {
                    return None;
                }
                let own = match ty {
                    Self::TypeParameter { .. } => 0,
                    Self::Nominal { arguments, .. } => {
                        arguments.len().checked_mul(size_of::<Self>())?
                    }
                    Self::Function { parameters, .. } => parameters
                        .len()
                        .checked_mul(size_of::<Self>())?
                        .checked_add(size_of::<Self>())?,
                    Self::Never
                    | Self::Unit
                    | Self::I64
                    | Self::I32
                    | Self::U32
                    | Self::Char
                    | Self::U8
                    | Self::Usize
                    | Self::ArrayU8(_)
                    | Self::F32
                    | Self::F64
                    | Self::Bool
                    | Self::String
                    | Self::Bytes
                    | Self::Str
                    | Self::SliceU8
                    | Self::StringMap
                    | Self::OnceFunction
                    | Self::OnceFunctionI64
                    | Self::OnceFunctionI64Pair
                    | Self::MutFunctionI64 => 0,
                };
                bytes = bytes.checked_add(own)?;
            }
            let child = match ty {
                Self::Nominal { arguments, .. } => arguments.get(next),
                Self::Function { parameters, result } => parameters
                    .get(next)
                    .or_else(|| (next == parameters.len()).then_some(result.as_ref())),
                _ => None,
            };
            if let Some(child) = child {
                if len == frames.len() {
                    return None;
                }
                frames[len - 1] = Some((ty, next.checked_add(1)?));
                frames[len] = Some((child, 0));
                len += 1;
            } else {
                frames[len - 1] = None;
                len -= 1;
            }
        }
        Some(bytes)
    }
}
impl ClonePayload for StagedCopyResultSource {
    fn clone_needs_type_cursor(&self) -> bool {
        match self {
            Self::Body { instance, .. } => instance.clone_needs_type_cursor(),
            Self::TryResidual {
                source_instance,
                target_instance,
                ..
            }
            | Self::TryOptionNone {
                source_instance,
                target_instance,
                ..
            } => {
                source_instance.clone_needs_type_cursor()
                    || target_instance.clone_needs_type_cursor()
            }
        }
    }
    fn clone_payload_bytes_without_type_cursor(&self) -> Option<usize> {
        match self {
            Self::Body { instance, .. } => instance.clone_payload_bytes_without_type_cursor(),
            Self::TryResidual {
                source_instance,
                target_instance,
                result,
                ok_case,
                ok_field,
                err_case,
                err_field,
                ..
            } => {
                let mut bytes = source_instance
                    .clone_payload_bytes_without_type_cursor()?
                    .checked_add(target_instance.clone_payload_bytes_without_type_cursor()?)?;
                for id in [result, ok_case, ok_field, err_case, err_field] {
                    bytes = bytes.checked_add(id.clone_payload_bytes_without_type_cursor()?)?;
                }
                Some(bytes)
            }
            Self::TryOptionNone {
                source_instance,
                target_instance,
                option,
                some_case,
                some_field,
                none_case,
                ..
            } => {
                let mut bytes = source_instance
                    .clone_payload_bytes_without_type_cursor()?
                    .checked_add(target_instance.clone_payload_bytes_without_type_cursor()?)?;
                for id in [option, some_case, some_field, none_case] {
                    bytes = bytes.checked_add(id.clone_payload_bytes_without_type_cursor()?)?;
                }
                Some(bytes)
            }
        }
    }
    fn clone_payload_bytes(&self) -> Option<usize> {
        match self {
            Self::Body { instance, .. } => instance.clone_payload_bytes(),
            Self::TryResidual {
                source_instance,
                target_instance,
                result,
                ok_case,
                ok_field,
                err_case,
                err_field,
                ..
            } => {
                let mut bytes = source_instance
                    .clone_payload_bytes()?
                    .checked_add(target_instance.clone_payload_bytes()?)?;
                for id in [result, ok_case, ok_field, err_case, err_field] {
                    bytes = bytes.checked_add(id.clone_payload_bytes()?)?;
                }
                Some(bytes)
            }
            Self::TryOptionNone {
                source_instance,
                target_instance,
                option,
                some_case,
                some_field,
                none_case,
                ..
            } => {
                let mut bytes = source_instance
                    .clone_payload_bytes()?
                    .checked_add(target_instance.clone_payload_bytes()?)?;
                for id in [option, some_case, some_field, none_case] {
                    bytes = bytes.checked_add(id.clone_payload_bytes()?)?;
                }
                Some(bytes)
            }
        }
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        match self {
            Self::Body { instance, .. } => instance.clone_payload_bytes_with_work(work),
            Self::TryResidual {
                source_instance,
                target_instance,
                result,
                ok_case,
                ok_field,
                err_case,
                err_field,
                ..
            } => {
                let mut bytes = source_instance.clone_payload_bytes_with_work(work)?;
                bytes = bytes.checked_add(target_instance.clone_payload_bytes_with_work(work)?)?;
                for id in [result, ok_case, ok_field, err_case, err_field] {
                    bytes = bytes.checked_add(id.clone_payload_bytes_with_work(work)?)?;
                }
                Some(bytes)
            }
            Self::TryOptionNone {
                source_instance,
                target_instance,
                option,
                some_case,
                some_field,
                none_case,
                ..
            } => {
                let mut bytes = source_instance.clone_payload_bytes_with_work(work)?;
                bytes = bytes.checked_add(target_instance.clone_payload_bytes_with_work(work)?)?;
                for id in [option, some_case, some_field, none_case] {
                    bytes = bytes.checked_add(id.clone_payload_bytes_with_work(work)?)?;
                }
                Some(bytes)
            }
        }
    }
}
impl ClonePayload for Observations {
    const NEEDS_TYPE_CURSOR: bool = false;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.parts()
            .1
            .len()
            .checked_mul(size_of::<std::rc::Rc<SkeletonObservation>>())
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        let (prefix, tail) = self.parts();
        if !work(
            2usize
                .checked_add(usize::from(prefix.is_some()))?
                .checked_add(tail.len())?,
        ) {
            return None;
        }
        tail.len()
            .checked_mul(size_of::<std::rc::Rc<SkeletonObservation>>())
    }
}
impl ClonePayload for ExprSkeletonPath {
    const NEEDS_TYPE_CURSOR: bool = Observations::NEEDS_TYPE_CURSOR
        || <Option<CleanupPlace>>::NEEDS_TYPE_CURSOR
        || lexical_skeleton::Continuation::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.observations
            .clone_payload_bytes()?
            .checked_add(self.owned_source.clone_payload_bytes()?)
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        let first = self.observations.clone_payload_bytes_with_work(work)?;
        let bytes = first.checked_add(self.owned_source.clone_payload_bytes_with_work(work)?)?;
        bytes.checked_add(self.continuation.clone_payload_bytes_with_work(work)?)
    }
}
impl ClonePayload for SkeletonPath {
    const NEEDS_TYPE_CURSOR: bool = Observations::NEEDS_TYPE_CURSOR;
    fn clone_payload_bytes(&self) -> Option<usize> {
        self.observations.clone_payload_bytes()
    }
    #[cfg(test)]
    fn clone_payload_bytes_with_work(&self, work: &mut impl FnMut(usize) -> bool) -> Option<usize> {
        if !work(2) {
            return None;
        }
        self.observations.clone_payload_bytes_with_work(work)
    }
}

/// Rc::new allocates its two counters and the actual observation together.
#[repr(C)]
struct RcBacking<T> {
    strong: std::cell::Cell<usize>,
    weak: std::cell::Cell<usize>,
    value: T,
}
pub(super) const fn rc_backing_bytes<T>() -> usize {
    size_of::<RcBacking<T>>()
}
pub(super) fn observation_rc_bytes() -> usize {
    rc_backing_bytes::<SkeletonObservation>()
}
pub(super) trait IntoReplay<T>: Into<T> {
    fn conversion_bytes() -> usize;
}
impl<T> IntoReplay<T> for T {
    fn conversion_bytes() -> usize {
        0
    }
}
impl IntoReplay<std::rc::Rc<SkeletonObservation>> for SkeletonObservation {
    fn conversion_bytes() -> usize {
        observation_rc_bytes()
    }
}

pub(super) fn conversion_bytes<T, V: IntoReplay<T>>(_: &V) -> usize {
    V::conversion_bytes()
}

#[cfg(test)]
mod tests;
