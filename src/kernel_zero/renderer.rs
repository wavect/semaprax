//! Evaluate bounded length and byte entries in one replayed Kernel-0 program.
//! The individual adapters retain their input checks and output policies.
use std::ops::RangeInclusive;

use super::eval::eval_program;
use std::sync::OnceLock;

use super::reify::{Refusal, ReplayedTranslation};
use super::term::{KernelFn, KernelProgram};
use super::value::Value;

pub(super) const SCALAR_BYTE: &str = "format.render-byte";
pub(super) const OPERATOR_BYTE: &str = "format.operator-render-byte";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RendererRefusal {
    InvalidScalar,
    InvalidOpcode,
    Profile,
    MissingEntry,
    Evaluation,
    InvalidLength,
    InvalidByte,
}

impl From<Refusal> for RendererRefusal {
    fn from(_: Refusal) -> Self {
        Self::Profile
    }
}

fn integer(
    program: &KernelProgram,
    entry: &KernelFn,
    args: &[Value],
) -> Result<i64, RendererRefusal> {
    match eval_program(program, entry, args) {
        Ok(Value::Int(value)) => Ok(value),
        Ok(Value::Bool(_)) | Err(_) => Err(RendererRefusal::Evaluation),
    }
}

/// Keep the byte entry borrowed only for this invocation. Lookup follows
/// length validation so an invalid length still wins over a missing byte entry.
pub(super) struct ByteLane<'a> {
    program: &'a KernelProgram,
    entry: &'a KernelFn,
    value: Value,
    length: usize,
}

impl<'a> ByteLane<'a> {
    pub(super) fn new(
        program: &'a KernelProgram,
        value: Value,
        length_id: &str,
        byte_id: &str,
        bounds: RangeInclusive<usize>,
    ) -> Result<Self, RendererRefusal> {
        let length_entry = program
            .function_text(length_id)
            .ok_or(RendererRefusal::MissingEntry)?;
        let length = usize::try_from(integer(program, length_entry, &[value])?)
            .map_err(|_| RendererRefusal::InvalidLength)?;
        if !bounds.contains(&length) {
            return Err(RendererRefusal::InvalidLength);
        }
        let entry = program
            .function_text(byte_id)
            .ok_or(RendererRefusal::MissingEntry)?;
        Ok(Self {
            program,
            entry,
            value,
            length,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.length
    }

    pub(super) fn byte(&self, index: usize) -> Result<u8, RendererRefusal> {
        if index >= self.length {
            return Err(RendererRefusal::InvalidByte);
        }
        let byte = integer(
            self.program,
            self.entry,
            &[self.value, Value::Int(index as i64)],
        )?;
        u8::try_from(byte).map_err(|_| RendererRefusal::InvalidByte)
    }
}

/// Keep the translation and any derivation refusal local to one embedded
/// component. Several distinct sources use the same byte entry name.
pub(super) struct Component {
    source: &'static str,
    entry: &'static str,
    translation: OnceLock<Result<ReplayedTranslation, RendererRefusal>>,
}

impl Component {
    pub(super) const fn new(source: &'static str, entry: &'static str) -> Self {
        Self {
            source,
            entry,
            translation: OnceLock::new(),
        }
    }

    pub(super) fn cached(&self) -> Result<&ReplayedTranslation, RendererRefusal> {
        self.translation
            .get_or_init(|| {
                ReplayedTranslation::derive(self.source, self.entry).map_err(RendererRefusal::from)
            })
            .as_ref()
            .map_err(|error| *error)
    }
}

/// The owned handoff binds the same five immutable programs as the token
/// renderers. Only an exact source AND entry match can reuse their independently
/// replayed translation. Never select by ordinal, name or digest alone.
pub(super) fn replayed_core(
    source: &str,
    entry: &str,
) -> Result<&'static ReplayedTranslation, RendererRefusal> {
    [
        super::canonical_char_renderer::component(),
        super::canonical_bool_renderer::component(),
        super::canonical_int_renderer::component(),
        super::canonical_operator_renderer::component(),
        super::canonical_string_renderer::component(),
    ]
    .into_iter()
    .find(|c| c.source == source && c.entry == entry)
    .ok_or(RendererRefusal::MissingEntry)?
    .cached()
}

pub(super) struct ScalarRenderer<T> {
    component: Component,
    input: fn(T) -> Result<Value, RendererRefusal>,
    bounds: RangeInclusive<usize>,
}

impl<T> ScalarRenderer<T> {
    pub(super) const fn new(
        source: &'static str,
        bounds: RangeInclusive<usize>,
        input: fn(T) -> Result<Value, RendererRefusal>,
    ) -> Self {
        Self {
            component: Component::new(source, SCALAR_BYTE),
            input,
            bounds,
        }
    }

    pub(super) fn component(&self) -> &Component {
        &self.component
    }

    pub(super) fn render(&self, value: T) -> Result<String, RendererRefusal> {
        String::from_utf8(self.bytes(self.component.source, value)?)
            .map_err(|_| RendererRefusal::InvalidByte)
    }

    pub(super) fn bytes(&self, source: &str, value: T) -> Result<Vec<u8>, RendererRefusal> {
        let translation = self.component.cached()?;
        let value = (self.input)(value)?;
        let program = translation.program(source)?;
        let lane = ByteLane::new(
            program,
            value,
            "format.render-length",
            SCALAR_BYTE,
            self.bounds.clone(),
        )?;
        let mut bytes = Vec::with_capacity(lane.len());
        for index in 0..lane.len() {
            bytes.push(lane.byte(index)?);
        }
        Ok(bytes)
    }
}

pub(super) fn unicode_scalar(value: u32) -> Result<Value, RendererRefusal> {
    char::from_u32(value).ok_or(RendererRefusal::InvalidScalar)?;
    Ok(Value::Int(i64::from(value)))
}

/// Each renderer owns one thread-local observer. None disables evaluation,
/// while Some(0) is an active scope that has yet to compare a token.
#[cfg(test)]
pub(super) struct Shadow {
    name: &'static str,
    comparisons: std::cell::Cell<Option<usize>>,
}

#[cfg(test)]
impl Shadow {
    pub(super) const fn new(name: &'static str) -> Self {
        Self {
            name,
            comparisons: std::cell::Cell::new(None),
        }
    }

    pub(super) fn verify<S: AsRef<str>>(
        &self,
        rust: &str,
        render: impl FnOnce() -> Result<S, RendererRefusal>,
    ) {
        let Some(count) = self.comparisons.get() else {
            return;
        };
        let rendered = render()
            .unwrap_or_else(|error| panic!("Kernel-0 {} shadow refused: {error:?}", self.name));
        assert_eq!(
            rendered.as_ref(),
            rust,
            "Kernel-0 {} shadow disagreed",
            self.name
        );
        self.comparisons.set(Some(count + 1));
    }

    pub(super) fn run<T>(&self, operation: impl FnOnce() -> T) -> (T, usize) {
        assert!(
            self.comparisons.get().is_none(),
            "{} shadow cannot nest",
            self.name
        );
        struct Restore<'a>(&'a Shadow);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.comparisons.set(None);
            }
        }
        self.comparisons.set(Some(0));
        let _restore = Restore(self);
        let output = operation();
        (output, self.comparisons.get().expect("active shadow"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel_zero::canonical_bool_renderer::SOURCE;

    #[test]
    fn handoff_reuses_only_exact_replayed_components() {
        for (source, entry) in crate::kernel_zero::rung_two_bootstrap::renderer_core_definitions() {
            let first = replayed_core(source, entry).unwrap();
            assert!(std::ptr::eq(first, replayed_core(source, entry).unwrap()));
            assert!(replayed_core(&format!("{source} "), entry).is_err());
            assert!(replayed_core(source, "format.wrong-entry").is_err());
        }
    }

    #[test]
    fn cached_components_keep_failures_local_and_validate_before_source_replay() {
        use crate::kernel_zero::canonical_char_renderer::SOURCE as CHAR_SOURCE;

        let invalid = ScalarRenderer::new("", 3..=12, unicode_scalar);
        let valid = ScalarRenderer::new(CHAR_SOURCE, 3..=12, unicode_scalar);
        // Initial derivation precedes input validation. Once derived, invalid
        // scalar values are refused before replaying a changed source.
        for _ in 0..2 {
            assert_eq!(invalid.render(0xd800), Err(RendererRefusal::Profile));
            assert_eq!(
                valid.bytes(SOURCE, 0xd800),
                Err(RendererRefusal::InvalidScalar)
            );
            assert_eq!(valid.bytes(SOURCE, 65), Err(RendererRefusal::Profile));
            assert_eq!(valid.render(65).unwrap(), "'A'");
        }
    }

    #[test]
    fn shadow_scopes_are_independent_lazy_and_reset_after_unwinding() {
        use std::panic::{catch_unwind, AssertUnwindSafe};
        let first = Shadow::new("first");
        let second = Shadow::new("second");
        let disabled = || first.verify::<String>("", || panic!("disabled shadow rendered"));
        disabled();
        assert!(catch_unwind(AssertUnwindSafe(|| first.run(|| first.run(|| ())))).is_err());
        disabled();
        assert_eq!(
            first.run(|| second.run(|| {
                first.verify("x", || Ok("x"));
                second.verify("y", || Ok(String::from("y")));
                first.verify("z", || Ok("z"));
            })),
            (((), 1), 2)
        );
        assert_eq!(first.run(|| ()), ((), 0));
    }

    #[test]
    fn bounded_lane_checks_length_before_byte_lookup_and_rejects_the_past_end_index() {
        let component = ReplayedTranslation::derive(SOURCE, SCALAR_BYTE).unwrap();
        let program = component.program(SOURCE).unwrap();
        let lane = |entry, bounds| {
            ByteLane::new(
                program,
                Value::Bool(true),
                "format.render-length",
                entry,
                bounds,
            )
        };
        assert!(matches!(
            lane("absent", 1..=3),
            Err(RendererRefusal::InvalidLength)
        ));
        assert!(matches!(
            lane("absent", 4..=4),
            Err(RendererRefusal::MissingEntry)
        ));
        let valid = lane(SCALAR_BYTE, 4..=4).unwrap();
        assert_eq!(valid.byte(3), Ok(b'e'));
        assert_eq!(valid.byte(4), Err(RendererRefusal::InvalidByte));
    }
}
