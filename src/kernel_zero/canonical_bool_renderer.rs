//! Exact-source Kernel-0 component boundary for canonical boolean rendering.
//!
//! The pure component renders one `bool` through a fixed, bounded byte lane.
//! It retains and replays its exact embedded source before every complete
//! evaluation. The production adapter byte-compares it with Rust before
//! copying to its caller-owned output; tests retain an additional shadow hook.

use super::renderer;
pub(crate) use super::renderer::RendererRefusal;
use super::value::Value;

pub(crate) const SOURCE: &str = include_str!("canonical_bool_renderer.spx");
const MIN_RENDERED_BYTES: usize = 4;
const MAX_RENDERED_BYTES: usize = 5;

static RENDERER: renderer::ScalarRenderer<bool> =
    renderer::ScalarRenderer::new(SOURCE, MIN_RENDERED_BYTES..=MAX_RENDERED_BYTES, |value| {
        Ok(Value::Bool(value))
    });

pub(super) fn component() -> &'static renderer::Component {
    RENDERER.component()
}

pub(crate) fn render(value: bool) -> Result<String, RendererRefusal> {
    RENDERER.render(value)
}

#[cfg(test)]
pub(crate) fn render_bytes(value: bool) -> Result<Vec<u8>, RendererRefusal> {
    RENDERER.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = &RENDERER;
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
