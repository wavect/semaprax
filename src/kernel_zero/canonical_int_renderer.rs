//! Exact-source Kernel-0 component boundary for canonical signed-integer rendering.
//!
//! The component uses a bounded byte lane: Kernel-0 has no owned buffer, so
//! one evaluation obtains the decimal byte length and the later evaluations
//! obtain individual bytes.  It preserves `i64::MIN` exactly by never taking
//! an absolute value; quotient/remainder signs are normalized per digit.
//!
//! The formatter's Rust decimal rendering remains authoritative. The
//! production adapter accepts this replayed candidate only after full byte
//! equality and otherwise returns Rust's original bytes; hosted authority
//! transfer remains a separate later-rung decision.

use std::sync::OnceLock;

use super::reify::ReplayedTranslation;
use super::renderer;
pub(crate) use super::renderer::RendererRefusal;
use super::value::Value;

pub(crate) const SOURCE: &str = include_str!("canonical_int_renderer.spx");
const MAX_RENDERED_BYTES: usize = 20;

struct Renderer(ReplayedTranslation);

impl Renderer {
    fn derive() -> Result<Self, RendererRefusal> {
        Ok(Self(ReplayedTranslation::derive(
            SOURCE,
            renderer::SCALAR_BYTE,
        )?))
    }

    fn cached() -> Result<&'static Self, RendererRefusal> {
        static RENDERER: OnceLock<Result<Renderer, RendererRefusal>> = OnceLock::new();
        RENDERER
            .get_or_init(Self::derive)
            .as_ref()
            .map_err(|error| *error)
    }

    fn bytes(&self, source: &str, value: i64) -> Result<Vec<u8>, RendererRefusal> {
        renderer::scalar_bytes(
            self.0.program(source)?,
            Value::Int(value),
            1..=MAX_RENDERED_BYTES,
        )
    }

    fn render(&self, source: &str, value: i64) -> Result<String, RendererRefusal> {
        String::from_utf8(self.bytes(source, value)?).map_err(|_| RendererRefusal::InvalidByte)
    }
}

pub(crate) fn render(value: i64) -> Result<String, RendererRefusal> {
    Renderer::cached()?.render(SOURCE, value)
}

#[cfg(test)]
pub(crate) fn render_bytes(value: i64) -> Result<Vec<u8>, RendererRefusal> {
    Renderer::cached()?.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = Renderer::derive().expect("embedded component must derive");
        assert_eq!(
            renderer.bytes(SOURCE, i64::MIN).unwrap(),
            b"-9223372036854775808".to_vec(),
            "the exact embedded source must replay before byte-lane evaluation"
        );

        let drifted = SOURCE.replacen("value < 0", "value <= 0", 1);
        assert_ne!(drifted, SOURCE, "source-drift control must mutate bytes");
        assert_eq!(
            renderer.bytes(&drifted, 42),
            Err(RendererRefusal::Profile),
            "a cached translation must not evaluate against changed component bytes"
        );
    }
}

#[cfg(test)]
mod shadow {
    use std::cell::Cell;

    thread_local! {
        static ENABLED: Cell<bool> = const { Cell::new(false) };
        static COMPARISONS: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn verify(value: i64, rust: &str) {
        if !ENABLED.get() {
            return;
        }
        let rendered = super::render(value)
            .unwrap_or_else(|error| panic!("Kernel-0 canonical-int shadow refused: {error:?}"));
        assert_eq!(rendered, rust, "Kernel-0 canonical-int shadow disagreed");
        COMPARISONS.set(COMPARISONS.get() + 1);
    }

    pub(super) fn run<T>(operation: impl FnOnce() -> T) -> (T, usize) {
        ENABLED.with(|enabled| {
            assert!(!enabled.replace(true), "canonical-int shadow cannot nest");
        });
        COMPARISONS.set(0);
        struct Restore;
        impl Drop for Restore {
            fn drop(&mut self) {
                ENABLED.set(false);
            }
        }
        let restore = Restore;
        let output = operation();
        let comparisons = COMPARISONS.get();
        drop(restore);
        (output, comparisons)
    }
}

#[cfg(test)]
pub(crate) fn verify_shadow(value: i64, rust: &str) {
    shadow::verify(value, rust);
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    shadow::run(operation)
}
