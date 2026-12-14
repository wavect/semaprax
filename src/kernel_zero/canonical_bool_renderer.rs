//! Exact-source Kernel-0 component boundary for canonical boolean rendering.
//!
//! The pure component renders one `bool` through a fixed, bounded byte lane.
//! It retains and replays its exact embedded source before every complete
//! evaluation. The production adapter byte-compares it with Rust before
//! copying to its caller-owned output; tests retain an additional shadow hook.

use std::sync::OnceLock;

use super::reify::ReplayedTranslation;
use super::renderer;
pub(crate) use super::renderer::RendererRefusal;
use super::value::Value;

pub(crate) const SOURCE: &str = include_str!("canonical_bool_renderer.spx");
const MIN_RENDERED_BYTES: usize = 4;
const MAX_RENDERED_BYTES: usize = 5;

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

    fn bytes(&self, source: &str, value: bool) -> Result<Vec<u8>, RendererRefusal> {
        renderer::scalar_bytes(
            self.0.program(source)?,
            Value::Bool(value),
            MIN_RENDERED_BYTES..=MAX_RENDERED_BYTES,
        )
    }

    fn render(&self, source: &str, value: bool) -> Result<String, RendererRefusal> {
        String::from_utf8(self.bytes(source, value)?).map_err(|_| RendererRefusal::InvalidByte)
    }
}

pub(crate) fn render(value: bool) -> Result<String, RendererRefusal> {
    Renderer::cached()?.render(SOURCE, value)
}

#[cfg(test)]
pub(crate) fn render_bytes(value: bool) -> Result<Vec<u8>, RendererRefusal> {
    Renderer::cached()?.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = Renderer::derive().expect("embedded component must derive");
        assert_eq!(
            renderer.bytes(SOURCE, true).unwrap(),
            b"true".to_vec(),
            "the exact embedded source must replay before byte-lane evaluation"
        );

        let drifted = SOURCE.replacen("if value {", "if !value {", 1);
        assert_ne!(drifted, SOURCE, "source-drift control must mutate bytes");
        assert_eq!(
            renderer.bytes(&drifted, false),
            Err(RendererRefusal::Profile),
            "a cached translation must not evaluate against changed component bytes"
        );
    }
}

#[cfg(test)]
thread_local! {
    static SHADOW: renderer::Shadow = const { renderer::Shadow::new("canonical-bool") };
}

#[cfg(test)]
pub(crate) fn verify_shadow(value: bool, rust: &str) {
    SHADOW.with(|shadow| shadow.verify(rust, || render(value)));
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    SHADOW.with(|shadow| shadow.run(operation))
}
