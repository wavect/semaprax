/// Status domain shared by native call-depth admission and public failure reporting.
pub(crate) const CALL_DEPTH_STATUS_DOMAIN: &str = "semaprax.runtime.v1";

macro_rules! scalar_core {
    () => {
        concat!(include_str!("native_scalar_runtime/core.c"), "\n")
    };
}

pub(super) const NATIVE_SCALAR_CORE_C: &str = scalar_core!();
pub(super) const NATIVE_SCALAR_RUNTIME_C: &str = concat!(
    scalar_core!(),
    include_str!("native_scalar_runtime/public_failure.c"),
    "\n",
);
