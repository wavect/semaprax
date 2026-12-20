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

use super::renderer;
pub(crate) use super::renderer::RendererRefusal;
use super::value::Value;

pub(crate) const SOURCE: &str = include_str!("canonical_int_renderer.spx");
const MAX_RENDERED_BYTES: usize = 20;

static RENDERER: renderer::ScalarRenderer<i64> =
    renderer::ScalarRenderer::new(SOURCE, 1..=MAX_RENDERED_BYTES, |value| {
        Ok(Value::Int(value))
    });

pub(super) fn component() -> &'static renderer::Component {
    RENDERER.component()
}

pub(crate) fn render(value: i64) -> Result<String, RendererRefusal> {
    RENDERER.render(value)
}

#[cfg(test)]
pub(crate) fn render_bytes(value: i64) -> Result<Vec<u8>, RendererRefusal> {
    RENDERER.bytes(SOURCE, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_renderer_replays_the_exact_component_source_before_emitting_bytes() {
        let renderer = &RENDERER;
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
thread_local! {
    static SHADOW: renderer::Shadow = const { renderer::Shadow::new("canonical-int") };
}

#[cfg(test)]
pub(crate) fn verify_shadow(value: i64, rust: &str) {
    SHADOW.with(|shadow| shadow.verify(rust, || render(value)));
}

#[cfg(test)]
pub(crate) fn with_shadow<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    SHADOW.with(|shadow| shadow.run(operation))
}
