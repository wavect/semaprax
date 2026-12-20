//! Exact-source Kernel-0 component boundary for canonical string escaping.
//!
//! Kernel-0 represents one Unicode scalar at a time, so this component is a
//! bounded byte lane for a single already-decoded scalar.  It emits the exact
//! bytes that belong between the Rust formatter's outer string delimiters:
//! named escapes, lowercase `\\u{...}` controls, or direct UTF-8.  There is no
//! Kernel-0 string buffer, ownership route, or formatter authority here.
//!
//! The component is deliberately non-authoritative. The production adapter
//! byte-compares its replayed scalar fragment against Rust before bounded
//! output, and falls back to Rust on every refusal or mismatch. Tests retain
//! the independent shadow hook at each formatter visit.

use super::renderer;
pub(crate) use super::renderer::RendererRefusal;

pub(crate) const SOURCE: &str = include_str!("canonical_string_renderer.spx");
const MAX_RENDERED_BYTES: usize = 10;

static RENDERER: renderer::ScalarRenderer<u32> =
    renderer::ScalarRenderer::new(SOURCE, 1..=MAX_RENDERED_BYTES, renderer::unicode_scalar);

pub(super) fn component() -> &'static renderer::Component {
    RENDERER.component()
}

pub(crate) fn render(value: u32) -> Result<String, RendererRefusal> {
    RENDERER.render(value)
}

/// Test-only access to the independently evaluated scalar byte lane.  The
/// ordinary interface stays fragment-shaped rather than allocating a
/// Kernel-0-owned string or granting the component production authority.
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
            renderer.bytes(SOURCE, u32::from('🦀')).unwrap(),
            "🦀".as_bytes(),
            "the exact embedded source must replay before byte-lane evaluation"
        );

        let drifted = SOURCE.replacen("value == 9", "value == 8", 1);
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
    static SHADOW: renderer::Shadow = const { renderer::Shadow::new("canonical-string") };
}

#[cfg(test)]
pub(crate) fn verify_shadow(value: u32, rust: &str) {
    SHADOW.with(|shadow| shadow.verify(rust, || render(value)));
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    SHADOW.with(|shadow| shadow.run(operation))
}
