//! Exact-source Kernel-0 component boundary for canonical `char` rendering.
//!
//! The embedded Semaprax module is parsed, resolved, bounded, translated, and
//! independently replayed before its Kernel-0 program can render a byte.  The
//! interface remains a scalar byte lane because Kernel-0 has no owned buffer:
//! one call obtains the length and subsequent calls obtain each byte.
//!
//! This component is not authoritative. The production formatter passes its
//! replayed candidate through the bounded authority adapter, which returns it
//! only after byte equality with Rust and otherwise preserves Rust bytes.
//! Tests additionally retain the shadow hook. A later rung still needs the
//! owned-buffer and hosted evidence required before authority can move.

use std::sync::OnceLock;

use super::reify::ReplayedTranslation;
use super::renderer;
pub(crate) use super::renderer::RendererRefusal;
use super::value::Value;

pub(crate) const SOURCE: &str = include_str!("canonical_char_renderer.spx");
const MAX_RENDERED_BYTES: usize = 12;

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

    fn bytes(&self, source: &str, value: u32) -> Result<Vec<u8>, RendererRefusal> {
        if char::from_u32(value).is_none() {
            return Err(RendererRefusal::InvalidScalar);
        }
        renderer::scalar_bytes(
            self.0.program(source)?,
            Value::Int(i64::from(value)),
            3..=MAX_RENDERED_BYTES,
        )
    }

    fn render(&self, source: &str, value: u32) -> Result<String, RendererRefusal> {
        String::from_utf8(self.bytes(source, value)?).map_err(|_| RendererRefusal::InvalidByte)
    }
}

pub(crate) fn render(value: u32) -> Result<String, RendererRefusal> {
    Renderer::cached()?.render(SOURCE, value)
}

/// Test-only access to the independently evaluated byte lane.  The ordinary
/// interface intentionally remains text-shaped: this does not make a
/// Kernel-0-owned formatter buffer or grant it production authority.
#[cfg(test)]
pub(crate) fn render_bytes(value: u32) -> Result<Vec<u8>, RendererRefusal> {
    Renderer::cached()?.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = Renderer::derive().expect("embedded component must derive");
        assert_eq!(
            renderer.bytes(SOURCE, u32::from('A')).unwrap(),
            b"'A'".to_vec(),
            "the exact embedded source must replay before byte-lane evaluation"
        );

        let drifted = SOURCE.replacen("value == 0", "value == 1", 1);
        assert_ne!(drifted, SOURCE, "source-drift control must mutate bytes");
        assert_eq!(
            renderer.bytes(&drifted, u32::from('A')),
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

    pub(super) fn verify(value: u32, rust: &str) {
        if !ENABLED.get() {
            return;
        }
        let rendered = super::render(value)
            .unwrap_or_else(|error| panic!("Kernel-0 canonical-char shadow refused: {error:?}"));
        assert_eq!(rendered, rust, "Kernel-0 canonical-char shadow disagreed");
        COMPARISONS.set(COMPARISONS.get() + 1);
    }

    pub(super) fn run<T>(operation: impl FnOnce() -> T) -> (T, usize) {
        ENABLED.with(|enabled| {
            assert!(!enabled.replace(true), "canonical-char shadow cannot nest");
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
pub(crate) fn verify_shadow(value: u32, rust: &str) {
    shadow::verify(value, rust);
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    shadow::run(operation)
}
