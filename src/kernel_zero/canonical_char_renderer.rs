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

use super::renderer;
pub(crate) use super::renderer::RendererRefusal;

pub(crate) const SOURCE: &str = include_str!("canonical_char_renderer.spx");
const MAX_RENDERED_BYTES: usize = 12;

static RENDERER: renderer::ScalarRenderer<u32> =
    renderer::ScalarRenderer::new(SOURCE, 3..=MAX_RENDERED_BYTES, renderer::unicode_scalar);

pub(super) fn component() -> &'static renderer::Component {
    RENDERER.component()
}

pub(crate) fn render(value: u32) -> Result<String, RendererRefusal> {
    RENDERER.render(value)
}

/// Test-only access to the independently evaluated byte lane.  The ordinary
/// interface intentionally remains text-shaped: this does not make a
/// Kernel-0-owned formatter buffer or grant it production authority.
#[cfg(test)]
pub(crate) fn render_bytes(value: u32) -> Result<Vec<u8>, RendererRefusal> {
    RENDERER.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = &RENDERER;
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
thread_local! {
    static SHADOW: renderer::Shadow = const { renderer::Shadow::new("canonical-char") };
}

#[cfg(test)]
pub(crate) fn verify_shadow(value: u32, rust: &str) {
    SHADOW.with(|shadow| shadow.verify(rust, || render(value)));
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    SHADOW.with(|shadow| shadow.run(operation))
}
