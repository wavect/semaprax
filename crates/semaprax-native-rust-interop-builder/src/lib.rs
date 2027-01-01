//! Unpublished Native Rust Interoperability v1 A+B implementation.

#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]
#![allow(
    clippy::write_with_newline,
    reason = "generated source writers bind their terminal newline in the frozen literal"
)]

#[cfg(test)]
pub(crate) use semaprax::format;
pub(crate) use semaprax::{ast, cleanup, cleanup_plan, diagnostic, hir, lexer};
#[cfg(test)]
pub(crate) use semaprax::{parse, parse_with_comments};
#[allow(
    unused_imports,
    reason = "path-included capacity contract retains compiler-only lexical reexports"
)]
#[path = "../../../src/private_capacity_contract.rs"]
pub(crate) mod private_capacity_contract;
#[allow(dead_code, clippy::all, unexpected_cfgs)]
#[allow(
    unused_imports,
    reason = "path-included formatter retains compiler-only literal reexports"
)]
#[path = "../../../src/format.rs"]
pub(crate) mod private_format;
pub mod rustc_diagnostics;

/// The builder path-includes the canonical formatter to retain its private
/// allocation accounting, but it does not embed or execute Kernel-0 renderer
/// candidates. Those candidates are non-authoritative and the builder's
/// bounded formatter must preserve the already-computed Rust token bytes.
/// This compatibility boundary gives the shared formatter that exact recovery
/// behavior without importing the compiler's private Kernel-0 interpreter.
pub(crate) mod kernel_zero {
    pub(crate) mod rung_two_authority {
        use crate::ast::{BinaryOp, UnaryOp};

        pub(crate) const MAX_TOKEN_BYTES: usize = 20;

        fn preserve(rust: &str, output: &mut [u8; MAX_TOKEN_BYTES]) -> usize {
            let bytes = rust.as_bytes();
            output[..bytes.len()].copy_from_slice(bytes);
            bytes.len()
        }

        pub(crate) fn char_into(
            _value: u32,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }

        pub(crate) fn int_into(
            _value: i64,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }

        pub(crate) fn bool_into(
            _value: bool,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }

        pub(crate) fn binary_operator_into(
            _op: BinaryOp,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }

        pub(crate) fn unary_operator_into(
            _op: UnaryOp,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }

        pub(crate) fn string_scalar_into(
            _value: u32,
            rust: &str,
            output: &mut [u8; MAX_TOKEN_BYTES],
        ) -> usize {
            preserve(rust, output)
        }
    }

    // The shared canonical formatter cross-checks each rendered token against
    // the Kernel-0 renderer candidate. The builder deliberately does not embed
    // those candidates -- see this module's doc comment -- so there is nothing
    // here to disagree with and the shadow check is a no-op. These stubs keep
    // that boundary explicit: the builder preserves the already-computed Rust
    // token bytes and claims no Kernel-0 verification. They are `cfg(test)`
    // because the shared formatter's shadow calls are.
    #[cfg(test)]
    pub(crate) mod canonical_char_renderer {
        pub(crate) fn verify_shadow(_value: u32, _rust: &str) {}
    }

    #[cfg(test)]
    pub(crate) mod canonical_int_renderer {
        pub(crate) fn verify_shadow(_value: i64, _rust: &str) {}
    }

    #[cfg(test)]
    pub(crate) mod canonical_bool_renderer {
        pub(crate) fn verify_shadow(_value: bool, _rust: &str) {}
    }

    #[cfg(test)]
    pub(crate) mod canonical_string_renderer {
        pub(crate) fn verify_shadow(_value: u32, _rust: &str) {}
    }

    #[cfg(test)]
    pub(crate) mod canonical_operator_renderer {
        use crate::ast::{BinaryOp, UnaryOp};

        pub(crate) fn verify_binary_shadow(_op: BinaryOp, _rust: &str) {}

        pub(crate) fn verify_unary_shadow(_op: UnaryOp, _rust: &str) {}
    }
}
use semaprax_native_rust_interop_platform as platform;
use std::path::Path;

pub mod indexed_binding;
#[cfg(test)]
mod owned_plan;
mod public_sdk;
#[cfg(test)]
#[path = "../../../tests/support/temp_dir.rs"]
mod test_temp_dir;
mod trusted_native;

pub use public_sdk::{
    build_authenticated_project_native_rust_sdk, build_guarded_indexed_project_native_rust_sdk,
    build_guarded_indexed_project_native_rust_sdk_with_law_policy,
    build_indexed_project_native_rust_sdk, build_indexed_scalar_native_rust,
    build_indexed_scalar_native_rust_sdk, build_indexed_scalars_native_rust_sdk,
    build_native_rust_owned_data_sdk, build_native_rust_sdk, build_project_native_rust_sdk,
    build_standalone_v10_rust_sdk, build_standalone_v8_rust_sdk, prepare_demanded_native_rust,
    prepare_indexed_regex_url_project_packages, prepare_opaque_owner_native,
    prepare_owned_container_native, prepare_owned_string_native, prepare_serde_record_projection,
    preview_native_rust_sdk, preview_native_rust_sdk_call_plan_json,
    preview_native_rust_sdk_named_callbacks, preview_native_rust_sdk_rust_api,
    preview_project_native_rust_sdk, preview_project_native_rust_sdk_call_plan_json,
    preview_project_native_rust_sdk_named_callbacks, preview_project_native_rust_sdk_rust_api,
    render_local_future_bridge, with_authenticated_indexed_regex_url_project,
    with_authenticated_indexed_regex_url_project_packages, ConcreteRustBindingPlan,
    DemandedNativeRust, GuardedForeignCallerEvidence, GuardedForeignLawSelection,
    IndexedProjectScalarSelection, IndexedScalarBuild, IndexedScalarSelection,
    NativeRustOwnedDataSdkBundle, NativeRustSdkBundle, NativeRustSdkExport, NativeRustSdkHostField,
    NativeRustSdkImport, NativeRustSdkOptions, NativeRustSdkPreview, OpaqueOwnerNative,
    PreparedRegexUrlProjectPackages, ProjectNativeRustSdkBundle, ProjectNativeRustSdkPreview,
    RustDemandSelection, SerdeRecordProjection, LOCAL_FUTURE_BRIDGE_SCHEMA,
    NATIVE_RUST_OWNED_DATA_SDK_SCHEMA, PROJECT_NATIVE_RUST_SDK_SCHEMA,
    PROJECT_NATIVE_RUST_SUBJECT_SCHEMA, PROJECT_NATIVE_RUST_SUBJECT_SCHEMA_V2,
};
pub use public_sdk::{
    prepare_indexed_native_rust_result_callback, prepare_native_rust_affine_callback,
    prepare_native_rust_borrowed_callback, prepare_native_rust_callbacks,
    prepare_native_rust_mutable_callback, prepare_native_rust_result_callback,
    prepare_native_rust_serde_callbacks, prepare_native_rust_serde_iterator_callbacks,
    prepare_native_rust_serde_iterator_callbacks_from_authenticated_project_source,
    prepare_registered_native_rust_callbacks, IndexedResultCallbackProjection,
    IndexedResultCallbackSelection, NativeAffineCallbackProjection,
    NativeBorrowedCallbackProjection, NativeCallbackProjection, NativeCallbackSelection,
    NativeMutableCallbackProjection, NativeRegisteredCallbackProjection, NativeRegistrySelection,
    NativeResultCallbackProjection, NativeResultCallbackSelection, NativeSerdeCallbackProjection,
};
pub use trusted_native::{
    NativeBuildAuthority, NativeBuildPolicy, NativeDispatchError, NativeEffectContract,
    NativeExecutionGrant, NativeTrustError, TrustedNativeProfile, TRUSTED_NATIVE_PROFILE_SCHEMA,
};

pub(crate) mod workspace {
    use super::*;

    pub(crate) struct AuthenticatedDirectory(platform::HeldDirectory);

    pub(crate) enum CreatedDirectoryAuthenticationError {
        Disagreement(platform::HeldDirectory),
    }

    impl AuthenticatedDirectory {
        pub(crate) fn recheck(&self) -> Result<(), platform::Error> {
            platform::recheck_directory(&self.0)
        }

        pub(crate) fn same_directory_path(&self, path: &Path) -> bool {
            platform::same_directory_path(&self.0, path).unwrap_or(false)
        }

        pub(crate) fn held(&self) -> &platform::HeldDirectory {
            &self.0
        }
    }

    pub(crate) fn authenticate_directory_held(
        path: &Path,
    ) -> Result<AuthenticatedDirectory, platform::Error> {
        platform::hold_directory(path).map(AuthenticatedDirectory)
    }

    pub(crate) fn authenticate_created_directory(
        path: &Path,
        held: platform::HeldDirectory,
    ) -> Result<AuthenticatedDirectory, CreatedDirectoryAuthenticationError> {
        match platform::same_directory_path(&held, path) {
            Ok(true) => Ok(AuthenticatedDirectory(held)),
            Ok(false) | Err(_) => Err(CreatedDirectoryAuthenticationError::Disagreement(held)),
        }
    }
}

pub(crate) mod bounded_output {
    use std::cell::{Cell, RefCell};
    use std::fmt;
    use std::rc::Rc;

    struct Budget {
        initial: usize,
        remaining: Cell<usize>,
        overflowed: Cell<bool>,
    }

    thread_local! {
        static ACTIVE: RefCell<Option<Rc<Budget>>> = const { RefCell::new(None) };
    }

    pub(crate) fn with_limit<T>(limit: usize, operation: impl FnOnce() -> T) -> (T, bool) {
        let (value, overflowed, _) = with_limit_usage(limit, operation);
        (value, overflowed)
    }

    pub(crate) fn with_limit_usage<T>(
        limit: usize,
        operation: impl FnOnce() -> T,
    ) -> (T, bool, usize) {
        struct Restore {
            previous: Option<Rc<Budget>>,
            current: Rc<Budget>,
        }
        impl Drop for Restore {
            fn drop(&mut self) {
                let consumed = self
                    .current
                    .initial
                    .saturating_sub(self.current.remaining.get());
                let previous = self.previous.take();
                ACTIVE.with(|active| active.replace(previous.clone()));
                if let Some(parent) = previous {
                    let remaining = parent.remaining.get();
                    if consumed > remaining {
                        parent.overflowed.set(true);
                    } else {
                        parent.remaining.set(remaining - consumed);
                    }
                }
            }
        }
        let parent = ACTIVE.with(|active| active.borrow().clone());
        let effective_limit = parent
            .as_ref()
            .map_or(limit, |budget| limit.min(budget.remaining.get()));
        let budget = Rc::new(Budget {
            initial: effective_limit,
            remaining: Cell::new(effective_limit),
            overflowed: Cell::new(false),
        });
        let previous = ACTIVE.with(|active| active.replace(Some(Rc::clone(&budget))));
        let restore = Restore {
            previous,
            current: Rc::clone(&budget),
        };
        let value = operation();
        let overflowed = budget.overflowed.get();
        let consumed = effective_limit.saturating_sub(budget.remaining.get());
        drop(restore);
        (value, overflowed, consumed)
    }

    pub(crate) fn reserve_active_required(length: usize) -> bool {
        if ACTIVE.with(|active| {
            active
                .borrow()
                .as_ref()
                .is_some_and(|budget| budget.overflowed.get())
        }) {
            return false;
        }
        reserve_active(length)
    }

    pub(crate) fn reserve_active(length: usize) -> bool {
        ACTIVE.with(|active| {
            let active = active.borrow();
            let Some(budget) = active.as_ref() else {
                return true;
            };
            let remaining = budget.remaining.get();
            if length > remaining {
                budget.overflowed.set(true);
                return false;
            }
            budget.remaining.set(remaining - length);
            true
        })
    }

    pub(crate) fn remaining_active() -> Option<usize> {
        ACTIVE.with(|active| {
            active
                .borrow()
                .as_ref()
                .map(|budget| budget.remaining.get())
        })
    }

    pub(crate) fn release_active(length: usize) {
        ACTIVE.with(|active| {
            if let Some(budget) = active.borrow().as_ref() {
                budget
                    .remaining
                    .set(budget.remaining.get().saturating_add(length));
            }
        });
    }

    #[allow(dead_code)]
    pub(crate) struct CappedString(String);

    #[allow(dead_code)]
    impl CappedString {
        pub(crate) fn new() -> Self {
            Self(String::new())
        }

        pub(crate) fn into_string(self) -> String {
            self.0
        }
    }

    #[allow(dead_code)]
    impl fmt::Write for CappedString {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            if reserve_active(value.len()) {
                self.0.push_str(value);
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn required_formatter_reservations_keep_failure_sticky_and_preserve_error_trailer() {
            let ((zero, required, trailer), refused, used) =
                crate::bounded_output::with_limit_usage(5, || {
                    assert!(!crate::bounded_output::reserve_active_required(6));
                    let remaining = crate::bounded_output::remaining_active();
                    let zero = crate::bounded_output::reserve_active_required(0);
                    let required = crate::bounded_output::reserve_active_required(1);
                    assert_eq!(crate::bounded_output::remaining_active(), remaining);
                    let trailer = crate::bounded_output::reserve_active(1);
                    (zero, required, trailer)
                });
            assert!(!zero && !required && trailer);
            assert!(refused);
            assert_eq!(used, 1);
        }
    }
}

#[allow(
    dead_code,
    reason = "private A+B has no externally callable surface before evidence-gated public phase C"
)]
mod implementation;

pub use public_sdk::{
    prepare_indexed_regex_project_package, IndexedProjectRegexRegistrySelection,
    PreparedRegexProjectPackage,
};
pub use public_sdk::{
    prepare_indexed_url_project_package, IndexedProjectUrlRegistrySelection,
    PreparedUrlProjectPackage,
};
